//! 协调钱包创建、账户修改和清理，以精确代际所有权处理机密与失败恢复。 / Coordinate wallet creation, account modification and cleaning to accurately handle confidentiality and failure recovery with intergenerational ownership.

use std::collections::{BTreeSet,BTreeMap};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use crate::wallet::model::citizen_cc58_address;
use crate::sign::encode_signing_payload;
use crate::wallet::model::parse_citizen_cc58_address;
use crate::chain::AccountId32;
use crate::wallet::model::MAX_CLEANUP_QUEUE;
use crate::store::contract::EncryptedSecretBlobState;
use crate::store::contract::EncryptedSecretBlobStore;
use crate::store::contract::WalletProfileStore;

use crate::sign::AccountSignature;
use crate::wallet::model::ColdWalletAccount;
use crate::error::ContractErrorCode;
use crate::error::ContractResult;
use crate::sign::DefaultAccountChangeAuthorization;
use crate::wallet::vault::SecretBuffer;
use crate::wallet::vault::SecretOwner;
use crate::wallet::vault::SecretRef;
use crate::wallet::vault::SecretVault;
use crate::sign::SigningPayload;

use crate::wallet::vault::VaultGeneration;
use crate::wallet::model::WalletAccount;
use crate::wallet::model::WalletCleanupPlan;
use crate::wallet::model::WalletOrigin;
use crate::wallet::model::WalletProfile;
use crate::wallet::model::WalletProvisioningPlan;
use crate::wallet::model::WalletRecord;
use crate::wallet::model::WalletSignMode;
use crate::wallet::model::WalletState;

use crate::wallet::model::CITIZEN_WALLET_INDEX;
use crate::sign::DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES;
use crate::wallet::model::MAX_COLD_WALLET_ACCOUNTS;
use crate::sign::MAX_EXTERNAL_SIGNING_TTL_SECONDS;
use crate::wallet::model::MAX_WALLET_ACCOUNT_INDEX;
use crate::wallet::model::MAX_WALLET_ACCOUNT_NAME_SCALARS;
use futures::lock::Mutex as AsyncMutex;
use zeroize::Zeroizing;

use crate::error::EngineError;
use crate::wallet::input::derive_wallet_accounts;
use crate::wallet::input::generate_mnemonic;
use crate::wallet::input::mint_owner;
use crate::wallet::input::WalletEntropySource;
use crate::wallet::input::WalletWordCount;

const MAX_CAS_ATTEMPTS: usize = 32;

/// 初始化只依据同一次持久目录读取，不由界面或设备热金库可用性推断。 / Initialization is only based on the same persistent directory reading, not inferred by the availability of the interface or the device hot treasury.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalletInitializationState {
    Empty = 0,
    Ready = 1,
    Recovering = 2,
}

/// 稳定公开目录和恢复事实来自同一次读取；不包含内部创建/清理计划。 / Stabilize the public directory and restore the facts from the same reading; it does not include the internal creation/cleanup plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletStateSnapshot {
    catalog: WalletState,
    initialization_state: WalletInitializationState,
    cleanup_pending: bool,
    removed_accounts: Vec<AccountId32>,
}

impl WalletStateSnapshot {
    pub fn from_state(state: &WalletState) -> Result<Self, EngineError> {
        let profile = stable_profile(state);
        let ordered = order_after_catalog_change(state, profile.as_ref(), state.cold_accounts());
        let cleanup_pending = state.cleanup().is_some() || !state.cleanup_queue().is_empty();
        let initialization_state = if !ordered.is_empty() || !state.diagnostics().is_empty() {
            WalletInitializationState::Ready
        } else if state.provisioning().is_some() || cleanup_pending {
            WalletInitializationState::Recovering
        } else {
            WalletInitializationState::Empty
        };
        let catalog = WalletState::try_from_catalog_parts(
            state.revision(),
            profile,
            state.cold_accounts().to_vec(),
            ordered,
            state.next_cold_wallet_index(),
            None,
            None,
            Vec::new(),
        )?;
        let catalog = catalog.try_with_diagnostics(state.diagnostics().to_vec())?;
        let catalog = catalog.try_with_active_wallet(retained_wallet_selection(
            state.active_wallet_index(),
            &catalog,
        ))?;
        Ok(Self {
            catalog,
            initialization_state,
            cleanup_pending,
            removed_accounts: Vec::new(),
        })
    }

    fn deletion(
        state: &WalletState,
        ids: impl IntoIterator<Item = AccountId32>,
    ) -> Result<Self, EngineError> {
        let mut result = Self::from_state(state)?;
        result.removed_accounts = ids
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Ok(result)
    }

    pub fn removed_accounts(&self) -> &[AccountId32] {
        &self.removed_accounts
    }

    pub const fn initialization_state(&self) -> WalletInitializationState {
        self.initialization_state
    }
    pub const fn cleanup_pending(&self) -> bool {
        self.cleanup_pending
    }
    pub fn revision(&self) -> u64 {
        self.catalog.revision()
    }
    pub fn active_wallet_index(&self) -> Option<u32> {
        self.catalog.active_wallet_index()
    }
    pub fn profile(&self) -> Option<&WalletProfile> {
        self.catalog.profile()
    }
    pub fn diagnostics(&self) -> &[WalletRecord] {
        self.catalog.diagnostics()
    }
    pub fn diagnostic(&self, wallet_index: u32) -> Option<&WalletRecord> {
        self.catalog.diagnostic(wallet_index)
    }
    pub fn cold_accounts(&self) -> &[ColdWalletAccount] {
        self.catalog.cold_accounts()
    }
    pub fn cold_account_by_id(&self, account_id: AccountId32) -> Option<&ColdWalletAccount> {
        self.catalog.cold_account_by_id(account_id)
    }
    pub fn ordered_account_ids(&self) -> &[AccountId32] {
        self.catalog.ordered_account_ids()
    }
    pub fn default_account_id(&self) -> Option<AccountId32> {
        self.catalog.default_account_id()
    }
}

fn require_stable_catalog(scope:&str,state: &WalletState) -> Result<(), EngineError> {
    require_no_private_key_view(scope,state)?;
    if state.provisioning().is_some()
        || state.cleanup().is_some()
        || !state.cleanup_queue().is_empty()
    {
        return Err(error(
            ContractErrorCode::InvalidState,
            "钱包仍有未完成的热钱包操作计划",
        ));
    }
    Ok(())
}

static WALLET_OPERATION_GATES: OnceLock<Mutex<BTreeMap<String,std::sync::Weak<AsyncMutex<()>>>>> = OnceLock::new();
type PrivateKeyViewLeaseId = (String,u32, [u8; 16]);
type PrivateKeyViewLeaseSet = Mutex<BTreeSet<PrivateKeyViewLeaseId>>;

static PRIVATE_KEY_VIEW_LEASES: OnceLock<PrivateKeyViewLeaseSet> = OnceLock::new();

pub(crate) fn wallet_operation_gate(scope:&str)->Arc<AsyncMutex<()>> {
    let mut gates=WALLET_OPERATION_GATES.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    gates.retain(|_,g|g.strong_count()>0);
    if let Some(g)=gates.get(scope).and_then(std::sync::Weak::upgrade) {return g;}
    let gate=Arc::new(AsyncMutex::new(()));gates.insert(scope.into(),Arc::downgrade(&gate));gate
}

fn private_key_view_leases() -> &'static PrivateKeyViewLeaseSet {
    PRIVATE_KEY_VIEW_LEASES.get_or_init(|| Mutex::new(BTreeSet::new()))
}

/// 只包含公开账户归属；租约按持久 generation 隔离，跨实例不依赖 store Arc 地址。 / It only includes public account ownership; the lease is isolated by persistent generation, and the cross-instance does not rely on the store Arc address.
pub(crate) struct WalletPrivateKeyView {
    scope:String,
    account: WalletAccount,
    wallet_index: u32,
    generation: VaultGeneration,
}

impl Drop for WalletPrivateKeyView {
    fn drop(&mut self) {
        if let Ok(mut leases) = private_key_view_leases().lock() {
            leases.remove(&(self.scope.clone(),self.wallet_index, *self.generation.as_bytes()));
        }
    }
}

fn require_no_private_key_view(scope:&str,state: &WalletState) -> Result<(), EngineError> {
    let leases = private_key_view_leases()
        .lock()
        .map_err(|_| EngineError::StatePoisoned)?;
    let active =
        |index: u32, generation: VaultGeneration| leases.contains(&(scope.to_owned(),index, *generation.as_bytes()));
    if state
        .profile()
        .is_some_and(|profile| active(profile.wallet_index(), profile.generation()))
        || state.diagnostics().iter().any(|record| {
            record
                .generation()
                .is_some_and(|generation| active(record.wallet_index(), generation))
        })
        || state
            .provisioning()
            .is_some_and(|plan| active(plan.wallet_index(), plan.generation()))
        || state
            .cleanup()
            .is_some_and(|plan| active(plan.wallet_index(), plan.generation()))
        || state
            .cleanup_queue()
            .iter()
            .any(|plan| active(plan.wallet_index(), plan.generation()))
    {
        return Err(conflict("钱包安全查看尚未清理，拒绝关联钱包变更"));
    }
    Ok(())
}

/// 可注入的毫秒时钟；测试不依赖墙钟，正式实现使用 Unix epoch。 / Injectable millisecond clock; the test does not rely on the wall clock and officially realizes the use of Unix epoch.
pub(crate) trait WalletClock: Send + Sync {
    fn now_millis(&self) -> ContractResult<u64>;
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SystemWalletClock;

impl WalletClock for SystemWalletClock {
    fn now_millis(&self) -> ContractResult<u64> {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| {
                crate::error::ContractError::new(
                    ContractErrorCode::Unavailable,
                    "系统时钟早于 Unix epoch",
                )
            })?
            .as_millis();
        u64::try_from(millis).map_err(|_| {
            crate::error::ContractError::new(ContractErrorCode::Internal, "系统毫秒时间超出 u64")
        })
    }
}

/// 尚未落盘的钱包创建会话。 / Create a session for the wallet that has not been settled.
///
/// 用户必须先通过受控绑定读取并确认备份助记词，随后再消费本对象提交钱包。会话析构前， / The user must first read and confirm the backup mnemonic phrase through the controlled binding, and then consume this object to submit the wallet. Before the conversation is analyzed,
/// 助记词和可选 password 都由 Rust 可清零缓冲区持有；准备阶段不会写 profile、密文或 KEK。 / Mnemonic phrase and optional password are held by Rust can clear the zero buffer; profile, ciphertext or KEK will not be written in the preparation stage.
pub struct PreparedWalletCreation {
    mnemonic: SecretBuffer,
    password: Zeroizing<String>,
}

impl PreparedWalletCreation {
    /// 只允许受控 Rust/C ABI 句柄在用户主动展示时短暂借用恢复词字节。 / Only the controlled Rust/C ABI handle is allowed to briefly borrow the recovery word byte when the user actively displays it.
    /// 调用方若复制明文，就进入受信任宿主边界并负责及时清零。 / If the caller copies the plaintext, it will enter the trusted host boundary and be responsible for timely zeroing.
    pub fn with_mnemonic<R>(&self, access: impl FnOnce(&[u8]) -> R) -> R {
        self.mnemonic.with_secret(access)
    }
}

impl core::fmt::Debug for PreparedWalletCreation {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("PreparedWalletCreation")
            .field("mnemonic", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .finish()
    }
}

struct PendingSecret {
    secret_ref: SecretRef,
    secret: SecretBuffer,
}

/// 产品无关的钱包服务；平台只需注入真实 vault 与两个强原子仓储。 / Product-independent wallet services; the platform only needs to inject real vault and two strong atoms storage.
#[derive(Clone)]
pub(crate) struct WalletService {
    network:Arc<crate::chain::assets::ChainConfig>,
    scope:String,
    operation_gate:Arc<AsyncMutex<()>>,
    vault: Arc<dyn SecretVault>,
    profiles: Arc<dyn WalletProfileStore>,
    encrypted_secrets: Arc<dyn EncryptedSecretBlobStore>,
    entropy: Arc<dyn WalletEntropySource>,
    clock: Arc<dyn WalletClock>,
    add_cancelled: Arc<AtomicBool>,
}

impl WalletService {
    pub(crate) fn with_scope(mut self,scope:String)->Self {self.operation_gate=wallet_operation_gate(&scope);self.scope=scope;self}
    async fn load_state(&self)->Result<WalletState,EngineError> {let state=self.profiles.load().await?;state.require_network(self.network.cc58_prefix)?;Ok(state)}
    /// 追加取消属于当前请求；独立实例不共享授权或取消状态。 / Additional cancellation belongs to the current request; independent instances do not share the authorization or cancellation status.
    pub(crate) fn with_add_cancellation(mut self, cancelled: Arc<AtomicBool>) -> Self {
        self.add_cancelled = cancelled;
        self
    }

    fn require_add_active(&self) -> Result<(), EngineError> {
        if self.add_cancelled.load(Ordering::Acquire) {
            return Err(error(
                ContractErrorCode::AuthenticationCancelled,
                "账户追加已取消",
            ));
        }
        Ok(())
    }

    /// 仅内部查看替换同一宿主的带归属观察器金库；普通钱包/签名实例不受影响。 / Only view the property observer vault that replaces the same host internally; ordinary wallet/signature instances are not affected.
    pub(crate) fn with_private_key_view_vault(
        mut self,
        vault: Option<Arc<dyn SecretVault>>,
    ) -> Self {
        if let Some(vault) = vault {
            self.vault = vault;
        }
        self
    }

    /// 内部查看准备只读取稳定归属，不认证、不解密、不执行恢复或持久写入。 / The internal viewing is ready to only read the stable attribution, not authenticate, not decrypt, do not perform recovery or persistent writing.
    pub(crate) async fn prepare_private_key_view(
        &self,
        account_id: AccountId32,
    ) -> Result<Arc<WalletPrivateKeyView>, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.load_state().await?;
        if state.provisioning().is_some()
            || state.cleanup().is_some()
            || !state.cleanup_queue().is_empty()
        {
            return Err(conflict("钱包存在未完成操作，不能开始安全查看"));
        }
        let profile = state
            .profile()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "钱包不存在"))?;
        let account = profile
            .account_by_id(account_id)
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "账户不存在"))?;
        let mut leases = private_key_view_leases()
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        if !leases.insert((self.scope.clone(),profile.wallet_index(), *profile.generation().as_bytes())) {
            return Err(conflict("钱包已有安全查看会话"));
        }
        Ok(Arc::new(WalletPrivateKeyView {
            scope:self.scope.clone(),
            account,
            wallet_index: profile.wallet_index(),
            generation: profile.generation(),
        }))
    }

    /// 仅 SDK 内部状态机调用；授权期间用 generation 租约保护，不持钱包门等待系统 UI。 / Only SDK internal state machine call; during the authorization period, it is protected by a generation lease, and does not hold the wallet door to wait for the system UI.
    pub(crate) async fn reveal_private_key_view(
        &self,
        view: &WalletPrivateKeyView,
        active: impl Fn() -> Result<(), EngineError>,
        display: impl FnOnce(&[u8]) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        active()?;
        require_secure_device(self.vault.as_ref()).await?;
        let snapshot = self
            .encrypted_secrets
            .load(view.account.secret_ref())
            .await?;
        let envelope = snapshot.envelope().cloned().ok_or_else(|| {
            error(
                ContractErrorCode::AuthenticationRequired,
                "指定账户的设备密文不存在",
            )
        })?;
        // 尚未进入真实授权时可以停止；一旦 open 已派发，必须把它实际排空。 / Stopping is allowed before actual authorization begins; once open is dispatched, it must actually drain.
        active()?;
        let secret = self.vault.open(view.account.secret_ref(), envelope).await?;
        let _guard = self.operation_gate.lock().await;
        let (_, current) = current_account(
            self.network.cc58_prefix,
            self.profiles.as_ref(),
            view.account.account_id(),
            Some((view.generation, view.account.secret_ref().owner())),
        )
        .await?;
        if current.secret_ref() != view.account.secret_ref() {
            return Err(conflict("查看账户 SecretRef 已改变"));
        }
        if secret.with_secret(|bytes| bytes.len()) != 32 {
            return Err(error(
                ContractErrorCode::Integrity,
                "账户秘密长度不符合安全查看合同",
            ));
        }
        if !crate::sign::matches_account(&secret, view.account.account_id())? {
            return Err(error(
                ContractErrorCode::Integrity,
                "设备密文与钱包 AccountId 不一致",
            ));
        }
        // 借用仅在同步内部显示调用期间有效；无秘密返回值，结束后 SecretBuffer 析构清零。 / Borrowing is only valid during the synchronous internal display call; there is no secret return value, and after that, the SecretBuffer is deconstructed to zero.
        secret.with_secret(display)
    }

    pub fn new(
        network:Arc<crate::chain::assets::ChainConfig>,
        vault: Arc<dyn SecretVault>,
        profiles: Arc<dyn WalletProfileStore>,
        encrypted_secrets: Arc<dyn EncryptedSecretBlobStore>,
        entropy: Arc<dyn WalletEntropySource>,
        clock: Arc<dyn WalletClock>,
    ) -> Self {
        Self {
            scope:network.scope(),
            operation_gate:wallet_operation_gate(&network.scope()),
            network,
            vault,
            profiles,
            encrypted_secrets,
            entropy,
            clock,
            add_cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 返回当前可见公开 profile；在途追加账户只暴露提交前的稳定 profile。 / Return the current visible public profile; the additional account on the way only exposes the stable profile before submission.
    pub async fn profile(&self) -> Result<Option<WalletProfile>, EngineError> {
        // 仓储load给出一次原子目录修订；只读投影无需等待创建/认证事务门。 / Storage load returns one atomic directory revision; read-only views need not await the creation/authentication transaction gate.
        let state = self.load_state().await?;
        Ok(stable_profile(&state))
    }

    /// 返回稳定可见的钱包目录；在途热账户目标和内部 lifecycle 计划均不会进入公开投影。 / Return to the stable and visible wallet catalog; the hot account target and the internal lifecycle plan will not enter the public projection.
    pub async fn state(&self) -> Result<WalletStateSnapshot, EngineError> {
        // 仓储load给出一次原子目录修订；只读投影无需等待创建/认证事务门。 / Storage load returns one atomic directory revision; read-only views need not await the creation/authentication transaction gate.
        let state = self.load_state().await?;
        WalletStateSnapshot::from_state(&state)
    }

    /// 付款选择只修改同一公开目录的索引；不改默认账户/热当前账户，也不签名。 / The payment option only modifies the index of the same public directory; does not change the default account/hot current account, and does not sign.
    pub async fn set_active_wallet(
        &self,
        expected_revision: u64,
        wallet_index: u32,
    ) -> Result<WalletState, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.catalog_mutation_state().await?;
        require_wallet_revision(&state, expected_revision)?;
        if state.diagnostic(wallet_index).is_some() {
            return Err(error(
                ContractErrorCode::InvalidState,
                "异常钱包不能作为付款钱包",
            ));
        }
        let selected = state.try_with_active_wallet(Some(wallet_index))?;
        if selected == state {
            return Ok(state);
        }
        let candidate = WalletState::try_from_catalog_parts(
            next_wallet_revision(&state)?,
            state.profile().cloned(),
            state.cold_accounts().to_vec(),
            state.ordered_account_ids().to_vec(),
            state.next_cold_wallet_index(),
            None,
            None,
            Vec::new(),
        )?
        .try_with_diagnostics(state.diagnostics().to_vec())?
        .try_with_active_wallet(Some(wallet_index))?;
        self.commit_candidate(&state, candidate).await
    }

    /// 热钱包名称独立保存；冷钱包只有一个公开账户，沿用该记录名称而不重复存值。 / The name of the hot wallet is kept independently; the cold wallet has only one public account, and the record name is used without repeating the value.
    /// 校验、修订和CAS均在同一操作门内完成，返回本次提交，不二次查询其它修订。 / Verification, revision and CAS are all completed in the same operation door. Return to this submission without querying other revisions for the second time.
    pub async fn rename_wallet(
        &self,
        expected_revision: u64,
        wallet_index: u32,
        name: &str,
    ) -> Result<WalletState, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.catalog_mutation_state().await?;
        require_wallet_revision(&state, expected_revision)?;
        if let Some(profile) = state
            .profile()
            .filter(|profile| profile.wallet_index() == wallet_index)
        {
            let renamed = profile.try_with_wallet_name(name)?;
            if &renamed == profile {
                return Ok(state);
            }
            return self
                .commit_state(&state, Some(renamed), None, None, Vec::new())
                .await;
        }
        let mut cold_accounts = state.cold_accounts().to_vec();
        let position = cold_accounts
            .iter()
            .position(|account| account.wallet_index() == wallet_index)
            .ok_or_else(|| error(ContractErrorCode::NotFound, "待改名的钱包不存在"))?;
        let renamed = cold_accounts[position].try_with_name(name)?;
        if renamed == cold_accounts[position] {
            return Ok(state);
        }
        cold_accounts[position] = renamed;
        self.commit_catalog_state(
            &state,
            cold_accounts,
            state.ordered_account_ids().to_vec(),
            state.next_cold_wallet_index(),
            state.active_wallet_index(),
        )
        .await
    }

    async fn inspected_state(
        &self,
        expected_revision: u64,
        expected: &WalletRecord,
    ) -> Result<WalletState, EngineError> {
        let state = self.catalog_mutation_state().await?;
        require_wallet_revision(&state, expected_revision)?;
        if state.diagnostic(expected.wallet_index()) != Some(expected) {
            return Err(conflict("钱包事实已变化，请重试"));
        }
        Ok(state)
    }

    /// 只修复非法模式；记录字段、真实设备签名及回验三者都通过才写入同一CAS。 / Only repair the illegal mode; record field, real device signature and re-check are all written into the same CAS.
    pub async fn repair_hot_wallet(
        &self,
        expected_revision: u64,
        expected: &WalletRecord,
    ) -> Result<WalletState, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.inspected_state(expected_revision, expected).await?;
        if !expected.mode_is_invalid() {
            return Err(error(
                ContractErrorCode::InvalidState,
                "合法签名模式不能被重标",
            ));
        }
        let profile = expected.validate_profile_identity().map_err(|_| {
            error(
                ContractErrorCode::Integrity,
                "钱包数据异常，不能重标为热钱包",
            )
        })?;
        let account = profile
            .accounts()
            .iter()
            .find(|account| account.account_id() == profile.master_account_id())
            .ok_or_else(|| error(ContractErrorCode::Integrity, "钱包缺少主账户0"))?;
        require_secure_device(self.vault.as_ref()).await?;
        let mut challenge = Zeroizing::new([0u8; 32]);
        self.entropy.fill(&mut challenge[..])?;
        let message = Zeroizing::new(hot_mode_payload(self.network.identity.genesis_hash(),profile.master_account_id(), &challenge)?);
        {
            let stored = self.encrypted_secrets.load(account.secret_ref()).await?;
            let envelope = stored
                .envelope()
                .cloned()
                .ok_or_else(|| error(ContractErrorCode::NotFound, "本机账户私钥不存在"))?;
            let secret = self.vault.open(account.secret_ref(), envelope).await?;
            if self.load_state().await? != state {
                return Err(conflict("钱包事实已变化，请重试"));
            }
            let signing = SigningService::new(
                Arc::clone(&self.network),
                &self.scope,
                self.vault.clone(),
                self.profiles.clone(),
                self.encrypted_secrets.clone(),
            );
            let signature = signing
                .sign_verified_secret(
                    profile.master_account_id(),
                    &secret,
                    message.to_vec(),
                    &|| Ok(()),
                )
                .await?;
            if !crate::sign::verify(profile.master_account_id(), message.as_slice(), signature)? {
                return Err(error(ContractErrorCode::Integrity, "热钱包控制权验证失败"));
            }
        } // 真实解锁秘密到此归还并清零，不进入目录CAS/返回数据。 / The real unlock secret is returned and cleared here, and does not enter the directory CAS/return data.
        if self.load_state().await? != state {
            return Err(conflict("钱包事实已变化，请重试"));
        }
        let diagnostics = state
            .diagnostics()
            .iter()
            .filter(|record| record.wallet_index() != expected.wallet_index())
            .cloned()
            .collect();
        self.commit_record_change(
            &state,
            Some(profile),
            state.cold_accounts().to_vec(),
            diagnostics,
            None,
        )
        .await
    }

    pub async fn rename_diagnostic_wallet(
        &self,
        expected_revision: u64,
        expected: &WalletRecord,
        name: &str,
    ) -> Result<WalletState, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.inspected_state(expected_revision, expected).await?;
        let renamed = expected.try_with_wallet_name(name)?;
        if &renamed == expected {
            return Ok(state);
        }
        let diagnostics = state
            .diagnostics()
            .iter()
            .map(|record| {
                if record.wallet_index() == expected.wallet_index() {
                    renamed.clone()
                } else {
                    record.clone()
                }
            })
            .collect();
        self.commit_record_change(
            &state,
            state.profile().cloned(),
            state.cold_accounts().to_vec(),
            diagnostics,
            None,
        )
        .await
    }

    /// 只删除真实快照绑定的异常槽；清理仍走原唯一计划/墓碑实现，不临时重标成热钱包。 / Only delete the abnormal slot bound by the real snapshot; clean up the original only plan/tombstone realization, and do not temporarily re-mark it as a hot wallet.
    pub async fn delete_diagnostic_wallet(
        &self,
        expected_revision: u64,
        expected: &WalletRecord,
    ) -> Result<WalletStateSnapshot, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.inspected_state(expected_revision, expected).await?;
        let committed = self.stage_record_delete(&state, expected).await?;
        self.delete_receipt(committed, expected.account_ids()).await
    }

    async fn record_cleanup(
        &self,
        record: &WalletRecord,
    ) -> Result<Option<WalletCleanupPlan>, EngineError> {
        Ok(match record {
            WalletRecord::Profile { generation, .. } => {
                let refs = record.cleanup_refs()?;
                let operation =
                    self.operation_id_for_generation(*generation, refs.iter().copied())?;
                Some(WalletCleanupPlan::try_new(
                    operation,
                    record.wallet_index(),
                    *generation,
                    refs,
                    true,
                )?)
            }
            WalletRecord::Account { .. } => {
                // 地址/账户不一致时一并检查可证明的标识；不能选择较方便的那个来证明没有秘密。 / When the address/account is inconsistent, check the certifiable identification together; you can't choose the more convenient one to prove that there is no secret.
                for account_id in record.account_ids() {
                    if self
                        .encrypted_secrets
                        .has_account_secret(account_id)
                        .await?
                    {
                        return Err(error(
                            ContractErrorCode::Integrity,
                            "异常记录关联本机秘密，不能按冷钱包删除",
                        ));
                    }
                }
                if self.vault.has_any_wallet_key(record.wallet_index()).await? {
                    return Err(error(
                        ContractErrorCode::Integrity,
                        "异常记录关联硬件密钥，不能按冷钱包删除",
                    ));
                }
                None
            }
        })
    }

    async fn stage_record_delete(
        &self,
        state: &WalletState,
        record: &WalletRecord,
    ) -> Result<WalletState, EngineError> {
        let cleanup = self.record_cleanup(record).await?;
        if self.load_state().await? != *state {
            return Err(conflict("钱包事实已变化，请重试"));
        }
        let diagnostics = state
            .diagnostics()
            .iter()
            .filter(|entry| entry.wallet_index() != record.wallet_index())
            .cloned()
            .collect();
        let profile = if matches!(record, WalletRecord::Profile { .. }) {
            None
        } else {
            state.profile().cloned()
        };
        self.commit_record_change(
            state,
            profile,
            state.cold_accounts().to_vec(),
            diagnostics,
            cleanup,
        )
        .await
    }

    async fn finish_delete(&self, state: WalletState) -> Result<WalletState, EngineError> {
        if state.cleanup().is_some() {
            self.finish_active_cleanup(state).await
        } else {
            Ok(state)
        }
    }

    async fn delete_receipt(
        &self,
        committed: WalletState,
        ids: impl IntoIterator<Item = AccountId32>,
    ) -> Result<WalletStateSnapshot, EngineError> {
        // CAS 已确认删除；清理失败仍报告实际提交及待清理事实，重试沿原队列。 / CAS has confirmed the deletion; the failure to clean up still reports the actual submission and pending facts, and try again along the original queue.
        let state = self
            .finish_delete(committed.clone())
            .await
            .unwrap_or(committed);
        WalletStateSnapshot::deletion(&state, ids)
    }

    /// 各记录动作只构造下一份事实；真实持久化、写后异常回读仍只有commit_candidate。 / Each record action only constructs the next fact; there is still only commit_candidate for real persistence and abnormal readback after writing.
    async fn commit_record_change(
        &self,
        current: &WalletState,
        profile: Option<WalletProfile>,
        cold_accounts: Vec<ColdWalletAccount>,
        diagnostics: Vec<WalletRecord>,
        cleanup: Option<WalletCleanupPlan>,
    ) -> Result<WalletState, EngineError> {
        require_no_private_key_view(&self.scope,current)?;
        let ordered = order_after_catalog_change(current, profile.as_ref(), &cold_accounts);
        let candidate = WalletState::try_from_catalog_parts(
            next_wallet_revision(current)?,
            profile,
            cold_accounts,
            ordered,
            current.next_cold_wallet_index(),
            None,
            cleanup,
            Vec::new(),
        )?
        .try_with_diagnostics(diagnostics)?;
        let selection = retained_wallet_selection(current.active_wallet_index(), &candidate);
        self.commit_candidate(current, candidate.try_with_active_wallet(selection)?)
            .await
    }

    async fn repair_cold_record(
        &self,
        state: &WalletState,
        record: &WalletRecord,
        account_id: AccountId32,
    ) -> Result<ColdWalletAccount, EngineError> {
        if !record.mode_is_invalid() {
            return Err(conflict("合法签名模式不能通过冷重导覆盖"));
        }
        let account = record.validate_cold_identity().map_err(|_| {
            error(
                ContractErrorCode::Integrity,
                "钱包数据异常，不能重标为冷钱包",
            )
        })?;
        if account.account_id() != account_id
            || self
                .encrypted_secrets
                .has_account_secret(account_id)
                .await?
            || self
                .vault
                .has_any_wallet_key(account.wallet_index())
                .await?
        {
            return Err(error(
                ContractErrorCode::Integrity,
                "钱包数据异常，不能重标为冷钱包",
            ));
        }
        if self.load_state().await? != *state {
            return Err(conflict("钱包事实已变化，请重试"));
        }
        let mut cold = state.cold_accounts().to_vec();
        cold.push(account.clone());
        cold.sort_by_key(ColdWalletAccount::wallet_index);
        let diagnostics = state
            .diagnostics()
            .iter()
            .filter(|entry| entry.wallet_index() != record.wallet_index())
            .cloned()
            .collect();
        self.commit_record_change(state, state.profile().cloned(), cold, diagnostics, None)
            .await?;
        Ok(account)
    }

    /// 普通冷导入只读写公开状态；匹配异常记录的显式重导须完成只读秘密存在性证明。 / Ordinary cold import read-write-only public state; the explicit redirecting of matching abnormal records must complete the read-only secret existence proof.
    pub async fn import_cold_account(
        &self,
        account_id: AccountId32,
        name: &str,
    ) -> Result<ColdWalletAccount, EngineError> {
        let _guard = self.operation_gate.lock().await;
        self.import_cold_account_locked(account_id, name).await
    }

    /// CC58 导入先在合同层严格还原 AccountId，再进入与 AccountId 导入相同的唯一写路径。 / CC58 Import first strictly restores AccountId at the contract layer, and then enters the same unique write path as AccountId import.
    pub async fn import_cold_cc58_account(
        &self,
        cc58_address: &str,
        name: &str,
    ) -> Result<ColdWalletAccount, EngineError> {
        let account_id = parse_citizen_cc58_address(cc58_address,self.network.cc58_prefix)?;
        let _guard = self.operation_gate.lock().await;
        self.import_cold_account_locked(account_id, name).await
    }

    /// 公开重排入口：调用方必须基于同一 revision，且不得改变首项默认账户。 / Public rearranging entrance: The caller must be based on the same revision and must not change the first default account.
    ///
    /// 默认账户变更必须走原默认账户签名授权；这里在同一把钱包操作锁内完成 / The default account change must be authorized by the original default account signature; here it is completed in the same wallet operation lock.
    /// revision 与首项检查，避免把普通排序伪装成默认账户切换。 / Revision and the first check to avoid disguising the ordinary order as the default account switch.
    pub async fn reorder_accounts_without_default_change(
        &self,
        expected_revision: u64,
        ordered_account_ids: Vec<AccountId32>,
    ) -> Result<WalletState, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.catalog_mutation_state().await?;
        if state.revision() != expected_revision {
            return Err(conflict("钱包目录 revision 已变化，请重新读取后重排"));
        }
        if ordered_account_ids.first().copied() != state.default_account_id() {
            return Err(error(
                ContractErrorCode::InvalidArgument,
                "普通重排不得改变第一项默认账户",
            ));
        }
        self.commit_catalog_state(
            &state,
            state.cold_accounts().to_vec(),
            ordered_account_ids,
            state.next_cold_wallet_index(),
            state.active_wallet_index(),
        )
        .await
    }

    /// 仅由 Engine 的同次自助换绑证明调用；不作为无授权的公开默认账户入口。 / It is only called by the same self-service binding certificate of Engine; it is not used as an unauthorized public default account entrance.
    /// 保留完整目录 CAS，目标移到首项，其余账户相对顺序和付款选择不变。 / Keep the complete catalog CAS, move the target to the first item, and the relative order and payment selection of the remaining accounts remain unchanged.
    #[cfg(feature = "chain")]
    pub(crate) async fn commit_finalized_rebind(
        &self,
        before: &WalletStateSnapshot,
        target: AccountId32,
        ensure_current: impl Fn() -> Result<(), EngineError>,
    ) -> Result<WalletState, EngineError> {
        let _guard = self.operation_gate.lock().await;
        ensure_current()?;
        let state = self.catalog_mutation_state().await?;
        if state.revision() != before.revision()
            || state.default_account_id() != before.default_account_id()
            || state.ordered_account_ids() != before.ordered_account_ids()
        {
            return Err(conflict(
                "链上已换绑，钱包目录已变化；本机默认账户未同步，禁止重发交易",
            ));
        }
        if !state.ordered_account_ids().contains(&target)
            || state.default_account_id() == Some(target)
        {
            return Err(error(
                ContractErrorCode::Integrity,
                "换绑目标不属于冻结的其他本机账户",
            ));
        }
        let order = std::iter::once(target)
            .chain(
                state
                    .ordered_account_ids()
                    .iter()
                    .copied()
                    .filter(|id| *id != target),
            )
            .collect();
        ensure_current()?;
        self.commit_catalog_state(
            &state,
            state.cold_accounts().to_vec(),
            order,
            state.next_cold_wallet_index(),
            state.active_wallet_index(),
        )
        .await
    }

    /// 在热签或外部签名开始前，冻结 SDK 拥有的默认账户变更。 / Freeze an SDK-owned default-account mutation before either hot or external signing.
    ///
    /// 快照绑定了确切的修订版和完整的帐户集。 没有应用程序身份，CID， 业务操作或呼叫者提供的签名消息参与此钱包原语。
    /// The snapshot binds the exact revision and complete account set. No app identity, CID,
    /// business action, or caller-provided signing message participates in this wallet primitive.
    pub async fn prepare_default_account_change(
        &self,
        expected_revision: u64,
        ordered_account_ids: Vec<AccountId32>,
        ttl_seconds: u64,
    ) -> Result<DefaultAccountChangeAuthorization, EngineError> {
        if ttl_seconds == 0 || ttl_seconds > MAX_EXTERNAL_SIGNING_TTL_SECONDS {
            return Err(error(
                ContractErrorCode::InvalidArgument,
                "默认账户授权期限必须位于 1..300 秒",
            ));
        }
        let _guard = self.operation_gate.lock().await;
        let state = self.catalog_mutation_state().await?;
        if state.revision() != expected_revision {
            return Err(conflict("钱包目录 revision 已变化，请重新发起默认账户变更"));
        }
        let current_default = state
            .default_account_id()
            .ok_or_else(|| error(ContractErrorCode::InvalidState, "空钱包不能变更默认账户"))?;
        let now = self.clock.now_millis()? / 1_000;
        if now == 0 {
            return Err(error(ContractErrorCode::Unavailable, "系统时钟不可用"));
        }
        let expires_at = now
            .checked_add(ttl_seconds)
            .filter(|value| *value <= i64::MAX as u64)
            .ok_or_else(|| error(ContractErrorCode::InvalidArgument, "默认账户授权期限溢出"))?;
        let mut nonce = [0_u8; DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES];
        self.entropy.fill(&mut nonce)?;
        Ok(DefaultAccountChangeAuthorization::try_new(
            self.network.identity.genesis_hash(),
            expected_revision,
            current_default,
            state.ordered_account_ids().to_vec(),
            ordered_account_ids,
            expires_at,
            nonce,
        )?)
    }

    /// 验证原默认账户签名并原子提交冻结顺序。无效签名绝不写入；签名有效但授权过期漂移时，准确 CAS 检查仍应失败。
    /// Verify the original default account's signature and atomically commit the frozen order.
    /// Invalid signatures never write; a valid but stale authorization fails its exact CAS checks.
    pub async fn commit_default_account_change(
        &self,
        authorization: &DefaultAccountChangeAuthorization,
        signature: impl Into<AccountSignature>,
    ) -> Result<WalletState, EngineError> {
        self.require_default_change_current(authorization)?;
        let intent = authorization.signing_intent()?;
        let message = intent.signing_message()?;
        let verified = crate::sign::verify(
            authorization.current_default_account_id(),
            message,
            signature,
        )?;
        if !verified {
            return Err(error(
                ContractErrorCode::Integrity,
                "默认账户变更签名未通过原默认账户复核",
            ));
        }

        let _guard = self.operation_gate.lock().await;
        self.require_default_change_current(authorization)?;
        let state = self.catalog_mutation_state().await?;
        if state.revision() != authorization.expected_revision()
            || state.default_account_id() != Some(authorization.current_default_account_id())
            || state.ordered_account_ids() != authorization.before_account_ids()
        {
            return Err(conflict(
                "签名期间钱包 revision、原默认账户或账户闭集已经变化",
            ));
        }
        self.commit_catalog_state(
            &state,
            state.cold_accounts().to_vec(),
            authorization.ordered_account_ids().to_vec(),
            state.next_cold_wallet_index(),
            state.active_wallet_index(),
        )
        .await
    }

    fn require_default_change_current(
        &self,
        authorization: &DefaultAccountChangeAuthorization,
    ) -> Result<(), EngineError> {
        let now = self.clock.now_millis()? / 1_000;
        if now == 0 || now >= authorization.expires_at() {
            return Err(error(ContractErrorCode::Timeout, "默认账户变更授权已过期"));
        }
        Ok(())
    }

    /// 冷账户改名只变更公开展示事实，不生成或访问任何秘密。 / The name change of the cold account only changes the facts of public display, and does not generate or access any secrets.
    pub async fn rename_cold_account(
        &self,
        account_id: AccountId32,
        name: &str,
    ) -> Result<ColdWalletAccount, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.catalog_mutation_state().await?;
        let Some(position) = state
            .cold_accounts()
            .iter()
            .position(|account| account.account_id() == account_id)
        else {
            return Err(error(ContractErrorCode::NotFound, "冷账户不存在"));
        };
        let mut cold_accounts = state.cold_accounts().to_vec();
        let renamed = cold_accounts[position].try_with_name(name)?;
        cold_accounts[position] = renamed.clone();
        self.commit_catalog_state(
            &state,
            cold_accounts,
            state.ordered_account_ids().to_vec(),
            state.next_cold_wallet_index(),
            state.active_wallet_index(),
        )
        .await?;
        Ok(renamed)
    }

    /// 删除冷账户只移除公开事实和全局顺序项；已分配 wallet index 永不复用。 / Deleting cold accounts only removes public facts and global sequence items; the allocated wallet index will never be reused.
    pub async fn delete_cold_account(&self, account_id: AccountId32) -> Result<(), EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.catalog_mutation_state().await?;
        self.delete_cold_locked(&state, account_id).await?;
        Ok(())
    }

    async fn delete_cold_locked(
        &self,
        state: &WalletState,
        account_id: AccountId32,
    ) -> Result<WalletState, EngineError> {
        let Some(position) = state
            .cold_accounts()
            .iter()
            .position(|account| account.account_id() == account_id)
        else {
            return Err(error(ContractErrorCode::NotFound, "冷账户不存在"));
        };
        let mut cold_accounts = state.cold_accounts().to_vec();
        cold_accounts.remove(position);
        let ordered = state
            .ordered_account_ids()
            .iter()
            .copied()
            .filter(|candidate| *candidate != account_id)
            .collect();
        self.commit_catalog_state(
            state,
            cold_accounts,
            ordered,
            state.next_cold_wallet_index(),
            state.active_wallet_index(),
        )
        .await
    }

    /// 查询稳定账户的签名分流；未完成 provisioning 的热账户不会提前可见。 / Check the signature diversion of the stable account; the hot account that has not completed provisioning will not be visible in advance.
    pub async fn account_sign_mode(
        &self,
        account_id: AccountId32,
    ) -> Result<Option<WalletSignMode>, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.load_state().await?;
        if stable_profile(&state)
            .as_ref()
            .is_some_and(|profile| profile.account_by_id(account_id).is_some())
        {
            Ok(Some(WalletSignMode::Hot))
        } else if state.cold_account_by_id(account_id).is_some() {
            Ok(Some(WalletSignMode::Cold))
        } else {
            Ok(None)
        }
    }

    /// 完整验证硬件密钥、每个密文和 child 公钥后才返回可用 profile。 / After fully verifying the hardware key, each crypton and child public key, the available profile will be returned.
    pub async fn usable_profile(&self) -> Result<Option<WalletProfile>, EngineError> {
        let _guard = self.operation_gate.lock().await;
        self.usable_profile_locked().await
    }

    /// 生成一次性助记词会话，但不持久化任何钱包事实。 / Generate a one-time mnemonic phrase session, but do not persist any wallet facts.
    pub async fn prepare_create(
        &self,
        word_count: WalletWordCount,
        password: Zeroizing<String>,
    ) -> Result<PreparedWalletCreation, EngineError> {
        let _guard = self.operation_gate.lock().await;
        require_secure_device(self.vault.as_ref()).await?;
        let state = self.reconcile_locked().await?;
        if state.has_hot_wallet_record() {
            return Err(error(
                ContractErrorCode::InvalidState,
                "当前设备已经存在热钱包或待处理的异常热钱包",
            ));
        }

        let mnemonic = generate_mnemonic(self.entropy.as_ref(), word_count)?;
        Ok(PreparedWalletCreation { mnemonic, password })
    }

    /// 用户已经确认备份后，消费一次性会话并提交钱包。 / After the user has confirmed the backup, consume the one-time session and submit the wallet.
    ///
    /// 此方法之前的崩溃不会留下持久钱包；进入本方法前用户已经取得恢复词，因此提交后的 / The previous crash of this method will not leave a persistent wallet; before entering this method, the user has obtained the recovery word, so after submission
    /// 进程终止不会形成“设备有钱包但用户从未见过助记词”的不可恢复状态。 / Process termination will not form an irrecoverable state of "the device has a wallet but the user has never seen the mnemonic phrase".
    pub async fn commit_create_after_backup(
        &self,
        prepared: PreparedWalletCreation,
    ) -> Result<WalletProfile, EngineError> {
        let _guard = self.operation_gate.lock().await;
        require_secure_device(self.vault.as_ref()).await?;
        let state = self.reconcile_locked().await?;
        if state.has_hot_wallet_record() {
            return Err(error(
                ContractErrorCode::InvalidState,
                "当前设备已经存在热钱包或待处理的异常热钱包",
            ));
        }

        let (profile, pending, plan) = self
            .prepare_new_wallet(
                &prepared.mnemonic,
                &prepared.password,
                WalletOrigin::Created,
            )
            .await?;
        let expected_profile = profile.clone();
        let claimed = self
            .commit_state(
                &state,
                Some(profile),
                Some(plan.clone()),
                None,
                state.cleanup_queue().to_vec(),
            )
            .await?;
        if let Err(original) = self.finish_provisioning(&claimed, pending).await {
            self.rollback_provisioning(&plan).await?;
            return Err(original);
        }
        Ok(expected_profile)
    }

    pub async fn import(
        &self,
        mnemonic: &SecretBuffer,
        password: &str,
    ) -> Result<WalletProfile, EngineError> {
        let _guard = self.operation_gate.lock().await;
        require_secure_device(self.vault.as_ref()).await?;
        let state = self.reconcile_locked().await?;
        if state.has_hot_wallet_record() {
            return Err(error(
                ContractErrorCode::InvalidState,
                "当前设备已经存在热钱包或待处理的异常热钱包",
            ));
        }
        let (profile, pending, plan) = self
            .prepare_new_wallet(mnemonic, password, WalletOrigin::Imported)
            .await?;
        let claimed = self
            .commit_state(
                &state,
                Some(profile),
                Some(plan.clone()),
                None,
                state.cleanup_queue().to_vec(),
            )
            .await?;
        if let Err(original) = self.finish_provisioning(&claimed, pending).await {
            self.rollback_provisioning(&plan).await?;
            return Err(original);
        }
        self.profiles
            .load()
            .await?
            .profile()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::Integrity, "导入钱包完成后 profile 缺失"))
    }

    /// 按显式签名算法追加指定账户序号。 / Add the specified account serial number according to the explicit signature algorithm.
    pub async fn add_accounts(
        &self,
        mnemonic: &SecretBuffer,
        password: &str,
        indices: &[u32],
        algorithm: mldsa::AccountAlgorithm,
    ) -> Result<WalletProfile, EngineError> {
        let _guard = self.operation_gate.lock().await;
        require_secure_device(self.vault.as_ref()).await?;
        let state = self.reconcile_locked().await?;
        self.add_accounts_locked(mnemonic, password, Some(indices), algorithm, state)
            .await
    }

    /// 在同一操作门内计算所选签名方式的下一个序号并提交。 / Calculate the next serial number of the selected signature method in the same operation gate and submit it.
    pub async fn add_next_account(
        &self,
        mnemonic: &SecretBuffer,
        password: &str,
        algorithm: mldsa::AccountAlgorithm,
    ) -> Result<WalletProfile, EngineError> {
        let _guard = self.operation_gate.lock().await;
        require_secure_device(self.vault.as_ref()).await?;
        let state = self.reconcile_locked().await?;
        self.add_accounts_locked(mnemonic, password, None, algorithm, state)
            .await
    }

    async fn add_accounts_locked(
        &self,
        mnemonic: &SecretBuffer,
        password: &str,
        indices: Option<&[u32]>,
        algorithm: mldsa::AccountAlgorithm,
        state: WalletState,
    ) -> Result<WalletProfile, EngineError> {
        mldsa::AccountAlgorithm::from_option(algorithm as u32)
            .map_err(|message| error(ContractErrorCode::Unsupported, message))?;
        if indices.is_some_and(|items| items.is_empty() || items.len() > 1990) {
            return Err(error(
                ContractErrorCode::InvalidArgument,
                "追加账户序号列表必须包含 1..1990 项",
            ));
        }
        let profile = state
            .profile()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "钱包不存在"))?;
        let mut unique = BTreeSet::new();
        if let Some(indices) = indices {
            for index in indices {
                if *index == 0 || *index > MAX_WALLET_ACCOUNT_INDEX || !unique.insert(*index) {
                    return Err(error(
                        ContractErrorCode::InvalidArgument,
                        "追加账户序号必须唯一且位于 1..19890604",
                    ));
                }
            }
        }
        self.require_existing_profile_secrets(&profile).await?;

        // 一次派生同时核对钱包归属和序号；不保存算法标签，也不按显示名称判断算法。 / Check the wallet attribution and serial number at the same time; do not save the algorithm label, and do not judge the algorithm according to the display name.
        let check_indices: Vec<_> = std::iter::once(0)
            .chain(if indices.is_none() {
                profile
                    .accounts()
                    .iter()
                    .map(WalletAccount::index)
                    .collect::<Vec<_>>()
            } else {
                unique.iter().copied().collect()
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let checked = derive_wallet_accounts(mnemonic, password, &check_indices)?;
        let zero = checked
            .iter()
            .find(|item| item.index() == 0)
            .ok_or_else(|| error(ContractErrorCode::Internal, "账户0归属派生结果缺失"))?;
        if zero.public_key().as_bytes() != profile.master_account_id().as_bytes()
            && zero.pq_account_id()? != profile.master_account_id()
        {
            return Err(error(
                ContractErrorCode::AuthenticationRequired,
                "助记词或 password 与当前钱包不符",
            ));
        }
        if indices.is_none() {
            let classical: std::collections::BTreeMap<_, _> = checked
                .iter()
                .map(|item| (item.index(), item.public_key()))
                .collect();
            let highest = profile
                .accounts()
                .iter()
                .filter(|account| {
                    let is_sr = classical
                        .get(&account.index())
                        .is_some_and(|key| key.as_bytes() == account.account_id().as_bytes());
                    is_sr == (algorithm == mldsa::AccountAlgorithm::Sr25519)
                })
                .map(WalletAccount::index)
                .max();
            let next = highest
                .map_or(Some(0), |index| index.checked_add(1))
                .filter(|index| *index <= MAX_WALLET_ACCOUNT_INDEX)
                .ok_or_else(|| {
                    error(
                        ContractErrorCode::InvalidArgument,
                        "没有可追加的下一个账户编号",
                    )
                })?;
            unique.insert(next);
        }
        let sorted_indices: Vec<_> = unique.iter().copied().collect();
        let derived = if indices.is_some() {
            checked
                .into_iter()
                .filter(|item| unique.contains(&item.index()))
                .collect::<Vec<_>>()
        } else {
            derive_wallet_accounts(mnemonic, password, &sorted_indices)?
        };
        let mut candidates = Vec::with_capacity(derived.len());
        for child in derived {
            let account_id = match algorithm {
                mldsa::AccountAlgorithm::Sr25519 => {
                    AccountId32::from_bytes(*child.public_key().as_bytes())
                }
                mldsa::AccountAlgorithm::Mldsa65 => child.pq_account_id()?,
            };
            if profile.account_by_id(account_id).is_some() {
                return Err(error(
                    ContractErrorCode::InvalidArgument,
                    "所选签名方式的账户序号已存在",
                ));
            }
            candidates.push((child, account_id));
        }
        let generation = profile.generation();
        let mut forbidden: BTreeSet<[u8; 16]> = profile
            .accounts()
            .iter()
            .map(|account| *account.secret_ref().owner().as_bytes())
            .collect();
        forbidden.insert(*generation.as_bytes());
        let mut owners = Vec::with_capacity(unique.len());
        for _ in &unique {
            let owner = mint_owner(self.entropy.as_ref(), &forbidden)?;
            forbidden.insert(owner);
            owners.push(SecretOwner::from_bytes(owner));
        }
        let operation_id = mint_owner(self.entropy.as_ref(), &forbidden)?;
        // 一次认证覆盖本请求固定的完整序号集合；不打开已有账户秘密。 / One authentication covers the fixed complete serial number set of this request; do not open the existing account secret.
        self.require_add_active()?;
        self.vault
            .authorize_add_accounts(operation_id, profile.wallet_index(), generation)
            .await?;
        self.require_add_active()?;
        if self.load_state().await? != state {
            return Err(conflict("追加认证期间钱包状态已变化"));
        }
        let created_at = self.clock.now_millis()?;
        let mut added = Vec::with_capacity(candidates.len());
        let mut pending = Vec::with_capacity(candidates.len());
        for ((derived, account_id), owner) in candidates.into_iter().zip(owners) {
            let secret_ref =
                SecretRef::account_mini_secret(CITIZEN_WALLET_INDEX, generation, owner, account_id);
            let algorithm_label = if algorithm == mldsa::AccountAlgorithm::Sr25519 {
                "经典"
            } else {
                "量子"
            };
            let full_name = format!("{algorithm_label}账户{}", derived.index());
            // 长编号仍保留完整数值；仅缩短本机标签前缀，不改变派生路径或编号上限。 / The long number still retains the complete value; only shorten the local label prefix without changing the derived path or the upper limit of the number.
            let name = if full_name.chars().count() <= MAX_WALLET_ACCOUNT_NAME_SCALARS {
                full_name
            } else {
                format!("{algorithm_label}{}", derived.index())
            };
            let account = WalletAccount::try_new(
                derived.index(),
                account_id,
                secret_ref,
                citizen_cc58_address(account_id,self.network.cc58_prefix),
                name,
                created_at,
            )?;
            added.push(account);
            pending.push(PendingSecret {
                secret_ref,
                secret: derived.into_secret(),
            });
        }
        let mut accounts = profile.accounts().to_vec();
        accounts.extend(added.iter().cloned());
        let target = WalletProfile::try_new(
            profile.wallet_index(),
            generation,
            profile.master_account_id(),
            profile.origin(),
            profile.created_at_millis(),
            profile.active_account_id(),
            accounts,
        )?
        .try_with_wallet_name(profile.wallet_name())?;
        let plan = WalletProvisioningPlan::try_new(
            operation_id,
            CITIZEN_WALLET_INDEX,
            generation,
            Some(profile),
            added.iter().map(WalletAccount::secret_ref).collect(),
            false,
        )?;
        let claimed = self
            .commit_state(
                &state,
                Some(target.clone()),
                Some(plan.clone()),
                None,
                state.cleanup_queue().to_vec(),
            )
            .await?;
        if let Err(original) = self.finish_provisioning(&claimed, pending).await {
            self.rollback_provisioning(&plan).await?;
            return Err(original);
        }
        // 返回本次真实提交的profile，不在解锁后额外查询并把后续读取失败误报为未追加。 / Return to the profile of the real submission this time, do not make an additional query after unlocking, and misreport the subsequent reading failure as not added.
        Ok(target)
    }

    pub async fn set_active_account(
        &self,
        account_id: AccountId32,
    ) -> Result<WalletProfile, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.reconcile_locked().await?;
        let profile = state
            .profile()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "钱包不存在"))?
            .try_with_active_account(account_id)?;
        let committed = self
            .commit_state(
                &state,
                Some(profile),
                None,
                None,
                state.cleanup_queue().to_vec(),
            )
            .await?;
        committed
            .profile()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::Integrity, "active profile 写入后缺失"))
    }

    pub async fn rename_account(
        &self,
        account_id: AccountId32,
        name: &str,
    ) -> Result<WalletProfile, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.load_state().await?;
        require_no_private_key_view(&self.scope,&state)?;
        if state.provisioning().is_some()
            || state.cleanup().is_some()
            || !state.cleanup_queue().is_empty()
        {
            return Err(error(
                ContractErrorCode::InvalidState,
                "钱包仍有未完成的本机操作计划",
            ));
        }
        let profile = state
            .profile()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "钱包不存在"))?
            .try_with_account_name(account_id, name)?;
        let committed = self
            .commit_state(&state, Some(profile), None, None, Vec::new())
            .await?;
        committed
            .profile()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::Integrity, "重命名写入后 profile 缺失"))
    }

    pub async fn delete_account(&self, account_id: AccountId32) -> Result<(), EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.reconcile_locked().await?;
        let committed = self.delete_hot_locked(&state, account_id).await?;
        self.finish_delete(committed).await?;
        Ok(())
    }

    pub(crate) async fn delete_account_any(
        &self,
        account_id: AccountId32,
        hardware: Result<(), EngineError>,
    ) -> Result<WalletStateSnapshot, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.load_state().await?;
        if state
            .cold_accounts()
            .iter()
            .any(|account| account.account_id() == account_id)
        {
            require_stable_catalog(&self.scope,&state)?;
            let committed = self.delete_cold_locked(&state, account_id).await?;
            return WalletStateSnapshot::deletion(&committed, [account_id]);
        }
        if !stable_profile(&state)
            .is_some_and(|profile| profile.account_by_id(account_id).is_some())
        {
            return Err(error(ContractErrorCode::NotFound, "钱包账户不存在"));
        }
        hardware?;
        let state = self.reconcile_locked().await?;
        let committed = self.delete_hot_locked(&state, account_id).await?;
        self.delete_receipt(committed, [account_id]).await
    }

    async fn delete_hot_locked(
        &self,
        state: &WalletState,
        account_id: AccountId32,
    ) -> Result<WalletState, EngineError> {
        let profile = state
            .profile()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "钱包不存在"))?;
        let account = profile
            .account_by_id(account_id)
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "账户不存在"))?;
        if account.index() == 0 {
            if profile.accounts().len() > 1 {
                return Err(error(
                    ContractErrorCode::InvalidState,
                    "账户0是钱包锚点，存在其它账户时不能单独删除",
                ));
            }
            return self
                .stage_record_delete(state, &WalletRecord::from_profile(&profile))
                .await;
        }
        let (next_profile, removed) = profile.try_without_child_account(account_id)?;
        let operation_id = self.operation_id_for_profile(&profile)?;
        let cleanup = WalletCleanupPlan::try_new(
            operation_id,
            profile.wallet_index(),
            profile.generation(),
            vec![removed.secret_ref()],
            false,
        )?;
        self.commit_state(
            state,
            Some(next_profile),
            None,
            Some(cleanup),
            state.cleanup_queue().to_vec(),
        )
        .await
    }

    /// 擦除同一个目录和已确认的秘密，不建立另一份队列；空目录允许重试。 / Erase the same directory and confirmed secrets, and do not establish another queue; empty directories allow retry.
    pub(crate) async fn wipe_wallets(
        &self,
        hardware: Result<(), EngineError>,
    ) -> Result<WalletStateSnapshot, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let current = self.load_state().await?;
        if current.profile().is_some()
            || current.provisioning().is_some()
            || current.cleanup().is_some()
            || !current.cleanup_queue().is_empty()
            || !current.diagnostics().is_empty()
        {
            hardware?;
        }
        let state = self.reconcile_locked().await?;
        let ids = state
            .ordered_account_ids()
            .iter()
            .copied()
            .chain(
                state
                    .diagnostics()
                    .iter()
                    .flat_map(WalletRecord::account_ids),
            )
            .collect::<Vec<_>>();
        let mut cleanup = None;
        if let Some(profile) = state.profile() {
            cleanup = self
                .record_cleanup(&WalletRecord::from_profile(profile))
                .await?;
        }
        for record in state.diagnostics() {
            if let Some(plan) = self.record_cleanup(record).await? {
                if cleanup.is_some() {
                    return Err(error(ContractErrorCode::Integrity, "钱包擦除包含多个热槽"));
                }
                cleanup = Some(plan);
            }
        }
        if state.profile().is_none()
            && state.cold_accounts().is_empty()
            && state.diagnostics().is_empty()
        {
            return WalletStateSnapshot::deletion(&state, ids);
        }
        let committed = self
            .commit_record_change(&state, None, Vec::new(), Vec::new(), cleanup)
            .await?;
        self.delete_receipt(committed, ids).await
    }

    /// 原“签名并删除”的无UI原子动作；擦除继续使用delete_wallet，不新增认证。 / The original "sign and delete" non-UI atomic action; erase to continue to use delete_wallet, no new authentication.
    pub async fn sign_and_delete_wallet(&self) -> Result<WalletStateSnapshot, EngineError> {
        let _guard = self.operation_gate.lock().await;
        let state = self.reconcile_locked().await?;
        require_no_private_key_view(&self.scope,&state)?;
        let profile = state
            .profile()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "钱包不存在"))?;
        // 仅本机使用的随机挑战，不构造链/QR协议，也不把签名或秘密交给宿主。 / Random challenges used only by the machine do not construct the chain/QR protocol, and do not hand over the signature or secret to the host.
        let mut nonce = [0_u8; 32];
        self.entropy.fill(&mut nonce)?;
        let mut challenge = Vec::with_capacity(80);
        challenge.extend_from_slice(&nonce);
        challenge.extend_from_slice(profile.master_account_id().as_bytes());
        challenge.extend_from_slice(profile.generation().as_bytes());
        let signing = SigningService::new(
                Arc::clone(&self.network),
                &self.scope,
            self.vault.clone(),
            self.profiles.clone(),
            self.encrypted_secrets.clone(),
        );
        let signature = signing
            .sign_locked(profile.master_account_id(), challenge.clone(), &|| Ok(()))
            .await?;
        if !crate::sign::verify(profile.master_account_id(), challenge, signature)? {
            return Err(error(
                ContractErrorCode::Integrity,
                "删除钱包授权签名验证失败",
            ));
        }
        let current = self.load_state().await?;
        if current != state {
            return Err(conflict("钱包在签名删除授权期间发生变化"));
        }
        // 授权/删除共享操作门和代际，最终只调用既有CAS与清理恢复实现。 / Authorize/delete shared operation gate and intergenerational, and finally only call the existing CAS and clean-up recovery implementation.
        let record = WalletRecord::from_profile(&profile);
        let committed = self.stage_record_delete(&current, &record).await?;
        self.delete_receipt(committed, record.account_ids()).await
    }

    pub async fn reconcile_cleanup(&self) -> Result<(), EngineError> {
        let _guard = self.operation_gate.lock().await;
        self.reconcile_locked().await?;
        Ok(())
    }

    async fn prepare_new_wallet(
        &self,
        mnemonic: &SecretBuffer,
        password: &str,
        origin: WalletOrigin,
    ) -> Result<(WalletProfile, Vec<PendingSecret>, WalletProvisioningPlan), EngineError> {
        let generation_bytes = mint_owner(self.entropy.as_ref(), &BTreeSet::new())?;
        let generation = VaultGeneration::from_bytes(generation_bytes);
        let mut forbidden = BTreeSet::from([generation_bytes]);
        let derived = derive_wallet_accounts(mnemonic, password, &[0, 1, 2])?;
        let legacy_allowed = mldsa::legacy_derivation_allowed();
        let count = derived.len() * if legacy_allowed { 2 } else { 1 };
        let created_at = self.clock.now_millis()?;
        let mut accounts = Vec::with_capacity(count);
        let mut pending = Vec::with_capacity(count);
        for child in derived {
            let index = child.index();
            let classical = legacy_allowed
                .then(|| (AccountId32::from_bytes(*child.public_key().as_bytes()), "经典"));
            let quantum = (child.pq_account_id()?, "量子");
            let secret = child.into_secret();
            for (account_id, kind) in classical.into_iter().chain(std::iter::once(quantum)) {
                let owner_bytes = mint_owner(self.entropy.as_ref(), &forbidden)?;
                forbidden.insert(owner_bytes);
                let secret_ref = SecretRef::account_mini_secret(
                    CITIZEN_WALLET_INDEX,
                    generation,
                    SecretOwner::from_bytes(owner_bytes),
                    account_id,
                );
                accounts.push(WalletAccount::try_new(
                    index,
                    account_id,
                    secret_ref,
                    citizen_cc58_address(account_id,self.network.cc58_prefix),
                    format!("{kind}账户{index}"),
                    created_at,
                )?);
                // 金库密文按真实账户绑定；受控缓冲区只在封装期间持有秘密副本。 / The vault secret text is bound to the real account; the controlled buffer only holds a secret copy during the encapsulation period.
                pending.push(PendingSecret {
                    secret_ref,
                    secret: secret.with_secret(|bytes| SecretBuffer::try_new(bytes.to_vec()))?,
                });
            }
        }
        // 目录仍从当前构建的默认签名方式的账户0开始。 / The directory still starts from the account 0 of the default signature method currently built.
        let primary_id = accounts
            .first()
            .map(WalletAccount::account_id)
            .ok_or_else(|| error(ContractErrorCode::Internal, "账户0派生未返回结果"))?;
        let operation_id = mint_owner(self.entropy.as_ref(), &forbidden)?;
        let refs = accounts.iter().map(WalletAccount::secret_ref).collect();
        let profile = WalletProfile::try_new(
            CITIZEN_WALLET_INDEX,
            generation,
            primary_id,
            origin,
            created_at,
            primary_id,
            accounts,
        )?;
        let plan = WalletProvisioningPlan::try_new(
            operation_id,
            CITIZEN_WALLET_INDEX,
            generation,
            None,
            refs,
            true,
        )?;
        Ok((profile, pending, plan))
    }

    async fn finish_provisioning(
        &self,
        claimed: &WalletState,
        pending: Vec<PendingSecret>,
    ) -> Result<(), EngineError> {
        let plan = claimed
            .provisioning()
            .ok_or_else(|| error(ContractErrorCode::Integrity, "provisioning 计划缺失"))?;
        let operation_id = *plan.operation_id();
        // 新钱包只初始化一次；追加计划保留 previous_profile，必须复用原硬件密钥。 / The new wallet is only initialized once; the additional plan keeps the previous_profile, and the original hardware key must be reused.
        if plan.previous_profile().is_none() {
            let latest = self.load_state().await?;
            if latest.provisioning() != Some(plan) || latest.profile() != claimed.profile() {
                return Err(conflict("密钥初始化前 provisioning 所有权已变化"));
            }
            self.vault
                .ensure_wallet_key(operation_id, plan.wallet_index(), plan.generation())
                .await?;
        }
        let adding = plan.previous_profile().is_some();
        let mut saved = Vec::with_capacity(pending.len());
        for pending_secret in pending {
            if adding {
                self.require_add_active()?;
            }
            let secret_ref = pending_secret.secret_ref;
            // 账户身份在加密前由真实派生秘密反证，不能只相信调用方的公开字段。 / The account identity is derived from the truth before encryption, and the public field of the caller cannot only be trusted.
            if !crate::sign::matches_account(&pending_secret.secret, secret_ref.account_id())? {
                return Err(error(
                    ContractErrorCode::Integrity,
                    "待保存秘密与账户不一致",
                ));
            }
            saved.push((
                secret_ref,
                self.persist_secret(operation_id, pending_secret).await?,
            ));
        }
        if adding {
            self.require_add_active()?;
        }
        self.verify_provisioned(claimed, &saved).await?;
        if adding {
            self.require_add_active()?;
        }
        let latest = self.load_state().await?;
        if latest.profile() != claimed.profile()
            || latest.provisioning() != claimed.provisioning()
            || latest.cleanup().is_some()
        {
            return Err(conflict("provisioning 完成前公开事实已改变"));
        }
        if adding {
            self.require_add_active()?;
        }
        self.commit_state(
            &latest,
            latest.profile().cloned(),
            None,
            None,
            latest.cleanup_queue().to_vec(),
        )
        .await?;
        Ok(())
    }

    async fn persist_secret(
        &self,
        operation_id: [u8; 16],
        pending: PendingSecret,
    ) -> Result<crate::wallet::vault::EncryptedSecretEnvelope, EngineError> {
        // 封装前后都核对持久所有权；追加不能因复用硬件钥而绕过账户级操作隔离。 / Check the persistent ownership before and after encapsulation; add that you can't bypass the account-level operation isolation due to the reuse of hardware keys.
        self.require_secret_write_ownership(operation_id, pending.secret_ref)
            .await?;
        let envelope = self
            .vault
            .seal(operation_id, pending.secret_ref, pending.secret)
            .await?;
        self.require_secret_write_ownership(operation_id, pending.secret_ref)
            .await?;
        let current = self.encrypted_secrets.load(pending.secret_ref).await?;
        match current.state() {
            EncryptedSecretBlobState::Vacant => {}
            EncryptedSecretBlobState::Sealed {
                provisioning_operation_id,
                envelope: existing,
            } if *provisioning_operation_id == operation_id && existing == &envelope => {
                return Ok(envelope);
            }
            EncryptedSecretBlobState::Sealed { .. } => {
                return Err(conflict("秘密引用已经由不同 provisioning 或密文占用"));
            }
            EncryptedSecretBlobState::Tombstone { .. } => {
                return Err(conflict("秘密引用已经退休，late writer 不得复活密文"));
            }
        }
        let candidate = EncryptedSecretBlobState::Sealed {
            provisioning_operation_id: operation_id,
            envelope: envelope.clone(),
        };
        match self
            .encrypted_secrets
            .compare_and_swap(pending.secret_ref, current.revision(), candidate.clone())
            .await
        {
            Ok(snapshot) if snapshot.state() == &candidate => Ok(envelope.clone()),
            Ok(_) => Err(error(
                ContractErrorCode::Integrity,
                "设备密文写入后返回了不同事实",
            )),
            Err(write_error) => {
                let observed = self.encrypted_secrets.load(pending.secret_ref).await;
                if observed
                    .as_ref()
                    .is_ok_and(|snapshot| snapshot.state() == &candidate)
                {
                    Ok(envelope)
                } else {
                    Err(EngineError::from(write_error))
                }
            }
        }
    }

    /// seal 可跨越其它进程的恢复动作；返回后必须重新核对公开所有权。 / Seal can cross the recovery action of other processes; after returning, the public ownership must be rechecked.
    /// 最后的跨存储竞态仍由 blob tombstone 与 vault generation retirement 双重封死。 / The final cross-storage competition is still blocked by blob tombstone and vault generation retirement.
    async fn require_secret_write_ownership(
        &self,
        operation_id: [u8; 16],
        secret_ref: SecretRef,
    ) -> Result<(), EngineError> {
        let state = self.load_state().await?;
        let provisioning_owns = state.provisioning().is_some_and(|plan| {
            plan.operation_id() == &operation_id && plan.secret_refs().contains(&secret_ref)
        });
        let committed_owns = state.provisioning().is_none()
            && state.profile().is_some_and(|profile| {
                profile
                    .accounts()
                    .iter()
                    .any(|account| account.secret_ref() == secret_ref)
            });
        if provisioning_owns || committed_owns {
            Ok(())
        } else {
            Err(conflict("provisioning/profile 已不再拥有该秘密引用"))
        }
    }

    async fn verify_provisioned(
        &self,
        expected: &WalletState,
        saved: &[(SecretRef, crate::wallet::vault::EncryptedSecretEnvelope)],
    ) -> Result<(), EngineError> {
        let persisted = self.load_state().await?;
        if persisted.profile() != expected.profile()
            || persisted.provisioning() != expected.provisioning()
            || persisted.cleanup() != expected.cleanup()
        {
            return Err(conflict("provisioning 写入后公开事实复核失败"));
        }
        let plan = persisted
            .provisioning()
            .ok_or_else(|| error(ContractErrorCode::Integrity, "provisioning 计划缺失"))?;
        if !self
            .vault
            .has_wallet_key(plan.wallet_index(), plan.generation())
            .await?
        {
            return Err(error(
                ContractErrorCode::Integrity,
                "钱包硬件密钥写入后复核失败",
            ));
        }
        if saved.len() != plan.secret_refs().len() {
            return Err(error(
                ContractErrorCode::Integrity,
                "保存结果数量与计划不一致",
            ));
        }
        for (secret_ref, envelope) in saved {
            if !plan.secret_refs().contains(secret_ref) {
                return Err(error(
                    ContractErrorCode::Integrity,
                    "保存结果不属于当前计划",
                ));
            }
            let snapshot = self.encrypted_secrets.load(*secret_ref).await?;
            if !matches!(snapshot.state(), EncryptedSecretBlobState::Sealed {
                provisioning_operation_id, envelope: observed
            } if provisioning_operation_id == plan.operation_id() && observed == envelope)
            {
                return Err(error(
                    ContractErrorCode::Integrity,
                    "账户密文持久回读不一致",
                ));
            }
        }
        if plan.previous_profile().is_none() {
            // 所有账户已逐份核对派生归属、封装结果与持久字节；同代际硬件解封只验收主账户一次。 / All accounts have been checked for derivative attribution, encapsulation results and persistent bytes one; the inter-generation hardware unblocking only accepts the main account once.
            // 不按账户数量重复请求认证，也不缓存认证结果；追加继续沿用原整批认证。 / Do not repeatedly request authentication according to the number of accounts, and do not cache the authentication results; continue to use the original batch of authentication.
            let profile = persisted
                .profile()
                .ok_or_else(|| conflict("新钱包验收缺少公开账户事实"))?;
            let (primary_ref, _) = saved
                .iter()
                .find(|(secret_ref, _)| secret_ref.account_id() == profile.master_account_id())
                .ok_or_else(|| conflict("新钱包验收缺少主账户密文"))?;
            self.require_secret_matches(*primary_ref).await?;
        }
        Ok(())
    }

    async fn usable_profile_locked(&self) -> Result<Option<WalletProfile>, EngineError> {
        let state = self.load_state().await?;
        let profile = stable_profile(&state);
        let Some(profile) = profile else {
            return Ok(None);
        };
        if state.cleanup().is_some()
            || !self
                .vault
                .has_wallet_key(profile.wallet_index(), profile.generation())
                .await?
        {
            return Ok(None);
        }
        for account in profile.accounts() {
            if !self.secret_is_usable(account.secret_ref()).await? {
                return Ok(None);
            }
        }
        if self.load_state().await? != state {
            return Err(conflict("钱包完整核验期间公开事实发生变化"));
        }
        Ok(Some(profile))
    }

    async fn require_existing_profile_secrets(
        &self,
        profile: &WalletProfile,
    ) -> Result<(), EngineError> {
        if !self
            .vault
            .has_wallet_key(profile.wallet_index(), profile.generation())
            .await?
        {
            return Err(error(
                ContractErrorCode::AuthenticationRequired,
                "钱包硬件密钥不存在",
            ));
        }
        for account in profile.accounts() {
            let snapshot = self.encrypted_secrets.load(account.secret_ref()).await?;
            if snapshot.envelope().is_none() {
                return Err(error(
                    ContractErrorCode::Integrity,
                    "现有账户设备密文不存在",
                ));
            }
        }
        Ok(())
    }

    async fn require_secret_matches(&self, secret_ref: SecretRef) -> Result<(), EngineError> {
        let snapshot = self.encrypted_secrets.load(secret_ref).await?;
        let envelope = snapshot
            .envelope()
            .cloned()
            .ok_or_else(|| error(ContractErrorCode::NotFound, "账户设备密文不存在"))?;
        let secret = self.vault.open(secret_ref, envelope).await?;
        if !crate::sign::matches_account(&secret, secret_ref.account_id())? {
            return Err(error(
                ContractErrorCode::Integrity,
                "设备密文与 AccountId 不一致",
            ));
        }
        Ok(())
    }

    /// `usable_profile` 只把“密文缺失/公钥错配”解释为不可用；仓储、认证和金库异常 / `usable_profile` only interprets "missing cidtext/public key mismatch" as unavailable; warehousing, authentication and vault abnormalities
    /// 必须原样上抛，不能伪装成设备上没有钱包。 / It must be thrown away as it is, and you can't pretend that there is no wallet on the device.
    async fn secret_is_usable(&self, secret_ref: SecretRef) -> Result<bool, EngineError> {
        let snapshot = self.encrypted_secrets.load(secret_ref).await?;
        let Some(envelope) = snapshot.envelope().cloned() else {
            return Ok(false);
        };
        let secret = self.vault.open(secret_ref, envelope).await?;
        crate::sign::matches_account(&secret, secret_ref.account_id()).map_err(EngineError::from)
    }

    fn operation_id_for_profile(&self, profile: &WalletProfile) -> Result<[u8; 16], EngineError> {
        self.operation_id_for_generation(
            profile.generation(),
            profile.accounts().iter().map(WalletAccount::secret_ref),
        )
    }
    fn operation_id_for_generation(
        &self,
        generation: VaultGeneration,
        refs: impl IntoIterator<Item = SecretRef>,
    ) -> Result<[u8; 16], EngineError> {
        let mut forbidden: BTreeSet<[u8; 16]> = refs
            .into_iter()
            .map(|reference| *reference.owner().as_bytes())
            .collect();
        forbidden.insert(*generation.as_bytes());
        mint_owner(self.entropy.as_ref(), &forbidden)
    }

    async fn reconcile_locked(&self) -> Result<WalletState, EngineError> {
        let mut state = self.load_state().await?;
        require_no_private_key_view(&self.scope,&state)?;
        // 与已验证 实现保持相同恢复优先级：先清理补偿队列，再完成活动 cleanup， / Maintain the same recovery priority as the verified implementation: clean up the compensation queue first, and then complete the activity cleanup,
        // 最后才把崩溃遗留 provisioning 转成 cleanup。这样一个暂时失败的活动计划 / Finally, the provisioning left over from the crash was converted into cleanup. Such a temporarily failed activity plan
        // 不会无限阻塞此前已经取得所有权的独立孤儿清理。 / It will not infinitely block the cleaning of independent orphans who have previously obtained ownership.
        for _ in 0..(MAX_CLEANUP_QUEUE + 3) {
            if let Some(next_cleanup) = state.cleanup_queue().first().cloned() {
                state = self.finish_queued_cleanup(next_cleanup).await?;
                continue;
            }
            if state.cleanup().is_some() {
                state = self.finish_active_cleanup(state).await?;
                continue;
            }
            if let Some(provisioning) = state.provisioning().cloned() {
                let cleanup = cleanup_from_provisioning(&provisioning)?;
                state = self
                    .commit_state(
                        &state,
                        provisioning.previous_profile().cloned(),
                        None,
                        Some(cleanup),
                        state.cleanup_queue().to_vec(),
                    )
                    .await?;
                continue;
            }
            return Ok(state);
        }
        Err(conflict("钱包待恢复计划数量超过合同上限"))
    }

    async fn rollback_provisioning(
        &self,
        expected: &WalletProvisioningPlan,
    ) -> Result<(), EngineError> {
        let cleanup = cleanup_from_provisioning(expected)?;
        for _ in 0..MAX_CAS_ATTEMPTS {
            let state = self.load_state().await?;
            if state.cleanup() == Some(&cleanup) {
                self.finish_active_cleanup(state).await?;
                return Ok(());
            }
            if state.cleanup_queue().contains(&cleanup) {
                self.finish_queued_cleanup(cleanup.clone()).await?;
                return Ok(());
            }
            if state.provisioning() == Some(expected) && state.cleanup().is_none() {
                let transitioned = self
                    .commit_state(
                        &state,
                        expected.previous_profile().cloned(),
                        None,
                        Some(cleanup.clone()),
                        state.cleanup_queue().to_vec(),
                    )
                    .await;
                match transitioned {
                    Ok(owned) => {
                        self.finish_active_cleanup(owned).await?;
                        return Ok(());
                    }
                    Err(error) if is_conflict(&error) => continue,
                    Err(error) => return Err(error),
                }
            }
            if self.cleanup_targets_absent(&cleanup).await? {
                return Ok(());
            }
            if state.cleanup_queue().len() >= MAX_CLEANUP_QUEUE {
                return Err(conflict("钱包 cleanup queue 已满"));
            }
            let mut queue = state.cleanup_queue().to_vec();
            queue.push(cleanup.clone());
            match self
                .commit_state(
                    &state,
                    state.profile().cloned(),
                    state.provisioning().cloned(),
                    state.cleanup().cloned(),
                    queue,
                )
                .await
            {
                Ok(_) => {
                    self.reconcile_locked().await?;
                    return Ok(());
                }
                Err(error) if is_conflict(&error) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(conflict("无法取得 provisioning cleanup 所有权"))
    }

    async fn finish_active_cleanup(&self, state: WalletState) -> Result<WalletState, EngineError> {
        let expected = state
            .cleanup()
            .cloned()
            .ok_or_else(|| conflict("没有活动 cleanup 计划"))?;
        for _ in 0..MAX_CAS_ATTEMPTS {
            let latest = self.load_state().await?;
            if latest.cleanup().is_none() {
                if latest.cleanup_queue().contains(&expected) {
                    return self.finish_queued_cleanup(expected).await;
                }
                if self.cleanup_targets_absent(&expected).await? {
                    return Ok(latest);
                }
                return Err(conflict("cleanup 所有权消失但物理目标仍存在"));
            }
            if latest.cleanup() != Some(&expected) {
                return Err(conflict("活动 cleanup 已被不同计划替换"));
            }
            self.cleanup_targets(&expected).await?;
            match self
                .commit_state(
                    &latest,
                    latest.profile().cloned(),
                    latest.provisioning().cloned(),
                    None,
                    latest.cleanup_queue().to_vec(),
                )
                .await
            {
                Ok(committed) => return Ok(committed),
                Err(error) if is_conflict(&error) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(conflict("cleanup 完成事实超过最大 CAS 重试次数"))
    }

    /// 完成队列中的 exact cleanup 而不夺走当前活动 cleanup 的所有权。 / Complete the exact cleanup in the queue without taking away the ownership of the current activity cleanup.
    ///
    /// 每次物理删除后只移除同一个计划；其它 profile/provisioning/cleanup 和队列顺序 / After each physical deletion, remove only that same plan; retain all other profile/provisioning/cleanup state and queue ordering
    /// 原样保留。写后冲突时重新回读并幂等重放，绝不靠“最后一次看到的 revision”猜成功。 / unchanged. On a post-write conflict, reread and replay idempotently; never infer success from the last observed revision.
    async fn finish_queued_cleanup(
        &self,
        expected: WalletCleanupPlan,
    ) -> Result<WalletState, EngineError> {
        for _ in 0..MAX_CAS_ATTEMPTS {
            let latest = self.load_state().await?;
            let Some(position) = latest
                .cleanup_queue()
                .iter()
                .position(|plan| plan == &expected)
            else {
                if self.cleanup_targets_absent(&expected).await? {
                    return Ok(latest);
                }
                return Err(conflict("队列 cleanup 所有权消失但物理目标仍存在"));
            };
            self.cleanup_targets(&expected).await?;
            let mut queue = latest.cleanup_queue().to_vec();
            queue.remove(position);
            match self
                .commit_state(
                    &latest,
                    latest.profile().cloned(),
                    latest.provisioning().cloned(),
                    latest.cleanup().cloned(),
                    queue,
                )
                .await
            {
                Ok(committed) => return Ok(committed),
                Err(error) if is_conflict(&error) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(conflict("队列 cleanup 完成事实超过最大 CAS 重试次数"))
    }

    async fn cleanup_targets(&self, cleanup: &WalletCleanupPlan) -> Result<(), EngineError> {
        let mut first_failure = None;
        for secret_ref in cleanup.secret_refs() {
            if let Err(error) = self
                .delete_encrypted_secret(*secret_ref, *cleanup.operation_id())
                .await
            {
                if first_failure.is_none() {
                    first_failure = Some(error);
                }
            }
        }
        if cleanup.delete_wallet_key() {
            let deletion = self
                .vault
                .delete_wallet_key(
                    *cleanup.operation_id(),
                    cleanup.wallet_index(),
                    cleanup.generation(),
                )
                .await;
            if let Err(error) = deletion {
                if first_failure.is_none() {
                    first_failure = Some(EngineError::from(error));
                }
            } else {
                match self
                    .vault
                    .has_wallet_key(cleanup.wallet_index(), cleanup.generation())
                    .await
                {
                    Ok(false) => {}
                    Ok(true) => {
                        if first_failure.is_none() {
                            first_failure = Some(error(
                                ContractErrorCode::Storage,
                                "钱包硬件密钥删除后仍存在",
                            ));
                        }
                    }
                    Err(error) => {
                        if first_failure.is_none() {
                            first_failure = Some(EngineError::from(error));
                        }
                    }
                }
            }
        }
        match first_failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    async fn delete_encrypted_secret(
        &self,
        secret_ref: SecretRef,
        cleanup_operation_id: [u8; 16],
    ) -> Result<(), EngineError> {
        for _ in 0..MAX_CAS_ATTEMPTS {
            let snapshot = self.encrypted_secrets.load(secret_ref).await?;
            if snapshot.is_tombstone() {
                return Ok(());
            }
            let candidate = EncryptedSecretBlobState::Tombstone {
                cleanup_operation_id,
            };
            match self
                .encrypted_secrets
                .compare_and_swap(secret_ref, snapshot.revision(), candidate.clone())
                .await
            {
                Ok(observed) if observed.state() == &candidate || observed.is_tombstone() => {
                    return Ok(());
                }
                Ok(_) => {
                    return Err(error(
                        ContractErrorCode::Integrity,
                        "账户密文删除后返回了不同事实",
                    ));
                }
                Err(write_error) => {
                    let observed = self.encrypted_secrets.load(secret_ref).await;
                    if observed
                        .as_ref()
                        .is_ok_and(|snapshot| snapshot.is_tombstone())
                    {
                        return Ok(());
                    }
                    if write_error.code() != ContractErrorCode::Conflict {
                        return Err(EngineError::from(write_error));
                    }
                }
            }
        }
        Err(conflict("账户密文删除超过最大 CAS 重试次数"))
    }

    async fn cleanup_targets_absent(
        &self,
        cleanup: &WalletCleanupPlan,
    ) -> Result<bool, EngineError> {
        for secret_ref in cleanup.secret_refs() {
            if !self
                .encrypted_secrets
                .load(*secret_ref)
                .await?
                .is_tombstone()
            {
                return Ok(false);
            }
        }
        if cleanup.delete_wallet_key()
            && self
                .vault
                .has_wallet_key(cleanup.wallet_index(), cleanup.generation())
                .await?
        {
            return Ok(false);
        }
        Ok(true)
    }

    async fn commit_state(
        &self,
        current: &WalletState,
        profile: Option<WalletProfile>,
        provisioning: Option<WalletProvisioningPlan>,
        cleanup: Option<WalletCleanupPlan>,
        cleanup_queue: Vec<WalletCleanupPlan>,
    ) -> Result<WalletState, EngineError> {
        require_no_private_key_view(&self.scope,current)?;
        let next_revision = current
            .revision()
            .checked_add(1)
            .ok_or_else(|| error(ContractErrorCode::InvalidState, "钱包 revision 已耗尽"))?;
        let ordered_account_ids =
            order_after_catalog_change(current, profile.as_ref(), current.cold_accounts());
        // 新热钱包只在provisioning真实提交后成为付款选择；准备/回滚不覆盖原选择。 / A new hot wallet becomes the payment selection only after provisioning actually commits; preparation/rollback never overwrites the previous selection.
        let created = current
            .provisioning()
            .is_some_and(|plan| plan.previous_profile().is_none())
            && provisioning.is_none()
            && profile.as_ref().is_some_and(|profile| {
                current
                    .profile()
                    .is_some_and(|target| target.generation() == profile.generation())
            });
        let candidate = WalletState::try_from_catalog_parts(
            next_revision,
            profile,
            current.cold_accounts().to_vec(),
            ordered_account_ids,
            current.next_cold_wallet_index(),
            provisioning,
            cleanup,
            cleanup_queue,
        )?;
        let candidate = candidate.try_with_diagnostics(current.diagnostics().to_vec())?;
        let selection = if created {
            Some(CITIZEN_WALLET_INDEX)
        } else {
            retained_wallet_selection(current.active_wallet_index(), &candidate)
        };
        let candidate = candidate.try_with_active_wallet(selection)?;
        self.commit_candidate(current, candidate).await
    }

    async fn import_cold_account_locked(
        &self,
        account_id: AccountId32,
        name: &str,
    ) -> Result<ColdWalletAccount, EngineError> {
        let state = self.catalog_mutation_state().await?;
        if let Some(record) = state.diagnostic_for_account(account_id) {
            return self.repair_cold_record(&state, record, account_id).await;
        }
        if state.account_sign_mode(account_id).is_some() {
            return Err(conflict("该 AccountId 已存在于热钱包或冷账户"));
        }
        if state.cold_accounts().len()
            + state
                .diagnostics()
                .iter()
                .filter(|record| matches!(record, WalletRecord::Account { .. }))
                .count()
            >= MAX_COLD_WALLET_ACCOUNTS
        {
            return Err(error(
                ContractErrorCode::InvalidState,
                "冷账户数量已达到持久化合同上限",
            ));
        }
        let wallet_index = state.next_cold_wallet_index();
        let next_cold_wallet_index = wallet_index.checked_add(1).ok_or_else(|| {
            error(
                ContractErrorCode::InvalidState,
                "冷账户 wallet index 已耗尽",
            )
        })?;
        // 原冷导入页没有名称输入；默认标签由真实分配编号生成，不让App预读推算。 / There is no name input on the original cold import page; the default label is generated by the real allocation number, which does not allow the App to pre-read the calculation.
        let default_name = format!("钱包{wallet_index}");
        let default_name = if default_name.chars().count() <= MAX_WALLET_ACCOUNT_NAME_SCALARS {
            default_name
        } else {
            wallet_index.to_string()
        };
        let name = if name.is_empty() {
            default_name.as_str()
        } else {
            name
        };
        let account = ColdWalletAccount::try_new(
            wallet_index,
            account_id,
            citizen_cc58_address(account_id,self.network.cc58_prefix),
            name,
            self.clock.now_millis()?,
        )?;
        let mut cold_accounts = state.cold_accounts().to_vec();
        cold_accounts.push(account.clone());
        let mut ordered = state.ordered_account_ids().to_vec();
        ordered.push(account_id);
        self.commit_catalog_state(
            &state,
            cold_accounts,
            ordered,
            next_cold_wallet_index,
            Some(wallet_index),
        )
        .await?;
        Ok(account)
    }

    /// 冷账户/顺序写入不得为方便而重放热钱包 cleanup，因为那会触发金库调用。 / Cold account/sequential writing should not replay the hot wallet cleanup for convenience, because it will trigger the vault call.
    async fn catalog_mutation_state(&self) -> Result<WalletState, EngineError> {
        let state = self.load_state().await?;
        require_stable_catalog(&self.scope,&state)?;
        Ok(state)
    }

    async fn commit_catalog_state(
        &self,
        current: &WalletState,
        cold_accounts: Vec<ColdWalletAccount>,
        ordered_account_ids: Vec<AccountId32>,
        next_cold_wallet_index: u32,
        active_wallet_index: Option<u32>,
    ) -> Result<WalletState, EngineError> {
        require_no_private_key_view(&self.scope,current)?;
        let next_revision = current
            .revision()
            .checked_add(1)
            .ok_or_else(|| error(ContractErrorCode::InvalidState, "钱包 revision 已耗尽"))?;
        let candidate = WalletState::try_from_catalog_parts(
            next_revision,
            current.profile().cloned(),
            cold_accounts,
            ordered_account_ids,
            next_cold_wallet_index,
            None,
            None,
            Vec::new(),
        )?;
        let candidate = candidate.try_with_diagnostics(current.diagnostics().to_vec())?;
        let selection = retained_wallet_selection(active_wallet_index, &candidate);
        let candidate = candidate.try_with_active_wallet(selection)?;
        self.commit_candidate(current, candidate).await
    }

    async fn commit_candidate(
        &self,
        current: &WalletState,
        candidate: WalletState,
    ) -> Result<WalletState, EngineError> {
        match self
            .profiles
            .compare_and_swap(current.revision(), candidate.clone())
            .await
        {
            Ok(observed) if observed == candidate => Ok(observed),
            Ok(_) => Err(error(
                ContractErrorCode::Integrity,
                "钱包 CAS 返回的公开事实与候选不一致",
            )),
            Err(write_error) => {
                let observed = self.profiles.load().await;
                if observed.as_ref().is_ok_and(|state| state == &candidate) {
                    Ok(candidate)
                } else {
                    Err(EngineError::from(write_error))
                }
            }
        }
    }
}

/// 已选钱包仍在则保留；删除已选钱包时沿原交互取剩余最后一个，未选择不擅自选择。 / If the selected wallet is still there, it will be kept; when deleting the selected wallet, take the remaining last one along the original interaction, and do not select it without authorization.
fn retained_wallet_selection(selection: Option<u32>, state: &WalletState) -> Option<u32> {
    selection.and_then(|index| {
        if state.contains_wallet(index) {
            Some(index)
        } else {
            state.last_wallet_index()
        }
    })
}

fn require_wallet_revision(state: &WalletState, expected: u64) -> Result<(), EngineError> {
    if state.revision() != expected {
        return Err(conflict("钱包目录修订已变化"));
    }
    Ok(())
}

fn next_wallet_revision(state: &WalletState) -> Result<u64, EngineError> {
    state
        .revision()
        .checked_add(1)
        .ok_or_else(|| error(ContractErrorCode::InvalidState, "钱包 revision 已耗尽"))
}

/// 单一有效目录顺序投影：保留仍有效账户的顺序，新建或验证恢复的账户稳定追加到末尾。 / Single valid directory sequence projection: keep the order of still valid accounts, and the newly created or verified restored accounts are stably added to the end.
fn order_after_catalog_change(
    current: &WalletState,
    profile: Option<&WalletProfile>,
    cold_accounts: &[ColdWalletAccount],
) -> Vec<AccountId32> {
    let valid_ids: BTreeSet<_> = profile
        .into_iter()
        .flat_map(WalletProfile::accounts)
        .map(WalletAccount::account_id)
        .chain(cold_accounts.iter().map(ColdWalletAccount::account_id))
        .collect();
    let mut ordered: Vec<_> = current
        .ordered_account_ids()
        .iter()
        .copied()
        .filter(|account_id| valid_ids.contains(account_id))
        .collect();
    if let Some(profile) = profile {
        for account in profile.accounts() {
            if !ordered.contains(&account.account_id()) {
                ordered.push(account.account_id());
            }
        }
    }
    for account in cold_accounts {
        if !ordered.contains(&account.account_id()) {
            ordered.push(account.account_id());
        }
    }
    ordered
}

fn cleanup_from_provisioning(
    provisioning: &WalletProvisioningPlan,
) -> Result<WalletCleanupPlan, EngineError> {
    WalletCleanupPlan::try_new(
        *provisioning.operation_id(),
        provisioning.wallet_index(),
        provisioning.generation(),
        provisioning.secret_refs().to_vec(),
        provisioning.delete_wallet_key_on_rollback(),
    )
    .map_err(EngineError::from)
}

fn error(code: ContractErrorCode, message: impl Into<String>) -> EngineError {
    EngineError::contract(code, message)
}

fn conflict(message: impl Into<String>) -> EngineError {
    error(ContractErrorCode::Conflict, message)
}

fn is_conflict(error: &EngineError) -> bool {
    matches!(
        error,
        EngineError::Contract(contract) if contract.code() == ContractErrorCode::Conflict
    )
}

/// 钱包模式证明的唯一载荷编码；固定创世、账户、SCALE hot及本次挑战。 / The unique payload code proved by the wallet mode; fixed creation, account, SCALE hot and this challenge.
fn hot_mode_payload(genesis:crate::chain::Hash32,account: AccountId32, challenge: &[u8; 32]) -> ContractResult<Vec<u8>> {
    let mut payload = Zeroizing::new(Vec::with_capacity(100));
    payload.extend_from_slice(genesis.as_bytes());
    payload.extend_from_slice(account.as_bytes());
    payload.extend_from_slice(b"\x0chot");
    payload.extend_from_slice(challenge);
    encode_signing_payload(SigningPayload::Message {
        op_tag: 0x23,
        scale_payload: payload.as_slice(),
    })
}

#[cfg(test)]
mod tests {
    //! 验证钱包生命周期、跨实例CAS、机密清理所有权及异常补偿。 / Verify wallet lifecycle, cross-instance CAS, confidential cleaning ownership and abnormal compensation.

    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use std::collections::HashMap;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::sync::Mutex;

    use crate::error::EngineError;
    use crate::chain::AccountId32;
    use crate::store::contract::EncryptedSecretBlobStore;
    use crate::store::contract::WalletProfileStore;
    use crate::wallet::input::WalletEntropySource;
    use crate::wallet::input::WalletWordCount;
    use crate::sign::SigningService;
    use crate::wallet::WalletClock;
    use crate::wallet::WalletService;

    use crate::error::ContractError;
    use crate::error::ContractErrorCode;
    use crate::ContractFuture;
    use crate::error::ContractResult;
    use crate::store::contract::EncryptedSecretBlobSnapshot;
    use crate::store::contract::EncryptedSecretBlobState;
    use crate::wallet::vault::EncryptedSecretEnvelope;
    use crate::wallet::vault::Hash32Bytes;
    use crate::wallet::vault::SecretBuffer;
    use crate::wallet::vault::SecretOwner;
    use crate::wallet::vault::SecretRef;
    use crate::wallet::vault::SecretVault;
    use crate::sign::SigningIntent;
    use crate::sign::SigningTransform;
    use crate::sign::Sr25519PublicKey;
    use crate::sign::Sr25519Signature;
    use crate::wallet::vault::VaultAvailability;
    use crate::wallet::vault::VaultGeneration;
    use crate::wallet::model::WalletCleanupPlan;
    use crate::wallet::model::WalletDiagnosticReason;
    use crate::wallet::model::WalletOrigin;
    use crate::wallet::model::WalletProvisioningPlan;
    use crate::wallet::model::WalletRecord;
    use crate::wallet::model::WalletSignMode;
    use crate::wallet::model::WalletState;
    use crate::wallet::model::MAX_WALLET_ACCOUNT_INDEX;

    use futures::executor::block_on;
    use futures::join;
    use zeroize::Zeroizing;

    const KNOWN_MNEMONIC: &str =
        "bottom drive obey lake curtain smoke basket hold race lonely fit walk";

    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    enum WriteFault {
        #[default]
        None,
        BeforeWrite,
        AfterWrite,
    }

    #[derive(Debug)]
    struct MemoryWalletProfileStore {
        state: Mutex<WalletState>,
        next_fault: Mutex<WriteFault>,
        fail_before_call: Mutex<Option<usize>>,
        cas_calls: AtomicUsize,
    }

    impl Default for MemoryWalletProfileStore {
        fn default() -> Self {
            Self {
                state: Mutex::new(WalletState::empty()),
                next_fault: Mutex::new(WriteFault::None),
                fail_before_call: Mutex::new(None),
                cas_calls: AtomicUsize::new(0),
            }
        }
    }

    impl MemoryWalletProfileStore {
        fn fail_next_after_write(&self) {
            *self.next_fault.lock().unwrap() = WriteFault::AfterWrite;
        }

        fn fail_before_exact_call(&self, call: usize) {
            *self.fail_before_call.lock().unwrap() = Some(call);
        }

        fn snapshot(&self) -> WalletState {
            self.state.lock().unwrap().clone()
        }
    }

    impl WalletProfileStore for MemoryWalletProfileStore {
        fn load(&self) -> ContractFuture<'_, WalletState> {
            Box::pin(async move { Ok(self.state.lock().unwrap().clone()) })
        }

        fn compare_and_swap(
            &self,
            expected_revision: u64,
            next: WalletState,
        ) -> ContractFuture<'_, WalletState> {
            Box::pin(async move {
                let call = self.cas_calls.fetch_add(1, Ordering::SeqCst) + 1;
                let fail_before = {
                    let mut planned_call = self.fail_before_call.lock().unwrap();
                    if *planned_call == Some(call) {
                        *planned_call = None;
                        true
                    } else {
                        false
                    }
                };
                if fail_before {
                    return Err(storage_error("profile CAS 在写入前失败"));
                }
                let fault = std::mem::replace(&mut *self.next_fault.lock().unwrap(), WriteFault::None);
                if fault == WriteFault::BeforeWrite {
                    return Err(storage_error("profile CAS 在写入前失败"));
                }
                let mut state = self.state.lock().unwrap();
                if state.revision() != expected_revision {
                    return Err(conflict_error("profile revision 冲突"));
                }
                if next.revision() != expected_revision.saturating_add(1) {
                    return Err(storage_error("profile candidate revision 不连续"));
                }
                *state = next.clone();
                if fault == WriteFault::AfterWrite {
                    return Err(storage_error("profile CAS 已写入但平台抛错"));
                }
                Ok(next)
            })
        }
    }

    #[derive(Debug, Default)]
    struct MemoryEncryptedSecretStore {
        presence_error: Mutex<Option<ContractErrorCode>>,
        entries: Mutex<HashMap<SecretRef, EncryptedSecretBlobSnapshot>>,
        next_fault: Mutex<WriteFault>,
        deletion_order: Mutex<Vec<SecretRef>>,
        corrupt_next_write: AtomicBool,
    }

    impl MemoryEncryptedSecretStore {
        fn fail_next_after_write(&self) {
            *self.next_fault.lock().unwrap() = WriteFault::AfterWrite;
        }

        fn envelope_count(&self) -> usize {
            self.entries
                .lock()
                .unwrap()
                .values()
                .filter(|snapshot| snapshot.envelope().is_some())
                .count()
        }

        fn has_envelope(&self, secret_ref: SecretRef) -> bool {
            self.entries
                .lock()
                .unwrap()
                .get(&secret_ref)
                .is_some_and(|snapshot| snapshot.envelope().is_some())
        }

        fn remove_without_contract(&self, secret_ref: SecretRef) {
            self.entries
                .lock()
                .unwrap()
                .insert(secret_ref, EncryptedSecretBlobSnapshot::empty());
        }

        fn insert_envelope(&self, secret_ref: SecretRef) {
            let snapshot = EncryptedSecretBlobSnapshot::empty()
                .try_advance(EncryptedSecretBlobState::Sealed {
                    provisioning_operation_id: [0x61; 16],
                    envelope: test_envelope(secret_ref),
                })
                .unwrap();
            self.entries.lock().unwrap().insert(secret_ref, snapshot);
        }
    }

    impl EncryptedSecretBlobStore for MemoryEncryptedSecretStore {
        fn has_account_secret(&self, account_id: AccountId32) -> ContractFuture<'_, bool> {
            Box::pin(async move {
                if let Some(code) = *self.presence_error.lock().unwrap() {
                    return Err(ContractError::new(code, "合成密文查询失败"));
                }
                Ok(self
                    .entries
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(reference, value)| {
                        reference.account_id() == account_id && value.envelope().is_some()
                    }))
            })
        }

        fn load(&self, secret_ref: SecretRef) -> ContractFuture<'_, EncryptedSecretBlobSnapshot> {
            Box::pin(async move {
                Ok(self
                    .entries
                    .lock()
                    .unwrap()
                    .get(&secret_ref)
                    .cloned()
                    .unwrap_or_else(EncryptedSecretBlobSnapshot::empty))
            })
        }

        fn compare_and_swap(
            &self,
            secret_ref: SecretRef,
            expected_revision: u64,
            next_state: EncryptedSecretBlobState,
        ) -> ContractFuture<'_, EncryptedSecretBlobSnapshot> {
            Box::pin(async move {
                let fault = std::mem::replace(&mut *self.next_fault.lock().unwrap(), WriteFault::None);
                if fault == WriteFault::BeforeWrite {
                    return Err(storage_error("密文 CAS 在写入前失败"));
                }
                let mut entries = self.entries.lock().unwrap();
                let current = entries
                    .get(&secret_ref)
                    .cloned()
                    .unwrap_or_else(EncryptedSecretBlobSnapshot::empty);
                if current.revision() != expected_revision {
                    return Err(conflict_error("密文 revision 冲突"));
                }
                let deleted_existing = current.envelope().is_some() && next_state.is_tombstone();
                let next = current.try_advance(next_state)?;
                entries.insert(secret_ref, next.clone());
                if self.corrupt_next_write.swap(false, Ordering::SeqCst) && next.envelope().is_some() {
                    let EncryptedSecretBlobState::Sealed {
                        provisioning_operation_id,
                        ..
                    } = next.state()
                    else {
                        unreachable!()
                    };
                    let corrupted = EncryptedSecretBlobSnapshot::empty()
                        .try_advance(EncryptedSecretBlobState::Sealed {
                            provisioning_operation_id: *provisioning_operation_id,
                            envelope: test_envelope(secret_ref),
                        })
                        .unwrap();
                    entries.insert(secret_ref, corrupted);
                }
                if deleted_existing {
                    self.deletion_order.lock().unwrap().push(secret_ref);
                }
                if fault == WriteFault::AfterWrite {
                    return Err(storage_error("密文 CAS 已写入但平台抛错"));
                }
                Ok(next)
            })
        }
    }

    #[derive(Debug)]
    struct MemorySecretVault {
        presence_error: Mutex<Option<ContractErrorCode>>,
        availability: Mutex<VaultAvailability>,
        availability_gate: Mutex<Option<futures::channel::oneshot::Receiver<()>>>,
        availability_entered: Mutex<Option<futures::channel::oneshot::Sender<()>>>,
        wallet_keys: Mutex<HashSet<(u32, VaultGeneration)>>,
        key_owners: Mutex<std::collections::HashMap<(u32, VaultGeneration), [u8; 16]>>,
        ensure_calls: AtomicUsize,
        authorize_calls: AtomicUsize,
        authorize_error: Mutex<Option<ContractErrorCode>>,
        authorize_gate: Mutex<Option<futures::channel::oneshot::Receiver<()>>>,
        authorize_entered: Mutex<Option<futures::channel::oneshot::Sender<()>>>,
        retired_wallets: Mutex<HashSet<(u32, VaultGeneration)>>,
        delete_wallet_calls: AtomicUsize,
        open_calls: AtomicUsize,
        open_completed: AtomicUsize,
        open_gate: Mutex<Option<futures::channel::oneshot::Receiver<()>>>,
        open_entered: Mutex<Option<futures::channel::oneshot::Sender<()>>>,
    }

    impl Default for MemorySecretVault {
        fn default() -> Self {
            Self {
                presence_error: Mutex::new(None),
                availability: Mutex::new(VaultAvailability::Available),
                availability_gate: Mutex::new(None),
                availability_entered: Mutex::new(None),
                wallet_keys: Mutex::new(HashSet::new()),
                key_owners: Mutex::new(std::collections::HashMap::new()),
                ensure_calls: AtomicUsize::new(0),
                authorize_calls: AtomicUsize::new(0),
                authorize_error: Mutex::new(None),
                authorize_gate: Mutex::new(None),
                authorize_entered: Mutex::new(None),
                retired_wallets: Mutex::new(HashSet::new()),
                delete_wallet_calls: AtomicUsize::new(0),
                open_calls: AtomicUsize::new(0),
                open_completed: AtomicUsize::new(0),
                open_gate: Mutex::new(None),
                open_entered: Mutex::new(None),
            }
        }
    }

    impl MemorySecretVault {
        fn has_key(&self, wallet_index: u32, generation: VaultGeneration) -> bool {
            self.wallet_keys
                .lock()
                .unwrap()
                .contains(&(wallet_index, generation))
        }
    }

    impl SecretVault for MemorySecretVault {
        fn authorize_add_accounts(
            &self,
            operation: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            Box::pin(async move {
                assert_ne!(operation, [0; 16]);
                self.authorize_calls.fetch_add(1, Ordering::SeqCst);
                if let Some(entered) = self.authorize_entered.lock().unwrap().take() {
                    let _ = entered.send(());
                }
                let gate = self.authorize_gate.lock().unwrap().take();
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
                if let Some(code) = *self.authorize_error.lock().unwrap() {
                    return Err(ContractError::new(code, "合成追加认证失败"));
                }
                if !self.has_key(wallet_index, generation) {
                    return Err(ContractError::new(
                        ContractErrorCode::KeyInvalidated,
                        "合成钱包钥失效",
                    ));
                }
                Ok(())
            })
        }

        // 模拟真实平台：创建代际绑定唯一操作；seal只复用，不再隐式造钥。 / Simulate the real platform: create a unique operation for intergenerational binding; seal is only reused, no longer implicitly creating keys.
        fn ensure_wallet_key(
            &self,
            operation: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            Box::pin(async move {
                self.ensure_calls.fetch_add(1, Ordering::SeqCst);
                let key = (wallet_index, generation);
                let mut owners = self.key_owners.lock().unwrap();
                if self.retired_wallets.lock().unwrap().contains(&key)
                    || owners.get(&key).is_some_and(|owner| owner != &operation)
                {
                    return Err(ContractError::new(
                        ContractErrorCode::KeyInvalidated,
                        "代际退休或创建操作不匹配",
                    ));
                }
                owners.insert(key, operation);
                self.wallet_keys.lock().unwrap().insert(key);
                Ok(())
            })
        }
        fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool> {
            Box::pin(async move {
                if let Some(code) = *self.presence_error.lock().unwrap() {
                    return Err(ContractError::new(code, "合成物理钥查询失败"));
                }
                Ok(self
                    .wallet_keys
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(index, _)| *index == wallet_index))
            })
        }

        fn availability(&self) -> ContractFuture<'_, VaultAvailability> {
            Box::pin(async move {
                if let Some(entered) = self.availability_entered.lock().unwrap().take() {
                    let _ = entered.send(());
                }
                let gate = self.availability_gate.lock().unwrap().take();
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
                Ok(*self.availability.lock().unwrap())
            })
        }

        fn seal(
            &self,
            _provisioning_operation_id: [u8; 16],
            secret_ref: SecretRef,
            secret: SecretBuffer,
        ) -> ContractFuture<'_, EncryptedSecretEnvelope> {
            Box::pin(async move {
                if self
                    .retired_wallets
                    .lock()
                    .unwrap()
                    .contains(&(secret_ref.wallet_index(), secret_ref.generation()))
                {
                    return Err(ContractError::new(
                        ContractErrorCode::KeyInvalidated,
                        "测试 generation 已退休",
                    ));
                }
                if !self.has_key(secret_ref.wallet_index(), secret_ref.generation()) {
                    return Err(ContractError::new(
                        ContractErrorCode::KeyInvalidated,
                        "已有钱包密钥缺失",
                    ));
                }
                let ciphertext = secret.with_secret(ToOwned::to_owned);
                EncryptedSecretEnvelope::try_new(
                    1,
                    Hash32Bytes::from_bytes(secret_ref_digest(secret_ref)),
                    ciphertext,
                )
            })
        }

        fn open(
            &self,
            secret_ref: SecretRef,
            envelope: EncryptedSecretEnvelope,
        ) -> ContractFuture<'_, SecretBuffer> {
            Box::pin(async move {
                self.open_calls.fetch_add(1, Ordering::SeqCst);
                if let Some(entered) = self.open_entered.lock().unwrap().take() {
                    let _ = entered.send(());
                }
                let gate = self.open_gate.lock().unwrap().take();
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
                self.open_completed.fetch_add(1, Ordering::SeqCst);
                if !self.has_key(secret_ref.wallet_index(), secret_ref.generation()) {
                    return Err(ContractError::new(
                        ContractErrorCode::KeyInvalidated,
                        "测试钱包密钥不存在",
                    ));
                }
                if envelope.associated_data_digest().as_bytes() != &secret_ref_digest(secret_ref) {
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "测试密文 AAD 与 SecretRef 不一致",
                    ));
                }
                SecretBuffer::try_new(envelope.ciphertext().to_vec())
            })
        }

        fn has_wallet_key(
            &self,
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, bool> {
            Box::pin(async move { Ok(self.has_key(wallet_index, generation)) })
        }

        fn delete_wallet_key(
            &self,
            _cleanup_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            Box::pin(async move {
                self.delete_wallet_calls.fetch_add(1, Ordering::SeqCst);
                self.retired_wallets
                    .lock()
                    .unwrap()
                    .insert((wallet_index, generation));
                self.wallet_keys
                    .lock()
                    .unwrap()
                    .remove(&(wallet_index, generation));
                Ok(())
            })
        }
    }

    #[derive(Debug, Default)]
    struct CountingEntropy(AtomicU64);

    impl WalletEntropySource for CountingEntropy {
        fn fill(&self, output: &mut [u8]) -> ContractResult<()> {
            let sequence = self.0.fetch_add(1, Ordering::SeqCst);
            for (offset, byte) in output.iter_mut().enumerate() {
                *byte = sequence.wrapping_add(offset as u64) as u8;
            }
            Ok(())
        }
    }

    #[derive(Debug)]
    struct IncrementingClock(AtomicU64);

    impl Default for IncrementingClock {
        fn default() -> Self {
            Self(AtomicU64::new(1_700_000_000_000))
        }
    }

    impl WalletClock for IncrementingClock {
        fn now_millis(&self) -> ContractResult<u64> {
            Ok(self.0.fetch_add(1, Ordering::SeqCst))
        }
    }

    struct Harness {
        service: WalletService,

        vault: Arc<MemorySecretVault>,
        profiles: Arc<MemoryWalletProfileStore>,
        secrets: Arc<MemoryEncryptedSecretStore>,
        entropy: Arc<CountingEntropy>,
        clock: Arc<IncrementingClock>,
    }

    impl Harness {
        fn new() -> Self {
            let vault = Arc::new(MemorySecretVault::default());
            let profiles = Arc::new(MemoryWalletProfileStore::default());
            let secrets = Arc::new(MemoryEncryptedSecretStore::default());
            let entropy = Arc::new(CountingEntropy::default());
            let clock = Arc::new(IncrementingClock::default());
            let service = WalletService::new(crate::chain::assets::network("CN").unwrap().config,
                vault.clone(),
                profiles.clone(),
                secrets.clone(),
                entropy.clone(),
                clock.clone(),
            );
            Self {
                service,

                vault,
                profiles,
                secrets,
                entropy,
                clock,
            }
        }

        fn signing_service(&self) -> SigningService {
            SigningService::new(crate::chain::assets::network("CN").unwrap().config, &crate::chain::assets::network("CN").unwrap().config.scope(),
                self.vault.clone(),
                self.profiles.clone(),
                self.secrets.clone(),
            )
        }

        fn engine(&self, modules: crate::capability::Modules) -> crate::engine::CitizenEngine {
            let engine = crate::engine::CitizenEngine::new(Some(crate::chain::assets::network("CN").unwrap().config),
                None,
                Some(self.vault.clone()),
                None,
                None,
                Some(self.profiles.clone()),
                None,
                Some(self.secrets.clone()),
            )
            .with_modules(modules);
            engine
                .update_capabilities(
                    crate::capability::CapabilityName::ALL
                        .into_iter()
                        .map(crate::capability::CapabilityProbe::ready)
                        .collect(),
                )
                .expect("模块能力快照");
            engine
        }

        fn second_service(&self) -> WalletService {
            WalletService::new(crate::chain::assets::network("CN").unwrap().config,
                self.vault.clone(),
                self.profiles.clone(),
                self.secrets.clone(),
                self.entropy.clone(),
                self.clock.clone(),
            )
        }
    }

    #[cfg(feature = "chain")]
    #[test]
    fn hot_and_cold_execution_receive_background_proof_without_resubmission() {
        use crate::capability::{CapabilityName, CapabilityProbe};
        use crate::chain::{
            AccountNonce, AccountNonceSource, ChainIdentity, ExportedChainState, FinalizedBlockRef,
            Hash32, RuntimeContext, RuntimeVersion, StateImportReceipt, VerifiedBlockRef,
            VerifiedChainClient,
        };
        use crate::engine::{CitizenEngine, TransactionExecutionStart};
        use crate::transaction::execution::TransactionExecutionCancellation;
        use crate::transaction::{
            ExecutionConclusion, ExtrinsicWatchEvent, HistoryTransactionStatus, SignedExtrinsic,
            SubmittedExtrinsic, TransactionExecutionResolution,
        };
        use crate::ContractStream;
        use std::sync::atomic::AtomicBool;
        use tokio::sync::Notify;

        #[derive(Default)]
        struct Chain {
            published_finalized_head: AtomicBool,
            metadata_reads: AtomicUsize,
            watch_calls: AtomicUsize,
            signed: Mutex<Option<SignedExtrinsic>>,
            submitted: Notify,
            emit_finalized: Notify,
            metadata_failed: Notify,
        }

        impl Chain {
            fn finalized() -> FinalizedBlockRef {
                FinalizedBlockRef::from_parts(Hash32::from_bytes([78; 32]), 78)
            }

            fn best() -> VerifiedBlockRef {
                VerifiedBlockRef::best(Self::finalized().hash(), Self::finalized().number())
            }

            fn identity() -> ChainIdentity {
                crate::chain::assets::network("CN")
                    .unwrap()
                    .config
                    .identity()
                    .clone()
            }
        }

        impl VerifiedChainClient for Chain {
            fn identity(&self) -> ContractFuture<'_, ChainIdentity> {
                Box::pin(async { Ok(Self::identity()) })
            }

            fn get_best_head(&self) -> ContractFuture<'_, VerifiedBlockRef> {
                Box::pin(async { Ok(Self::best()) })
            }

            fn get_finalized_head(&self) -> ContractFuture<'_, FinalizedBlockRef> {
                Box::pin(async {
                    Ok(if self.published_finalized_head.load(Ordering::SeqCst) {
                        Self::finalized()
                    } else {
                        FinalizedBlockRef::from_parts(Hash32::from_bytes([77; 32]), 77)
                    })
                })
            }

            fn resolve_finalized_block(
                &self,
                hash: Hash32,
                number: u64,
            ) -> ContractFuture<'_, FinalizedBlockRef> {
                Box::pin(async move {
                    assert_eq!(
                        (hash, number),
                        (Self::finalized().hash(), Self::finalized().number())
                    );
                    Ok(Self::finalized())
                })
            }

            fn get_storage_at(
                &self,
                block: VerifiedBlockRef,
                key: Vec<u8>,
            ) -> ContractFuture<'_, Option<Vec<u8>>> {
                Box::pin(async move {
                    Ok(
                        (block.is_finalized() && key == crate::chain::codec::SYSTEM_EVENTS_STORAGE_KEY)
                            .then(|| {
                                hex::decode(
                                    crate::fixtures::FIXTURE_EVENTS_HEX
                                        .trim()
                                        .trim_start_matches("0x"),
                                )
                                .unwrap()
                            }),
                    )
                })
            }

            fn get_storage_batch_at(
                &self,
                _: VerifiedBlockRef,
                keys: Vec<Vec<u8>>,
            ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>> {
                Box::pin(async move { Ok(vec![None; keys.len()]) })
            }

            fn get_runtime_context_at(
                &self,
                block: VerifiedBlockRef,
            ) -> ContractFuture<'_, RuntimeContext> {
                Box::pin(async move {
                    let metadata = if block.is_finalized() {
                        assert_eq!(block, Self::finalized().verified());
                        if self.metadata_reads.fetch_add(1, Ordering::SeqCst) == 0 {
                            self.metadata_failed.notify_one();
                            return Err(ContractError::new(
                                ContractErrorCode::Network,
                                "Metadata proof execution failed",
                            ));
                        }
                        hex::decode(
                            crate::fixtures::FIXTURE_RUNTIME_HEX
                                .trim()
                                .trim_start_matches("0x"),
                        )
                        .unwrap()
                    } else {
                        let fixture: serde_json::Value =
                            serde_json::from_str(crate::fixtures::FIXTURE_MLDSA_JSON).unwrap();
                        hex::decode(fixture["metadata"].as_str().unwrap()).unwrap()
                    };
                    RuntimeContext::try_new(block, RuntimeVersion::new(100, 12), metadata)
                })
            }

            fn get_block_extrinsics_at(
                &self,
                block: VerifiedBlockRef,
            ) -> ContractFuture<'_, Vec<Vec<u8>>> {
                Box::pin(async move {
                    assert_eq!(block, Self::finalized().verified());
                    let signed = self.signed.lock().unwrap();
                    Ok(vec![
                        signed.as_ref().unwrap().as_bytes().to_vec(),
                        vec![0x08, 0x84, 0x03],
                    ])
                })
            }

            fn submit_extrinsic(&self, _: SignedExtrinsic) -> ContractFuture<'_, SubmittedExtrinsic> {
                panic!("后台补查禁止重发")
            }

            fn watch_extrinsic(
                &self,
                signed: SignedExtrinsic,
            ) -> ContractStream<'_, ExtrinsicWatchEvent> {
                self.watch_calls.fetch_add(1, Ordering::SeqCst);
                assert!(self.signed.lock().unwrap().replace(signed).is_none());
                Box::pin(futures::stream::once(async {
                    self.submitted.notify_one();
                    self.emit_finalized.notified().await;
                    // 直接报告最终块，覆盖未收到单独 InBlock 事件的情况。
                    Ok(ExtrinsicWatchEvent::Finalized {
                        block: Self::finalized(),
                    })
                }))
            }

            fn export_state(&self) -> ContractFuture<'_, ExportedChainState> {
                panic!("回归不读持久链快照")
            }

            fn import_state(&self, _: ExportedChainState) -> ContractFuture<'_, StateImportReceipt> {
                panic!("回归不写持久链快照")
            }
        }

        impl AccountNonceSource for Chain {
            fn account_next_index(
                &self,
                account: AccountId32,
                block: VerifiedBlockRef,
            ) -> ContractFuture<'_, AccountNonce> {
                Box::pin(async move { AccountNonce::try_new(&Self::identity(), block, account, 0) })
            }
        }

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            for cold in [false, true] {
                let scope = format!("finalized-recovery-test-{cold}");
                let mut harness = Harness::new();
                harness.service = harness.service.with_scope(scope.clone());
                let cold_secret = SecretBuffer::try_new(vec![0x42; 32]).unwrap();
                let account = if cold {
                    let public = crate::sign::pq_public_key(&cold_secret).unwrap();
                    let account = AccountId32::from_bytes(mldsa::account_id(&public));
                    harness
                        .service
                        .import_cold_account(account, "冷签回归")
                        .await
                        .unwrap();
                    account
                } else {
                    harness
                        .service
                        .import(&known_mnemonic(), "")
                        .await
                        .unwrap()
                        .master_account_id()
                };
                let opens_before = harness.vault.open_calls.load(Ordering::SeqCst);
                let chain = Arc::new(Chain::default());
                let engine = CitizenEngine::new(
                    Some(crate::chain::assets::network("CN").unwrap().config),
                    Some(chain.clone()),
                    Some(harness.vault.clone()),
                    None,
                    None,
                    Some(harness.profiles.clone()),
                    Some(Arc::new(
                        crate::test_resources::MemoryHistoryStore::default(),
                    )),
                    Some(harness.secrets.clone()),
                )
                .with_scope(scope)
                .with_account_nonce_source(chain.clone());
                let ready = || {
                    CapabilityName::ALL
                        .into_iter()
                        .map(CapabilityProbe::ready)
                        .collect()
                };
                engine.update_capabilities(ready()).unwrap();
                engine.begin_provider_start().unwrap();
                engine.complete_provider_start().await.unwrap();
                engine.update_capabilities(ready()).unwrap();
                engine.start_chain_monitor().await.unwrap();

                let best = chain.get_runtime_context_at(Chain::best()).await.unwrap();
                let metadata = crate::chain::codec::decode_metadata_strict(best.metadata()).unwrap();
                let system = metadata.pallet_by_name("System").unwrap();
                let remark = system.call_variant_by_name("remark").unwrap();
                let prepared = engine
                    .prepare_transaction(account, vec![system.index(), remark.index, 0])
                    .await
                    .unwrap();

                let execute = async {
                    match engine
                        .execute_prepared_transaction(prepared.preparation_id())
                        .await
                        .unwrap()
                    {
                        TransactionExecutionStart::Completed(completion) if !cold => completion,
                        TransactionExecutionStart::ExternalSigning {
                            execution_id,
                            intent,
                            ..
                        } if cold => {
                            let signature = crate::sign::sign_account(
                                &cold_secret,
                                account,
                                &intent.signing_message().unwrap(),
                            )
                            .unwrap();
                            engine
                                .complete_external_transaction_execution(
                                    execution_id,
                                    signature,
                                    TransactionExecutionCancellation::default(),
                                )
                                .await
                                .unwrap()
                        }
                        other => panic!("交易签名方式与夹具不一致: {other:?}"),
                    }
                };
                let recover = async {
                    chain.submitted.notified().await;
                    // 当前最终头未到交易所在块，后台不得抢先广播已由原执行观察的交易。
                    engine.poll_chain_monitor().await.unwrap();
                    chain.emit_finalized.notify_one();
                    chain.metadata_failed.notified().await;
                    let history = engine.get_transaction_history(None, 1).await.unwrap();
                    assert_eq!(
                        history.records()[0].status(),
                        &HistoryTransactionStatus::InBlock {
                            block: Chain::finalized().verified()
                        }
                    );
                    // 原观察流已经结束；最终块锚仍使该记录只能核验。
                    engine.poll_chain_monitor().await.unwrap();
                    chain.published_finalized_head.store(true, Ordering::SeqCst);
                    engine.poll_chain_monitor().await.unwrap();
                };
                let (completion, ()) = tokio::time::timeout(std::time::Duration::from_secs(15), async {
                    futures::join!(execute, recover)
                })
                .await
                .unwrap_or_else(|_| {
                    panic!(
                        "原执行未取得后台结果，冷签={cold}，观察次数={}，Metadata读取次数={}，最终头已发布={}",
                        chain.watch_calls.load(Ordering::SeqCst),
                        chain.metadata_reads.load(Ordering::SeqCst),
                        chain.published_finalized_head.load(Ordering::SeqCst),
                    )
                });
                assert_eq!(
                    completion.execution_id().into_bytes(),
                    prepared.preparation_id().into_bytes()
                );
                let expected = ExecutionConclusion::Success {
                    block: Chain::finalized().verified(),
                    extrinsic_index: 0,
                };
                assert_eq!(
                    completion.resolution(),
                    &TransactionExecutionResolution::Finalized(expected.clone())
                );
                let history = engine.get_transaction_history(None, 1).await.unwrap();
                let record = &history.records()[0];
                assert_eq!(record.transaction_hash(), completion.transaction_hash());
                assert_eq!(record.status(), &HistoryTransactionStatus::Execution(expected));
                assert_eq!(chain.watch_calls.load(Ordering::SeqCst), 1);
                assert_eq!(chain.metadata_reads.load(Ordering::SeqCst), 2);
                assert_eq!(
                    harness.vault.open_calls.load(Ordering::SeqCst),
                    opens_before + usize::from(!cold),
                );
            }
        });
    }

    #[test]
    fn cold_accounts_share_one_order_and_never_call_the_secret_vault() {
        block_on(async {
            let harness = Harness::new();
            *harness.vault.availability.lock().unwrap() = VaultAvailability::Unavailable;
            let first_id = AccountId32::from_bytes([0xa1; 32]);
            let second_id = AccountId32::from_bytes([0xa2; 32]);

            let first = harness
                .service
                .import_cold_account(first_id, " 冷钱包1 ")
                .await
                .expect("AccountId 导入冷账户");
            let second_address = crate::wallet::model::citizen_cc58_address(second_id, crate::chain::assets::network("CN").unwrap().config.cc58_prefix());
            let second = harness
                .service
                .import_cold_cc58_account(&second_address, "冷钱包2")
                .await
                .expect("CC58 导入冷账户");
            assert_eq!((first.wallet_index(), second.wallet_index()), (1, 2));
            assert_eq!(first.name(), "冷钱包1");
            assert_eq!(
                harness.service.account_sign_mode(first_id).await.unwrap(),
                Some(WalletSignMode::Cold)
            );

            let revision = harness.service.state().await.unwrap().revision();
            let state = harness
                .service
                .reorder_accounts_without_default_change(revision, vec![first_id, second_id])
                .await
                .unwrap();
            assert_eq!(state.default_account_id(), Some(first_id));
            let renamed = harness
                .service
                .rename_cold_account(second_id, " 离线治理 ")
                .await
                .unwrap();
            assert_eq!(renamed.name(), "离线治理");

            assert_contract_code(
                harness
                    .service
                    .import_cold_account(first_id, "重复")
                    .await
                    .expect_err("重复冷账户必须拒绝"),
                ContractErrorCode::Conflict,
            );
            assert!(harness
                .service
                .reorder_accounts_without_default_change(
                    harness.service.state().await.unwrap().revision(),
                    vec![first_id, first_id],
                )
                .await
                .is_err());

            harness.service.delete_cold_account(first_id).await.unwrap();
            let reimported = harness
                .service
                .import_cold_account(first_id, "重新导入")
                .await
                .unwrap();
            assert_eq!(reimported.wallet_index(), 3, "删除后的 index 不得复用");
            let state = harness.profiles.snapshot();
            assert_eq!(state.ordered_account_ids(), &[second_id, first_id]);
            assert_eq!(state.next_cold_wallet_index(), 4);
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), 0);
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
            assert!(harness.vault.wallet_keys.lock().unwrap().is_empty());
            assert_eq!(harness.secrets.envelope_count(), 0);
        });
    }

    /// 只替换合成MemoryStore中的原槽以模拟持久字段损坏；生产API不提供写入坏模式的入口。 / Only replace the original slot in the synthetic MemoryStore to simulate persistent field damage; the production API does not provide an entrance to write to the bad mode.
    fn seed_diagnostic(harness: &Harness, record: WalletRecord) -> WalletState {
        let before = harness.profiles.snapshot();
        let profile = before
            .profile()
            .filter(|profile| profile.wallet_index() != record.wallet_index())
            .cloned();
        let cold: Vec<_> = before
            .cold_accounts()
            .iter()
            .filter(|account| account.wallet_index() != record.wallet_index())
            .cloned()
            .collect();
        let valid: HashSet<_> = profile
            .iter()
            .flat_map(|profile| profile.accounts())
            .map(|account| account.account_id())
            .chain(cold.iter().map(|account| account.account_id()))
            .collect();
        let order = before
            .ordered_account_ids()
            .iter()
            .copied()
            .filter(|account| valid.contains(account))
            .collect();
        let mut diagnostics: Vec<_> = before
            .diagnostics()
            .iter()
            .filter(|entry| entry.wallet_index() != record.wallet_index())
            .cloned()
            .collect();
        diagnostics.push(record);
        let state = WalletState::try_from_catalog_parts(
            before.revision() + 1,
            profile,
            cold,
            order,
            before.next_cold_wallet_index(),
            None,
            None,
            Vec::new(),
        )
        .unwrap()
        .try_with_diagnostics(diagnostics)
        .unwrap()
        .try_with_active_wallet(before.active_wallet_index())
        .unwrap();
        *harness.profiles.state.lock().unwrap() = state.clone();
        state
    }
    fn broken_mode(mut record: WalletRecord) -> WalletRecord {
        match &mut record {
            WalletRecord::Profile { sign_mode, .. } | WalletRecord::Account { sign_mode, .. } => {
                *sign_mode = "untrusted-mode".to_owned()
            }
        }
        record
    }

    #[test]
    fn diagnostic_hot_wallet_is_present_but_cannot_sign_create_or_select_until_real_proof() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let raw = broken_mode(WalletRecord::from_profile(&profile));
            assert_eq!(
                raw.diagnostic_reason(),
                Some(WalletDiagnosticReason::InvalidSignMode)
            );
            let before = seed_diagnostic(&harness, raw.clone());
            let snapshot = harness.service.state().await.unwrap();
            assert_eq!(
                snapshot.initialization_state(),
                crate::wallet::WalletInitializationState::Ready
            );
            assert!(snapshot.profile().is_none() && snapshot.ordered_account_ids().is_empty());
            assert_eq!(snapshot.diagnostics(), &[raw.clone()]);
            assert_eq!(
                harness
                    .service
                    .account_sign_mode(profile.master_account_id())
                    .await
                    .unwrap(),
                None
            );
            assert!(harness
                .signing_service()
                .sign(profile.master_account_id(), vec![1])
                .await
                .is_err());
            assert!(harness
                .service
                .prepare_create(WalletWordCount::Words12, Zeroizing::new(String::new()))
                .await
                .is_err());
            assert!(harness
                .service
                .set_active_wallet(before.revision(), 0)
                .await
                .is_err());
            let opens = harness.vault.open_calls.load(Ordering::SeqCst);
            let restored = harness
                .service
                .repair_hot_wallet(before.revision(), &raw)
                .await
                .unwrap();
            assert_eq!(restored.profile(), Some(&profile));
            assert!(restored.diagnostics().is_empty());
            assert_eq!(restored.active_wallet_index(), Some(0));
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), opens + 1);
            assert!(harness
                .service
                .repair_hot_wallet(before.revision(), &raw)
                .await
                .is_err());
        });
    }

    #[test]
    fn diagnostic_hot_proof_failure_and_stale_snapshot_never_relabel() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let raw = broken_mode(WalletRecord::from_profile(&profile));
            let before = seed_diagnostic(&harness, raw.clone());
            *harness.vault.availability.lock().unwrap() = VaultAvailability::Unavailable;
            assert!(harness
                .service
                .repair_hot_wallet(before.revision(), &raw)
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
            *harness.vault.availability.lock().unwrap() = VaultAvailability::Available;
            harness
                .secrets
                .insert_envelope(profile.accounts()[0].secret_ref()); // 正式signer可识别与目标公钥不匹配的合成秘密。 / The official signer can identify synthetic secrets that do not match the target public key.
            assert!(harness
                .service
                .repair_hot_wallet(before.revision(), &raw)
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
            let foreign = raw.try_with_wallet_name("不是原快照").unwrap();
            assert!(harness
                .service
                .repair_hot_wallet(before.revision(), &foreign)
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
        });
    }

    #[test]
    fn diagnostic_proof_rechecks_record_after_pending_authentication_even_at_same_revision() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let raw = broken_mode(WalletRecord::from_profile(&profile));
            let before = seed_diagnostic(&harness, raw.clone());
            let (entered, waiting) = futures::channel::oneshot::channel();
            let (release, gate) = futures::channel::oneshot::channel();
            *harness.vault.open_entered.lock().unwrap() = Some(entered);
            *harness.vault.open_gate.lock().unwrap() = Some(gate);
            let change = async {
                waiting.await.unwrap();
                let changed = raw.try_with_wallet_name("合成并发改名").unwrap();
                *harness.profiles.state.lock().unwrap() =
                    before.try_with_diagnostics(vec![changed]).unwrap();
                release.send(()).unwrap();
            };
            let (result, ()) = join!(
                harness.service.repair_hot_wallet(before.revision(), &raw),
                change
            );
            assert_contract_code(result.unwrap_err(), ContractErrorCode::Conflict);
            assert!(harness.profiles.snapshot().profile().is_none());
            assert_eq!(
                harness.profiles.snapshot().diagnostics()[0].wallet_name(),
                "合成并发改名"
            );
        });
    }

    #[test]
    fn cold_reimport_repairs_only_matching_invalid_mode_and_keeps_existing_wallet_facts() {
        block_on(async {
            let harness = Harness::new();
            let account_id = AccountId32::from_bytes([0x51; 32]);
            let account = harness
                .service
                .import_cold_account(account_id, "原名称")
                .await
                .unwrap();
            let raw = broken_mode(WalletRecord::from_cold_account(&account));
            let before = seed_diagnostic(&harness, raw.clone());
            *harness.vault.availability.lock().unwrap() = VaultAvailability::Unavailable; // 元数据查询不依赖强认证可用。 / Metadata query is not available for strong authentication.
            let restored = harness
                .service
                .import_cold_account(account_id, "不能覆盖原名称")
                .await
                .unwrap();
            assert_eq!(restored, account);
            let state = harness.profiles.snapshot();
            assert_eq!(state.revision(), before.revision() + 1);
            assert_eq!(state.active_wallet_index(), before.active_wallet_index());
            assert_eq!(state.default_account_id(), Some(account_id));
            assert!(state.diagnostics().is_empty());
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), 0);
            assert!(harness
                .service
                .import_cold_account(account_id, "")
                .await
                .is_err());
        });
    }

    #[test]
    fn cold_reimport_never_treats_secrets_keys_errors_or_bad_identity_as_absence() {
        block_on(async {
            for case in 0..6 {
                let harness = Harness::new();
                let account_id = AccountId32::from_bytes([0x52; 32]);
                let account = harness
                    .service
                    .import_cold_account(account_id, "原名称")
                    .await
                    .unwrap();
                let mut raw = broken_mode(WalletRecord::from_cold_account(&account));
                if case == 4 {
                    if let WalletRecord::Account { cc58_address, .. } = &mut raw {
                        *cc58_address = "invalid".to_owned();
                    }
                }
                if case == 5 {
                    if let WalletRecord::Account { sign_mode, .. } = &mut raw {
                        *sign_mode = "hot".to_owned();
                    }
                }
                let before = seed_diagnostic(&harness, raw);
                match case {
                    0 => harness
                        .secrets
                        .insert_envelope(SecretRef::account_mini_secret(
                            0,
                            VaultGeneration::from_bytes([9; 16]),
                            SecretOwner::from_bytes([8; 16]),
                            account_id,
                        )),
                    1 => {
                        harness.vault.wallet_keys.lock().unwrap().insert((
                            account.wallet_index(),
                            VaultGeneration::from_bytes([99; 16]),
                        ));
                    }
                    2 => {
                        *harness.secrets.presence_error.lock().unwrap() =
                            Some(ContractErrorCode::Storage)
                    }
                    3 => {
                        *harness.vault.presence_error.lock().unwrap() =
                            Some(ContractErrorCode::Unsupported)
                    }
                    _ => {}
                }
                assert!(harness
                    .service
                    .import_cold_account(account_id, "")
                    .await
                    .is_err());
                assert_eq!(harness.profiles.snapshot(), before);
            }
        });
    }

    #[test]
    fn diagnostic_rename_and_delete_preserve_other_records_and_use_existing_cleanup() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let cold = harness
                .service
                .import_cold_account(AccountId32::from_bytes([0x53; 32]), "另一个")
                .await
                .unwrap();
            let cold_record = broken_mode(WalletRecord::from_cold_account(&cold));
            seed_diagnostic(&harness, cold_record.clone());
            let hot_record = broken_mode(WalletRecord::from_profile(&profile));
            let before = seed_diagnostic(&harness, hot_record.clone());
            let renamed = harness
                .service
                .rename_diagnostic_wallet(before.revision(), &hot_record, "重命名")
                .await
                .unwrap();
            assert_eq!(renamed.diagnostic(0).unwrap().wallet_name(), "重命名");
            assert_eq!(renamed.diagnostic(cold.wallet_index()), Some(&cold_record));
            assert_eq!(renamed.diagnostic(0).unwrap().sign_mode(), "untrusted-mode");
            assert!(harness
                .service
                .delete_diagnostic_wallet(before.revision(), &hot_record)
                .await
                .is_err());
            let hot = renamed.diagnostic(0).unwrap().clone();
            let opens = harness.vault.open_calls.load(Ordering::SeqCst);
            let removed = harness
                .service
                .delete_diagnostic_wallet(renamed.revision(), &hot)
                .await
                .unwrap();
            assert!(removed.profile().is_none() && !removed.cleanup_pending());
            assert_eq!(removed.diagnostics(), &[cold_record.clone()]);
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), opens); // 无签名删除不得额外取私钥。 / Do not take additional private key for deletion without signature.
            assert!(!harness.vault.has_key(0, profile.generation()));
            let removed_cold = harness
                .service
                .delete_diagnostic_wallet(removed.revision(), &cold_record)
                .await
                .unwrap();
            assert!(removed_cold.diagnostics().is_empty());
            assert_eq!(
                harness
                    .service
                    .state()
                    .await
                    .unwrap()
                    .initialization_state(),
                crate::wallet::WalletInitializationState::Empty
            );
        });
    }

    #[test]
    fn diagnostic_changes_handle_cas_failures_and_plain_wipe_without_losing_pending_ownership() {
        block_on(async {
            for fault in [WriteFault::BeforeWrite, WriteFault::AfterWrite] {
                let harness = Harness::new();
                let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
                let raw = broken_mode(WalletRecord::from_profile(&profile));
                let before = seed_diagnostic(&harness, raw.clone());
                *harness.profiles.next_fault.lock().unwrap() = fault;
                let result = harness
                    .service
                    .rename_diagnostic_wallet(before.revision(), &raw, "已改名")
                    .await;
                if fault == WriteFault::BeforeWrite {
                    assert!(result.is_err());
                    assert_eq!(harness.profiles.snapshot(), before);
                } else {
                    assert_eq!(
                        result.unwrap().diagnostic(0).unwrap().wallet_name(),
                        "已改名"
                    );
                }
                harness.service.wipe_wallets(Ok(())).await.unwrap();
                assert!(harness.profiles.snapshot().diagnostics().is_empty());
            }
        });
    }

    #[test]
    fn hot_mode_proof_uses_original_domain_and_wrong_secret_never_commits() {
        block_on(async {
            for wrong_secret in [false, true] {
                let harness = Harness::new();
                let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
                let raw = broken_mode(WalletRecord::from_profile(&profile));
                let before = seed_diagnostic(&harness, raw.clone());
                let challenge = [0x55; 32];
                let mut scale = crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash().as_bytes().to_vec();
                scale.extend_from_slice(profile.master_account_id().as_bytes());
                scale.extend_from_slice(b"\x0chot");
                scale.extend_from_slice(&challenge);
                let expected =
                    crate::sign::encode_signing_payload(crate::sign::SigningPayload::Message {
                        op_tag: 0x23,
                        scale_payload: &scale,
                    })
                    .unwrap();
                assert_eq!(
                    crate::wallet::hot_mode_payload(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(),profile.master_account_id(), &challenge)
                        .unwrap(),
                    expected
                );
                if wrong_secret {
                    let reference = profile.accounts()[0].secret_ref();
                    let envelope = EncryptedSecretEnvelope::try_new(
                        1,
                        Hash32Bytes::from_bytes(secret_ref_digest(reference)),
                        vec![13; 32],
                    )
                    .unwrap();
                    let snapshot = EncryptedSecretBlobSnapshot::empty()
                        .try_advance(EncryptedSecretBlobState::Sealed {
                            provisioning_operation_id: [0x55; 16],
                            envelope,
                        })
                        .unwrap();
                    harness
                        .secrets
                        .entries
                        .lock()
                        .unwrap()
                        .insert(reference, snapshot);
                }
                let result = harness
                    .service
                    .repair_hot_wallet(before.revision(), &raw)
                    .await;
                if wrong_secret {
                    assert_contract_code(result.unwrap_err(), ContractErrorCode::Integrity);
                    assert_eq!(harness.profiles.snapshot(), before);
                } else {
                    assert!(result.unwrap().diagnostics().is_empty());
                }
            }
        });
    }

    #[test]
    fn missing_account_references_never_authorize_unprovable_cleanup() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let mut raw = WalletRecord::from_profile(&profile);
            if let WalletRecord::Profile { accounts, .. } = &mut raw {
                accounts.clear();
            }
            let before = seed_diagnostic(&harness, raw.clone());
            assert_eq!(raw.cc58_address(), None);
            assert!(harness
                .service
                .delete_diagnostic_wallet(before.revision(), &raw)
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
            assert!(harness.vault.has_key(0, profile.generation()));
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
        });
    }

    #[test]
    fn ordinary_account_and_metadata_changes_keep_unrelated_diagnostics_byte_for_byte() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let cold = harness
                .service
                .import_cold_account(AccountId32::from_bytes([0x54; 32]), "异常保留")
                .await
                .unwrap();
            let raw = broken_mode(WalletRecord::from_cold_account(&cold));
            seed_diagnostic(&harness, raw.clone());
            let state = harness.profiles.snapshot();
            harness
                .service
                .set_active_wallet(state.revision(), 0)
                .await
                .unwrap();
            let state = harness.profiles.snapshot();
            harness
                .service
                .rename_wallet(state.revision(), 0, "正常钱包")
                .await
                .unwrap();
            harness
                .service
                .rename_account(profile.master_account_id(), "正常账户")
                .await
                .unwrap();
            harness
                .service
                .add_next_account(&known_mnemonic(), "", mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            assert_eq!(harness.profiles.snapshot().diagnostics(), &[raw]);
        });
    }

    #[test]
    fn engine_internal_cold_wallet_surface_uses_the_same_catalog_state() {
        use crate::capability::Modules;

        block_on(async {
            let harness = Harness::new();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let account_id = AccountId32::from_bytes([0xac; 32]);
            let imported = engine
                .import_cold_wallet_account(account_id, "冷签账户".to_owned())
                .await
                .unwrap();
            assert_eq!(imported.account_id(), account_id);
            assert_eq!(
                engine.wallet_account_sign_mode(account_id).await.unwrap(),
                Some(WalletSignMode::Cold)
            );
            assert_eq!(
                engine.wallet_state().await.unwrap().default_account_id(),
                Some(account_id)
            );
            engine
                .rename_cold_wallet_account(account_id, "治理冷签".to_owned())
                .await
                .unwrap();
            engine.delete_cold_wallet_account(account_id).await.unwrap();
            assert!(engine
                .wallet_state()
                .await
                .unwrap()
                .cold_accounts()
                .is_empty());
            engine.dispose().unwrap();
        });
    }

    #[test]
    fn public_catalog_reorder_uses_revision_and_cannot_change_the_default_account() {
        use crate::capability::Modules;

        block_on(async {
            let harness = Harness::new();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let first = AccountId32::from_bytes([0xad; 32]);
            let second = AccountId32::from_bytes([0xae; 32]);
            engine
                .import_cold_wallet_account(first, "默认冷账户".to_owned())
                .await
                .unwrap();
            engine
                .import_cold_wallet_account(second, "备用冷账户".to_owned())
                .await
                .unwrap();
            let state = engine.wallet_state().await.unwrap();

            let changed_default = engine
                .reorder_wallet_accounts_without_default_change(state.revision(), vec![second, first])
                .await
                .expect_err("未授权默认账户变更必须失败");
            assert_contract_code(changed_default, ContractErrorCode::InvalidArgument);
            assert_eq!(
                engine.wallet_state().await.unwrap().default_account_id(),
                Some(first)
            );

            let stale = engine
                .reorder_wallet_accounts_without_default_change(
                    state.revision().saturating_sub(1),
                    vec![first, second],
                )
                .await
                .expect_err("过期 revision 必须失败");
            assert_contract_code(stale, ContractErrorCode::Conflict);

            let reordered = engine
                .reorder_wallet_accounts_without_default_change(state.revision(), vec![first, second])
                .await
                .unwrap();
            assert_eq!(reordered.default_account_id(), Some(first));
            assert_eq!(reordered.revision(), state.revision() + 1);

            let renamed = engine
                .rename_wallet_account_any(second, " 离线治理 ".to_owned())
                .await
                .unwrap();
            assert_eq!(
                renamed.cold_account_by_id(second).unwrap().name(),
                "离线治理"
            );
            let deleted = engine.delete_wallet_account_any(second).await.unwrap();
            assert!(deleted.cold_account_by_id(second).is_none());
            assert_eq!(deleted.removed_accounts(), &[second]);
            assert!(!deleted.cleanup_pending());
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), 0);
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
            engine.dispose().unwrap();
        });
    }

    #[test]
    fn generic_signing_intent_routes_hot_and_cold_accounts_without_business_payload_knowledge() {
        use crate::capability::Modules;

        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let hot = profile.master_account_id();
            let cold = AccountId32::from_bytes([0xaf; 32]);
            harness
                .service
                .import_cold_account(cold, "外部签名账户")
                .await
                .unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET | Modules::SIGNING).unwrap());

            let intent = SigningIntent::try_new(
                hot,
                b"opaque consumer bytes".to_vec(),
                SigningTransform::Blake2Domain(b"third-party.example".to_vec()),
            )
            .unwrap();
            let signing_message = intent.signing_message().unwrap();
            let payload_hash = intent.payload_hash().unwrap();
            let completion = engine.sign_wallet_intent(intent).await.unwrap();
            assert_eq!(completion.account_id(), hot);
            assert_eq!(completion.payload_hash(), payload_hash);
            assert!(crate::sign::verify(
                Sr25519PublicKey::from_bytes(hot.into_bytes()),
                signing_message,
                completion.signature(),
            )
            .unwrap());

            let vault_calls = harness.vault.open_calls.load(Ordering::SeqCst);
            let failure = engine
                .sign_wallet_intent(
                    SigningIntent::try_new(cold, vec![0x01], SigningTransform::Raw).unwrap(),
                )
                .await
                .expect_err("冷账户必须交给外部签名 transport");
            assert_contract_code(failure, ContractErrorCode::Unsupported);
            assert_eq!(
                harness.vault.open_calls.load(Ordering::SeqCst),
                vault_calls,
                "冷账户路由不得尝试读取 SDK 热钱包金库",
            );
            engine.dispose().unwrap();
        });
    }

    #[test]
    fn hot_default_account_change_signs_the_frozen_order_and_commits_once() {
        use crate::capability::Modules;

        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let cold = AccountId32::from_bytes([0xb0; 32]);
            harness
                .service
                .import_cold_account(cold, "冷账户")
                .await
                .unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET | Modules::SIGNING).unwrap());
            let before = engine.wallet_state().await.unwrap();
            let expected_before = profile
                .accounts()
                .iter()
                .map(|account| account.account_id())
                .chain(std::iter::once(cold))
                .collect::<Vec<_>>();
            let mut expected_after = expected_before.clone();
            expected_after.rotate_right(1);
            let authorization = engine
                .prepare_default_wallet_account_change(before.revision(), expected_after.clone(), 120)
                .await
                .unwrap();

            assert_eq!(authorization.before_account_ids(), expected_before.as_slice());
            assert_eq!(authorization.ordered_account_ids(), expected_after.as_slice());
            let committed = engine
                .authorize_hot_default_wallet_account_change(authorization)
                .await
                .unwrap();
            assert_eq!(committed.ordered_account_ids(), expected_after.as_slice());
            assert_eq!(committed.default_account_id(), Some(cold));
            assert_eq!(committed.revision(), before.revision() + 1);
            engine.dispose().unwrap();
        });
    }

    #[test]
    fn external_signature_can_authorize_cold_default_change_without_opening_the_sdk_vault() {
        use crate::capability::Modules;

        block_on(async {
            let harness = Harness::new();
            let external_secret = SecretBuffer::try_new(vec![0x41; 32]).unwrap();
            let external_public = crate::sign::public_key(&external_secret).unwrap();
            let current = AccountId32::from_bytes(*external_public.as_bytes());
            let next = AccountId32::from_bytes([0xb1; 32]);
            harness
                .service
                .import_cold_account(current, "当前外部账户")
                .await
                .unwrap();
            harness
                .service
                .import_cold_account(next, "下一个外部账户")
                .await
                .unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET | Modules::SIGNING).unwrap());
            let before = engine.wallet_state().await.unwrap();
            let authorization = engine
                .prepare_default_wallet_account_change(before.revision(), vec![next, current], 120)
                .await
                .unwrap();
            let signature = crate::sign::sign(
                &external_secret,
                authorization
                    .signing_intent()
                    .unwrap()
                    .signing_message()
                    .unwrap(),
            )
            .unwrap();
            let committed = engine
                .commit_default_wallet_account_change(&authorization, signature)
                .await
                .unwrap();

            assert_eq!(committed.default_account_id(), Some(next));
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), 0);
            engine.dispose().unwrap();
        });
    }

    #[test]
    fn default_account_authorization_rejects_stale_or_expired_snapshots() {
        use crate::capability::Modules;

        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let hot = profile.master_account_id();
            let cold = AccountId32::from_bytes([0xb2; 32]);
            harness
                .service
                .import_cold_account(cold, "冷账户")
                .await
                .unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET | Modules::SIGNING).unwrap());
            let before = engine.wallet_state().await.unwrap();
            let target_order = std::iter::once(cold)
                .chain(profile.accounts().iter().map(|account| account.account_id()))
                .collect::<Vec<_>>();
            let stale_authorization = engine
                .prepare_default_wallet_account_change(before.revision(), target_order.clone(), 120)
                .await
                .unwrap();
            engine
                .rename_wallet_account_any(cold, "已修改目录".to_owned())
                .await
                .unwrap();
            let stale = engine
                .authorize_hot_default_wallet_account_change(stale_authorization)
                .await
                .expect_err("签名期间目录变化必须使授权失效");
            assert_contract_code(stale, ContractErrorCode::Conflict);
            assert_eq!(
                engine.wallet_state().await.unwrap().default_account_id(),
                Some(hot)
            );

            let current = engine.wallet_state().await.unwrap();
            let expired_authorization = harness
                .service
                .prepare_default_account_change(current.revision(), target_order, 1)
                .await
                .unwrap();
            harness
                .clock
                .0
                .store(expired_authorization.expires_at() * 1_000, Ordering::SeqCst);
            let expired = harness
                .service
                .commit_default_account_change(
                    &expired_authorization,
                    Sr25519Signature::from_bytes([0; 64]),
                )
                .await
                .expect_err("过期授权必须在验签或写入前拒绝");
            assert_contract_code(expired, ContractErrorCode::Timeout);
            assert_eq!(
                engine.wallet_state().await.unwrap().default_account_id(),
                Some(hot)
            );
            engine.dispose().unwrap();
        });
    }

    #[test]
    fn hot_wallet_changes_preserve_cold_accounts_and_cross_mode_duplicates_fail() {
        block_on(async {
            let harness = Harness::new();
            let cold_id = AccountId32::from_bytes([0xb1; 32]);
            harness
                .service
                .import_cold_account(cold_id, "冷账户")
                .await
                .unwrap();

            let mnemonic = known_mnemonic();
            let hot = harness.service.import(&mnemonic, "").await.unwrap();
            let hot_id = hot.master_account_id();
            let mut expected_order = vec![cold_id];
            expected_order.extend(hot.accounts().iter().map(|account| account.account_id()));
            let state = harness.profiles.snapshot();
            assert_eq!(state.ordered_account_ids(), expected_order.as_slice());
            assert_eq!(state.cold_accounts().len(), 1);
            assert_contract_code(
                harness
                    .service
                    .import_cold_account(hot_id, "重复热账户")
                    .await
                    .expect_err("热冷 AccountId 不得重复"),
                ContractErrorCode::Conflict,
            );

            let child = harness
                .service
                .add_accounts(&mnemonic, "", &[3], mldsa::AccountAlgorithm::default())
                .await
                .unwrap()
                .account_by_index(3)
                .unwrap()
                .account_id();
            expected_order.push(child);
            assert_eq!(
                harness.profiles.snapshot().ordered_account_ids(),
                expected_order.as_slice()
            );
            let removed = harness.service.sign_and_delete_wallet().await.unwrap();
            assert_eq!(removed.removed_accounts().len(), hot.accounts().len() + 1);
            assert!(!removed.removed_accounts().contains(&cold_id));
            let state = harness.profiles.snapshot();
            assert!(state.profile().is_none());
            assert_eq!(state.cold_accounts().len(), 1);
            assert_eq!(state.ordered_account_ids(), &[cold_id]);
            assert_eq!(state.default_account_id(), Some(cold_id));
        });
    }

    #[test]
    fn signing_guard_rejects_before_auth_without_wallet_management() {
        block_on(async {
            let harness = Harness::new();
            let mnemonic = SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            let auth_before = harness.vault.open_calls.load(Ordering::SeqCst);
            let writes_before = harness.profiles.cas_calls.load(Ordering::SeqCst);
            let result = harness
                .signing_service()
                .sign_guarded(profile.master_account_id(), vec![4, 0], &|| {
                    Err(EngineError::Cancelled)
                })
                .await;
            assert_eq!(result, Err(EngineError::Cancelled));
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), auth_before);
            assert_eq!(
                harness.profiles.cas_calls.load(Ordering::SeqCst),
                writes_before
            );
        });
    }

    /// 钱包级标签不能被追加、账户改名或当前账户切换覆盖。 / Wallet-level labels cannot be added, account renamed or current account switching override.
    #[test]
    fn wallet_name_is_independent_and_survives_account_mutations() {
        block_on(async {
            let h = Harness::new();
            let mnemonic = known_mnemonic();
            let original = h.service.import(&mnemonic, "").await.unwrap();
            let account_name = original.accounts()[0].name().to_owned();
            let before = h.profiles.snapshot();
            let calls = h.vault.open_calls.load(Ordering::SeqCst);
            let renamed = h
                .service
                .rename_wallet(before.revision(), 0, " 我的钱包 ")
                .await
                .unwrap();
            assert_eq!(renamed.profile().unwrap().wallet_name(), "我的钱包");
            assert_eq!(
                renamed.profile().unwrap().accounts()[0].name(),
                account_name
            );
            assert_eq!(renamed.ordered_account_ids(), before.ordered_account_ids());
            assert_eq!(h.vault.open_calls.load(Ordering::SeqCst), calls);
            let expanded = h.service.add_accounts(&mnemonic, "", &[3], mldsa::AccountAlgorithm::default()).await.unwrap();
            let child = expanded.account_by_index(3).unwrap().account_id();
            assert_eq!(expanded.wallet_name(), "我的钱包");
            assert_eq!(
                h.service
                    .set_active_account(child)
                    .await
                    .unwrap()
                    .wallet_name(),
                "我的钱包"
            );
            let changed = h
                .service
                .rename_account(child, "账户单独名称")
                .await
                .unwrap();
            assert_eq!(changed.wallet_name(), "我的钱包");
            h.service.delete_account(child).await.unwrap();
            assert_eq!(
                h.service.profile().await.unwrap().unwrap().wallet_name(),
                "我的钱包"
            );
        });
    }

    /// 两种当前选择和默认顺序分别不变，冷钱包元数据操作不访问不可用金库。 / The current selection and default order of the two types remain unchanged, and the cold wallet metadata operation does not access the unavailable vault.
    #[test]
    fn payment_wallet_selection_is_revision_bound_and_independent_of_default() {
        block_on(async {
            let h = Harness::new();
            *h.vault.availability.lock().unwrap() = VaultAvailability::Unavailable;
            let a = AccountId32::from_bytes([0xe1; 32]);
            let b = AccountId32::from_bytes([0xe2; 32]);
            h.service.import_cold_account(a, "一").await.unwrap();
            h.service.import_cold_account(b, "二").await.unwrap();
            let before = h.profiles.snapshot();
            assert_eq!(before.active_wallet_index(), Some(2));
            let selected = h
                .service
                .set_active_wallet(before.revision(), 1)
                .await
                .unwrap();
            assert_eq!(selected.active_wallet_index(), Some(1));
            assert_eq!(selected.default_account_id(), before.default_account_id());
            assert_eq!(selected.ordered_account_ids(), before.ordered_account_ids());
            let writes = h.profiles.cas_calls.load(Ordering::SeqCst);
            assert_eq!(
                h.service
                    .set_active_wallet(selected.revision(), 1)
                    .await
                    .unwrap(),
                selected
            );
            assert_eq!(h.profiles.cas_calls.load(Ordering::SeqCst), writes);
            assert_contract_code(
                h.service
                    .set_active_wallet(before.revision(), 2)
                    .await
                    .unwrap_err(),
                ContractErrorCode::Conflict,
            );
            assert_contract_code(
                h.service
                    .set_active_wallet(selected.revision(), 99)
                    .await
                    .unwrap_err(),
                ContractErrorCode::NotFound,
            );
            assert_eq!(h.profiles.snapshot(), selected);
            let renamed = h
                .service
                .rename_wallet(selected.revision(), 2, "冷钱包名字")
                .await
                .unwrap();
            assert_eq!(renamed.cold_account_by_id(b).unwrap().name(), "冷钱包名字");
            assert_eq!(renamed.active_wallet_index(), Some(1));
            assert_eq!(h.vault.open_calls.load(Ordering::SeqCst), 0);
            assert_eq!(h.secrets.envelope_count(), 0);
        });
    }

    #[test]
    fn wallet_metadata_rejects_bad_names_and_preserves_failed_cas() {
        block_on(async {
            let h = Harness::new();
            h.service
                .import_cold_account(AccountId32::from_bytes([0xe3; 32]), "原名")
                .await
                .unwrap();
            let before = h.profiles.snapshot();
            for name in [
                String::new(),
                " ".into(),
                "坏\u{0085}名".into(),
                "名".repeat(11),
            ] {
                assert_contract_code(
                    h.service
                        .rename_wallet(before.revision(), 1, &name)
                        .await
                        .unwrap_err(),
                    ContractErrorCode::InvalidArgument,
                );
                assert_eq!(h.profiles.snapshot(), before);
            }
            let boundary = "名".repeat(10);
            *h.profiles.next_fault.lock().unwrap() = WriteFault::BeforeWrite;
            assert!(h
                .service
                .rename_wallet(before.revision(), 1, &boundary)
                .await
                .is_err());
            assert_eq!(h.profiles.snapshot(), before);
            h.profiles.fail_next_after_write();
            let after = h
                .service
                .rename_wallet(before.revision(), 1, &boundary)
                .await
                .unwrap();
            assert_eq!(after.cold_accounts()[0].name(), boundary);
            assert_eq!(
                after,
                h.profiles.snapshot(),
                "写后异常只有精确回读候选才算成功"
            );
            assert_contract_code(
                h.service
                    .rename_wallet(before.revision(), 1, "旧修订")
                    .await
                    .unwrap_err(),
                ContractErrorCode::Conflict,
            );
            assert_eq!(h.profiles.snapshot(), after);
        });
    }

    #[test]
    fn deleting_selected_wallet_chooses_last_remaining_without_reordering_accounts() {
        block_on(async {
            let h = Harness::new();
            for byte in 1..=3 {
                h.service
                    .import_cold_account(AccountId32::from_bytes([byte; 32]), "")
                    .await
                    .unwrap();
            }
            let before = h.profiles.snapshot();
            h.service
                .set_active_wallet(before.revision(), 1)
                .await
                .unwrap();
            h.service
                .delete_cold_account(AccountId32::from_bytes([1; 32]))
                .await
                .unwrap();
            let after = h.profiles.snapshot();
            assert_eq!(
                after.active_wallet_index(),
                Some(3),
                "原交互按wallet_index取最后一只"
            );
            assert_eq!(
                after.default_account_id(),
                Some(AccountId32::from_bytes([2; 32]))
            );
            h.service
                .delete_cold_account(AccountId32::from_bytes([3; 32]))
                .await
                .unwrap();
            assert_eq!(h.profiles.snapshot().active_wallet_index(), Some(2));
            h.service
                .delete_cold_account(AccountId32::from_bytes([2; 32]))
                .await
                .unwrap();
            assert_eq!(h.profiles.snapshot().active_wallet_index(), None);
        });
    }

    #[test]
    fn signing_guard_cancellation_drains_late_auth_and_never_returns_signature() {
        use std::sync::atomic::AtomicBool;
        block_on(async {
            let harness = Harness::new();
            harness.entropy.0.store(224, Ordering::SeqCst);
            let mnemonic = SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            let (release, gate) = futures::channel::oneshot::channel();
            *harness.vault.open_gate.lock().unwrap() = Some(gate);
            let (entered, entered_rx) = futures::channel::oneshot::channel();
            *harness.vault.open_entered.lock().unwrap() = Some(entered);
            let cancelled = AtomicBool::new(false);
            let completed = harness.vault.open_completed.load(Ordering::SeqCst);
            let guard = || {
                if cancelled.load(Ordering::SeqCst) {
                    Err(EngineError::Cancelled)
                } else {
                    Ok(())
                }
            };
            let service = harness.signing_service();
            let work = Box::pin(service.sign_guarded(profile.master_account_id(), vec![4, 0], &guard));
            let work = match futures::future::select(work, entered_rx).await {
                futures::future::Either::Right((Ok(()), work)) => work,
                _ => panic!("必须进入真实授权等待"),
            };
            cancelled.store(true, Ordering::SeqCst);
            assert_eq!(
                harness.vault.open_completed.load(Ordering::SeqCst),
                completed
            );
            release.send(()).unwrap();
            assert_eq!(work.await, Err(EngineError::Cancelled));
            assert_eq!(
                harness.vault.open_completed.load(Ordering::SeqCst),
                completed + 1
            );
        });
    }

    #[test]
    fn every_supported_word_count_round_trips_backup_import_accounts_and_deletion() {
        block_on(async {
            for count in [
                WalletWordCount::Words12,
                WalletWordCount::Words18,
                WalletWordCount::Words24,
            ] {
                for password in ["", "abcdef"] {
                    let created = Harness::new();
                    let prepared = created
                        .service
                        .prepare_create(count, Zeroizing::new(password.to_owned()))
                        .await
                        .unwrap();
                    assert!(created.profiles.snapshot().profile().is_none());
                    assert_eq!(created.secrets.envelope_count(), 0);
                    let backup = prepared.with_mnemonic(|words| {
                        assert_eq!(
                            std::str::from_utf8(words)
                                .unwrap()
                                .split_whitespace()
                                .count(),
                            count.words()
                        );
                        SecretBuffer::try_new(words.to_vec()).unwrap()
                    });
                    let profile = created
                        .service
                        .commit_create_after_backup(prepared)
                        .await
                        .unwrap();
                    let restored = Harness::new();
                    let imported = restored.service.import(&backup, password).await.unwrap();
                    assert_eq!(profile.master_account_id(), imported.master_account_id());
                    assert!(profile.accounts().iter().map(|account| account.account_id()).eq(
                        imported.accounts().iter().map(|account| account.account_id())
                    ));
                    let accounts = restored
                        .service
                        .add_accounts(&backup, password, &[1989, 3], mldsa::AccountAlgorithm::default())
                        .await
                        .unwrap();
                    assert_eq!(
                        accounts
                            .accounts()
                            .iter()
                            .skip(imported.accounts().len())
                            .map(|account| account.index())
                            .collect::<Vec<_>>(),
                        vec![3, 1989]
                    );
                    let before = restored.profiles.snapshot();
                    assert!(restored
                        .service
                        .add_accounts(&backup, "wrong!", &[4], mldsa::AccountAlgorithm::default())
                        .await
                        .is_err());
                    assert_eq!(restored.profiles.snapshot(), before);
                    restored
                        .service
                        .delete_account(accounts.account_by_index(3).unwrap().account_id())
                        .await
                        .unwrap();
                    restored.service.wipe_wallets(Ok(())).await.unwrap();
                    assert!(restored.service.profile().await.unwrap().is_none());
                    assert_eq!(restored.secrets.envelope_count(), 0);
                }
            }
        });
    }

    #[test]
    fn creating_or_importing_initial_accounts_opens_the_hardware_vault_once() {
        block_on(async {
            for create in [true, false] {
                let harness = Harness::new();
                let profile = if create {
                    create_confirmed(&harness.service, WalletWordCount::Words12, "")
                        .await
                        .0
                } else {
                    harness.service.import(&known_mnemonic(), "").await.unwrap()
                };
                let expected = if mldsa::legacy_derivation_allowed() {
                    vec![
                        (0, "经典账户0"),
                        (0, "量子账户0"),
                        (1, "经典账户1"),
                        (1, "量子账户1"),
                        (2, "经典账户2"),
                        (2, "量子账户2"),
                    ]
                } else {
                    vec![(0, "量子账户0"), (1, "量子账户1"), (2, "量子账户2")]
                };
                assert_eq!(
                    profile
                        .accounts()
                        .iter()
                        .map(|account| (account.index(), account.name()))
                        .collect::<Vec<_>>(),
                    expected
                );
                assert_eq!(harness.secrets.envelope_count(), expected.len());
                let saved = harness.service.state().await.unwrap();
                assert_eq!(saved.profile(), Some(&profile));
                let primary = profile.accounts()[0].account_id();
                assert_eq!(saved.default_account_id(), Some(primary));
                assert_eq!(profile.master_account_id(), primary);
                assert_eq!(harness.vault.ensure_calls.load(Ordering::SeqCst), 1);
                assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), 1);
                assert_eq!(harness.vault.authorize_calls.load(Ordering::SeqCst), 0);
                // 先验证初始化的金库次数，再逐个使用已持久保存的账户签名。 / Verify the number of initialized vaults first, and then use the persistently saved account signatures one by one.
                for account in profile.accounts() {
                    assert!(harness.secrets.has_envelope(account.secret_ref()));
                    let account_id = account.account_id();
                    let message = b"initial wallet signing regression";
                    let signature = harness
                        .signing_service()
                        .sign(account_id, message.to_vec())
                        .await
                        .unwrap();
                    assert_eq!(
                        matches!(&signature, crate::sign::AccountSignature::Sr25519(_)),
                        account.name().starts_with("经典")
                    );
                    assert!(crate::sign::verify(account_id, message, signature).unwrap());
                }
            }
        });
    }

    #[test]
    fn create_add_accounts_usability_and_local_signing_form_one_complete_lifecycle() {
        block_on(async {
            let harness = Harness::new();
            let (created_profile, mnemonic) =
                create_confirmed(&harness.service, WalletWordCount::Words12, "Aa1!中华").await;
            assert_eq!(created_profile.origin(), WalletOrigin::Created);
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(created_profile.clone())
            );

            let master = created_profile.master_account_id();
            let message = b"CitizenSDK wallet signing contract".to_vec();
            let signature = harness
                .signing_service()
                .sign(master, message.clone())
                .await
                .expect("账户0本地签名");
            assert!(crate::sign::verify(
                crate::sign::Sr25519PublicKey::from_bytes(*master.as_bytes()),
                message,
                signature,
            )
            .unwrap());

            let added = harness
                .service
                .add_accounts(&mnemonic, "Aa1!中华", &[4, 3], mldsa::AccountAlgorithm::default())
                .await
                .expect("追加账户按 index 排序");
            assert_eq!(
                added
                    .accounts()
                    .iter()
                    .skip(created_profile.accounts().len())
                    .map(|account| account.index())
                    .collect::<Vec<_>>(),
                vec![3, 4]
            );
            let child = added.account_by_index(3).unwrap().account_id();
            let active = harness
                .service
                .set_active_account(child)
                .await
                .expect("切换 active account");
            assert_eq!(active.active_account_id(), child);
            let renamed = harness
                .service
                .rename_account(child, " 日常账户 ")
                .await
                .expect("重命名账户");
            assert_eq!(renamed.account_by_id(child).unwrap().name(), "日常账户");
            assert_eq!(harness.secrets.envelope_count(), created_profile.accounts().len() + 2);
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(renamed)
            );

            let before = harness.profiles.snapshot();
            assert_contract_code(
                harness
                    .service
                    .add_accounts(&mnemonic, "wrong!", &[5], mldsa::AccountAlgorithm::default())
                    .await
                    .expect_err("错误 password 不得追加账户"),
                ContractErrorCode::AuthenticationRequired,
            );
            assert_eq!(harness.profiles.snapshot(), before);
        });
    }

    #[test]
    fn import_uses_the_same_verified_account_and_missing_ciphertext_is_not_usable() {
        block_on(async {
            let harness = Harness::new();
            let mnemonic = known_mnemonic();
            let imported = harness
                .service
                .import(&mnemonic, "")
                .await
                .expect("导入冻结助记词");
            assert_eq!(imported.origin(), WalletOrigin::Imported);
            assert_eq!(
                imported.master_account_id().as_bytes(),
                &decode_fixed_hex::<32>(
                    "2afba9278e30ccf6a6ceb3a8b6e336b70068f045c666f2e7f4f9cc5f47db8972"
                )
            );
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(imported.clone())
            );

            harness
                .secrets
                .remove_without_contract(imported.accounts()[0].secret_ref());
            assert_eq!(harness.service.usable_profile().await.unwrap(), None);
        });
    }

    #[test]
    fn unavailable_security_never_persists_creation_or_import_side_effects() {
        block_on(async {
            for (availability, code) in [
                (
                    VaultAvailability::NoStrongUserAuthentication,
                    ContractErrorCode::AuthenticationRequired,
                ),
                (
                    VaultAvailability::Unsupported,
                    ContractErrorCode::Unsupported,
                ),
                (
                    VaultAvailability::Unavailable,
                    ContractErrorCode::Unavailable,
                ),
            ] {
                let harness = Harness::new();
                *harness.vault.availability.lock().unwrap() = availability;
                assert_contract_code(
                    harness
                        .service
                        .prepare_create(WalletWordCount::Words12, Zeroizing::new(String::new()))
                        .await
                        .unwrap_err(),
                    code,
                );
                assert_contract_code(
                    harness
                        .service
                        .import(&known_mnemonic(), "")
                        .await
                        .unwrap_err(),
                    code,
                );
                assert_eq!(harness.profiles.snapshot(), WalletState::empty());
                assert_eq!(harness.profiles.cas_calls.load(Ordering::SeqCst), 0);
                assert_eq!(harness.secrets.envelope_count(), 0);
                assert!(harness.vault.wallet_keys.lock().unwrap().is_empty());
            }
        });
    }

    #[test]
    fn public_profile_and_rename_need_no_unlock_and_invalid_names_never_commit() {
        block_on(async {
            let harness = Harness::new();
            assert!(harness.service.profile().await.unwrap().is_none());
            assert!(harness.service.usable_profile().await.unwrap().is_none());
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            *harness.vault.availability.lock().unwrap() = VaultAvailability::Unavailable;
            assert_eq!(
                harness.service.profile().await.unwrap(),
                Some(profile.clone())
            );
            let renamed = harness
                .service
                .rename_account(profile.master_account_id(), " 本地名称 ")
                .await
                .unwrap();
            assert_eq!(renamed.accounts()[0].name(), "本地名称");
            let before = harness.profiles.snapshot();
            for name in ["", "   ", &"a".repeat(257)] {
                assert!(harness
                    .service
                    .rename_account(profile.master_account_id(), name)
                    .await
                    .is_err());
            }
            let unknown = AccountId32::from_bytes([0xf1; 32]);
            assert!(harness
                .service
                .rename_account(unknown, "未知")
                .await
                .is_err());
            assert!(harness.service.set_active_account(unknown).await.is_err());
            assert!(harness
                .signing_service()
                .sign(unknown, vec![])
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
            assert_eq!(harness.secrets.envelope_count(), profile.accounts().len());
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
        });
    }

    #[test]
    fn missing_key_or_any_existing_child_blocks_append_before_new_facts() {
        block_on(async {
            for missing_key in [false, true] {
                let harness = Harness::new();
                let mnemonic = known_mnemonic();
                let profile = harness.service.import(&mnemonic, "").await.unwrap();
                let child = harness
                    .service
                    .add_accounts(&mnemonic, "", &[3], mldsa::AccountAlgorithm::default())
                    .await
                    .unwrap();
                if missing_key {
                    harness
                        .vault
                        .wallet_keys
                        .lock()
                        .unwrap()
                        .remove(&(profile.wallet_index(), profile.generation()));
                } else {
                    harness
                        .secrets
                        .remove_without_contract(child.account_by_index(3).unwrap().secret_ref());
                }
                let before = harness.profiles.snapshot();
                let count = harness.secrets.envelope_count();
                assert!(harness.service.usable_profile().await.unwrap().is_none());
                assert!(harness
                    .service
                    .add_accounts(&mnemonic, "", &[4], mldsa::AccountAlgorithm::default())
                    .await
                    .is_err());
                assert_eq!(harness.profiles.snapshot(), before);
                assert_eq!(harness.secrets.envelope_count(), count);
            }
        });
    }

    #[test]
    fn mismatched_child_ciphertext_is_not_usable_and_cannot_sign() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            harness
                .secrets
                .insert_envelope(profile.accounts()[0].secret_ref());
            let before = harness.profiles.snapshot();
            assert!(harness.service.usable_profile().await.unwrap().is_none());
            assert_contract_code(
                harness
                    .signing_service()
                    .sign(profile.master_account_id(), b"public test message".to_vec())
                    .await
                    .unwrap_err(),
                ContractErrorCode::Integrity,
            );
            assert_eq!(harness.profiles.snapshot(), before);
        });
    }

    #[test]
    fn independent_signing_rechecks_device_security_before_opening_a_secret() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            for (availability, code) in [
                (
                    VaultAvailability::NoStrongUserAuthentication,
                    ContractErrorCode::AuthenticationRequired,
                ),
                (
                    VaultAvailability::Unsupported,
                    ContractErrorCode::Unsupported,
                ),
                (
                    VaultAvailability::Unavailable,
                    ContractErrorCode::Unavailable,
                ),
            ] {
                *harness.vault.availability.lock().unwrap() = availability;
                let before = harness.profiles.snapshot();
                assert_contract_code(
                    harness
                        .signing_service()
                        .sign(profile.master_account_id(), Vec::new())
                        .await
                        .expect_err("设备保护不可用时独立签名必须拒绝"),
                    code,
                );
                assert_eq!(harness.profiles.snapshot(), before);
            }
        });
    }

    #[test]
    fn create_converges_when_profile_and_ciphertext_cas_throw_after_writing() {
        block_on(async {
            let harness = Harness::new();
            harness.profiles.fail_next_after_write();
            harness.secrets.fail_next_after_write();

            let prepared = harness
                .service
                .prepare_create(WalletWordCount::Words12, Zeroizing::new(String::new()))
                .await
                .expect("准备创建");
            let profile = harness
                .service
                .commit_create_after_backup(prepared)
                .await
                .expect("写后抛错必须通过完整回读收敛");
            assert_eq!(
                harness.service.profile().await.unwrap(),
                Some(profile.clone())
            );
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(profile.clone())
            );
            assert_eq!(harness.secrets.envelope_count(), profile.accounts().len());
        });
    }

    #[test]
    fn incomplete_create_never_exposes_the_uncommitted_target_profile() {
        block_on(async {
            let harness = Harness::new();
            let (profile, _mnemonic) =
                create_confirmed(&harness.service, WalletWordCount::Words12, "").await;
            let plan = WalletProvisioningPlan::try_new(
                [0x77; 16],
                profile.wallet_index(),
                profile.generation(),
                None,
                profile
                    .accounts()
                    .iter()
                    .map(|account| account.secret_ref())
                    .collect(),
                true,
            )
            .unwrap();
            let current = harness.profiles.snapshot();
            *harness.profiles.state.lock().unwrap() = WalletState::try_from_parts(
                current.revision() + 1,
                Some(profile.clone()),
                Some(plan),
                None,
                Vec::new(),
            )
            .unwrap();

            assert_eq!(harness.service.profile().await.unwrap(), None);
            let visible = harness.service.state().await.unwrap();
            assert!(visible.profile().is_none());
            assert!(visible.ordered_account_ids().is_empty());
            assert_eq!(
                visible.initialization_state(),
                crate::wallet::WalletInitializationState::Recovering
            );
            assert!(!visible.cleanup_pending());
            assert_eq!(harness.service.usable_profile().await.unwrap(), None);
            assert_contract_code(
                harness
                    .signing_service()
                    .sign(profile.master_account_id(), b"must stay hidden".to_vec())
                    .await
                    .expect_err("未完成 create 的目标 profile 不得进入签名路径"),
                ContractErrorCode::NotFound,
            );
        });
    }

    #[test]
    fn signed_deletion_authorizes_account_zero_but_plain_wipe_does_not_open_a_secret() {
        block_on(async {
            let signed = Harness::new();
            signed.service.import(&known_mnemonic(), "").await.unwrap();
            let before = signed.vault.open_calls.load(Ordering::SeqCst);
            signed.service.sign_and_delete_wallet().await.unwrap();
            assert_eq!(signed.vault.open_calls.load(Ordering::SeqCst), before + 1);
            assert!(signed.service.profile().await.unwrap().is_none());

            let wipe = Harness::new();
            let profile = wipe.service.import(&known_mnemonic(), "").await.unwrap();
            wipe.vault
                .wallet_keys
                .lock()
                .unwrap()
                .remove(&(profile.wallet_index(), profile.generation()));
            let before = wipe.profiles.snapshot();
            assert_contract_code(
                wipe.service.sign_and_delete_wallet().await.unwrap_err(),
                ContractErrorCode::KeyInvalidated,
            );
            assert_eq!(wipe.profiles.snapshot(), before);
            assert_eq!(wipe.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
            let cold = AccountId32::from_bytes([0x77; 32]);
            wipe.service
                .import_cold_account(cold, "离线账户")
                .await
                .unwrap();
            let opens = wipe.vault.open_calls.load(Ordering::SeqCst);
            let receipt = wipe.service.wipe_wallets(Ok(())).await.unwrap();
            assert_eq!(receipt.removed_accounts().len(), profile.accounts().len() + 1);
            assert!(receipt.removed_accounts().contains(&cold));
            assert!(receipt
                .removed_accounts()
                .contains(&profile.master_account_id()));
            assert!(receipt.ordered_account_ids().is_empty());
            assert!(!receipt.cleanup_pending());
            assert!(wipe
                .service
                .wipe_wallets(Ok(()))
                .await
                .unwrap()
                .removed_accounts()
                .is_empty());
            assert_eq!(wipe.vault.open_calls.load(Ordering::SeqCst), opens);
            assert!(wipe.service.profile().await.unwrap().is_none());
        });
    }

    #[test]
    fn wallet_wipe_receipt_preserves_committed_scope_when_cleanup_fails() {
        block_on(async {
            let harness = Harness::new();
            let hot = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let cold = AccountId32::from_bytes([0x72; 32]);
            harness
                .service
                .import_cold_account(cold, "离线账户")
                .await
                .unwrap();
            *harness.secrets.next_fault.lock().unwrap() = WriteFault::BeforeWrite;
            let receipt = harness.service.wipe_wallets(Ok(())).await.unwrap();
            assert!(receipt.ordered_account_ids().is_empty());
            assert_eq!(receipt.removed_accounts().len(), hot.accounts().len() + 1);
            assert!(receipt
                .removed_accounts()
                .contains(&hot.master_account_id()));
            assert!(receipt.removed_accounts().contains(&cold));
            assert!(receipt.cleanup_pending());
            let retried = harness.second_service().wipe_wallets(Ok(())).await.unwrap();
            assert!(retried.ordered_account_ids().is_empty());
            assert!(retried.removed_accounts().is_empty());
            assert!(!retried.cleanup_pending());
        });
    }

    #[test]
    fn signed_deletion_does_not_remove_a_snapshot_changed_during_authorization() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let (entered, waiting) = futures::channel::oneshot::channel();
            let (release, gate) = futures::channel::oneshot::channel();
            *harness.vault.open_entered.lock().unwrap() = Some(entered);
            *harness.vault.open_gate.lock().unwrap() = Some(gate);
            let change = async {
                waiting.await.unwrap();
                let before = harness.profiles.snapshot();
                let renamed = profile
                    .try_with_account_name(profile.master_account_id(), "合成并发改名")
                    .unwrap();
                *harness.profiles.state.lock().unwrap() = WalletState::try_from_parts(
                    before.revision() + 1,
                    Some(renamed),
                    None,
                    None,
                    Vec::new(),
                )
                .unwrap();
                release.send(()).unwrap();
            };
            let (result, ()) = join!(harness.service.sign_and_delete_wallet(), change);
            assert_contract_code(result.unwrap_err(), ContractErrorCode::Conflict);
            assert!(harness.service.profile().await.unwrap().is_some());
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
        });
    }

    #[test]
    fn headless_next_account_is_atomic_and_does_not_reuse_a_deleted_hole() {
        block_on(async {
            let harness = Harness::new();
            let mnemonic = known_mnemonic();
            let base = harness.service.import(&mnemonic, "").await.unwrap();
            let (first, second) = futures::join!(
                harness.service.add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default()),
                harness.service.add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default()),
            );
            let mut counts = [
                first.unwrap().accounts().len(),
                second.unwrap().accounts().len(),
            ];
            counts.sort();
            assert_eq!(counts, [base.accounts().len() + 1, base.accounts().len() + 2]);
            let profile = harness.service.profile().await.unwrap().unwrap();
            harness
                .service
                .delete_account(profile.account_by_index(3).unwrap().account_id())
                .await
                .unwrap();
            let profile = harness
                .service
                .add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            assert!(profile.account_by_index(3).is_none());
            assert!(profile.account_by_index(5).is_some());
            let before = harness.profiles.snapshot();
            assert!(harness
                .service
                .add_next_account(&mnemonic, "wrong!", mldsa::AccountAlgorithm::default())
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
            harness
                .service
                .add_accounts(&mnemonic, "", &[MAX_WALLET_ACCOUNT_INDEX], mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            let before = harness.profiles.snapshot();
            assert!(harness
                .service
                .add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default())
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
        });
    }

    #[test]
    fn headless_initialization_is_empty_or_ready_without_touching_hot_secrets() {
        block_on(async {
            let harness = Harness::new();
            assert_eq!(
                harness
                    .service
                    .state()
                    .await
                    .unwrap()
                    .initialization_state(),
                crate::wallet::WalletInitializationState::Empty
            );
            let before = harness.vault.open_calls.load(Ordering::SeqCst);
            harness
                .service
                .import_cold_account(AccountId32::from_bytes([0x74; 32]), "合成冷账户")
                .await
                .unwrap();
            let snapshot = harness.service.state().await.unwrap();
            assert_eq!(
                snapshot.initialization_state(),
                crate::wallet::WalletInitializationState::Ready
            );
            assert!(!snapshot.cleanup_pending());
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), before);
        });
    }

    #[test]
    fn failed_create_recovers_orphan_ciphertext_and_owned_wallet_key() {
        block_on(async {
            let harness = Harness::new();
            // 第一次 CAS 取得 provisioning 所有权；第二次 CAS 本应清除 provisioning。 / The first CAS obtained the provisioning ownership; the second CAS should have cleared the provisioning.
            // 在第二次写入前失败，验证已经写下的密文与本操作 generation 均被补偿清理。 / It failed before the second write, and the verification of the written cipertext and this operation generation were compensated and cleaned up.
            harness.profiles.fail_before_exact_call(2);
            let prepared = harness
                .service
                .prepare_create(WalletWordCount::Words12, Zeroizing::new(String::new()))
                .await
                .expect("准备创建");
            assert_contract_code(
                harness
                    .service
                    .commit_create_after_backup(prepared)
                    .await
                    .expect_err("完成事实写入失败应返回原错误"),
                ContractErrorCode::Storage,
            );

            let recovered = harness.profiles.snapshot();
            assert!(recovered.profile().is_none());
            assert!(recovered.provisioning().is_none());
            assert!(recovered.cleanup().is_none());
            assert!(recovered.cleanup_queue().is_empty());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert_eq!(harness.vault.wallet_keys.lock().unwrap().len(), 0);
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn concurrent_instances_loser_never_deletes_the_winner_wallet() {
        block_on(async {
            let harness = Harness::new();
            let other = harness.second_service();
            let import_mnemonic = known_mnemonic();
            let prepared = harness
                .service
                .prepare_create(WalletWordCount::Words12, Zeroizing::new(String::new()))
                .await
                .expect("准备创建");
            // `join!` 的轮询次序不是钱包锁所有权证据。让 create 在设备安全检查中 / "join! The polling order of ` is not evidence of the ownership of the wallet lock. Let create in the device security check
            // 显式通知已经持有进程级钱包操作锁，再放行 import 进入竞争。 / The explicit notification has held the process-level wallet operation lock, and then release the import to enter the competition.
            let (availability_entered, create_holds_gate) = futures::channel::oneshot::channel();
            let (release_create, availability_gate) = futures::channel::oneshot::channel();
            *harness.vault.availability_entered.lock().unwrap() = Some(availability_entered);
            *harness.vault.availability_gate.lock().unwrap() = Some(availability_gate);
            let release_after_create_enters = async move {
                let _ = create_holds_gate.await;
                let _ = release_create.send(());
            };
            let (create_result, import_result, ()) = join!(
                harness.service.commit_create_after_backup(prepared),
                other.import(&import_mnemonic, ""),
                release_after_create_enters,
            );

            let winner = create_result.expect("先取得全局操作所有权的 create 应成功");
            assert_contract_code(
                import_result.expect_err("另一个实例不得覆盖已成功钱包"),
                ContractErrorCode::InvalidState,
            );
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(winner.clone())
            );
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
            assert!(harness
                .vault
                .has_key(winner.wallet_index(), winner.generation()));
            assert_eq!(harness.secrets.envelope_count(), winner.accounts().len());
        });
    }

    #[test]
    fn prepared_creation_is_storage_free_until_explicit_commit() {
        block_on(async {
            let harness = Harness::new();
            let prepared = harness
                .service
                .prepare_create(
                    WalletWordCount::Words12,
                    Zeroizing::new("Aa1!待清零".to_owned()),
                )
                .await
                .expect("准备一次性创建会话");
            assert!(!prepared.with_mnemonic(|words| words.is_empty()));
            assert_eq!(harness.profiles.snapshot(), WalletState::empty());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert!(harness.vault.wallet_keys.lock().unwrap().is_empty());

            drop(prepared);
            assert_eq!(harness.profiles.snapshot(), WalletState::empty());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert!(harness.vault.wallet_keys.lock().unwrap().is_empty());

            let (profile, _backup) =
                create_confirmed(&harness.service, WalletWordCount::Words12, "").await;
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(profile)
            );
        });
    }

    #[test]
    fn add_accounts_write_after_errors_preserve_active_and_every_added_account() {
        block_on(async {
            let harness = Harness::new();
            let mnemonic = known_mnemonic();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            let first = harness
                .service
                .add_accounts(&mnemonic, "", &[3], mldsa::AccountAlgorithm::default())
                .await
                .unwrap()
                .account_by_index(3)
                .unwrap()
                .clone();
            harness
                .service
                .set_active_account(first.account_id())
                .await
                .unwrap();

            harness.profiles.fail_next_after_write();
            harness.secrets.fail_next_after_write();
            // 追加返回完整profile；原账户与新增账户必须同时保留。 / Add and return the full profile; the original account and the new account must be kept at the same time.
            let added = harness
                .service
                .add_accounts(&mnemonic, "", &[5, 4], mldsa::AccountAlgorithm::default())
                .await
                .expect("profile/首个密文写后异常均应收敛");
            let expected_indices = profile
                .accounts()
                .iter()
                .map(|account| account.index())
                .chain([3, 4, 5])
                .collect::<Vec<_>>();
            assert_eq!(
                added
                    .accounts()
                    .iter()
                    .map(|account| account.index())
                    .collect::<Vec<_>>(),
                expected_indices
            );

            let current = harness.service.profile().await.unwrap().unwrap();
            assert_eq!(current.master_account_id(), profile.master_account_id());
            assert_eq!(current.active_account_id(), first.account_id());
            assert_eq!(
                current
                    .accounts()
                    .iter()
                    .map(|account| account.index())
                    .collect::<Vec<_>>(),
                expected_indices
            );
            assert!(current
                .accounts()
                .iter()
                .all(|account| harness.secrets.has_envelope(account.secret_ref())));
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(current)
            );
        });
    }

    #[test]
    fn child_anchor_and_whole_wallet_deletion_honor_exact_ownership() {
        block_on(async {
            let harness = Harness::new();
            let mnemonic = known_mnemonic();
            let base = harness.service.import(&mnemonic, "").await.unwrap();
            let added = harness
                .service
                .add_accounts(&mnemonic, "", &[3, 4], mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            let child_one = added.account_by_index(3).unwrap().clone();
            let child_two = added.account_by_index(4).unwrap().clone();
            harness
                .service
                .set_active_account(child_one.account_id())
                .await
                .unwrap();

            harness
                .service
                .delete_account(child_one.account_id())
                .await
                .expect("删除 active 子账户");
            let after_child = harness.service.profile().await.unwrap().unwrap();
            assert_eq!(after_child.active_account_id(), base.master_account_id());
            assert!(after_child.account_by_id(child_one.account_id()).is_none());
            assert!(!harness.secrets.has_envelope(child_one.secret_ref()));
            assert!(harness
                .vault
                .has_key(base.wallet_index(), base.generation()));

            assert_contract_code(
                harness
                    .service
                    .delete_account(base.master_account_id())
                    .await
                    .expect_err("仍有子账户时锚点不得单独删除"),
                ContractErrorCode::InvalidState,
            );
            harness
                .service
                .delete_account(child_two.account_id())
                .await
                .unwrap();
            // 删除追加的子账户后，初始化账户仍完整保留。 / After deleting the additional sub-account, the initial account will still be kept intact.
            let remaining = harness.service.profile().await.unwrap().unwrap();
            assert_eq!(remaining.accounts(), base.accounts());
            for account in remaining
                .accounts()
                .iter()
                .filter(|account| account.index() == 0)
            {
                assert_contract_code(
                    harness
                        .service
                        .delete_account(account.account_id())
                        .await
                        .expect_err("仍有其他账户时不得单独删除锚点"),
                    ContractErrorCode::InvalidState,
                );
            }
            assert_eq!(harness.service.profile().await.unwrap().unwrap(), remaining);
            assert_eq!(harness.secrets.envelope_count(), base.accounts().len());
            harness.service.wipe_wallets(Ok(())).await.unwrap();
            assert!(harness.service.profile().await.unwrap().is_none());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert!(!harness
                .vault
                .has_key(base.wallet_index(), base.generation()));

            // 同一设备可建立新生命周期，显式 delete_wallet 也必须清除全部物理目标。 / The same device can establish a new lifecycle, and the explicit delete_wallet must also clear all physical targets.
            let replacement = harness.service.import(&mnemonic, "").await.unwrap();
            harness.service.wipe_wallets(Ok(())).await.unwrap();
            assert!(harness.service.profile().await.unwrap().is_none());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert!(!harness
                .vault
                .has_key(replacement.wallet_index(), replacement.generation()));
        });
    }

    #[test]
    fn sole_anchor_deletion_removes_the_whole_wallet() {
        block_on(async {
            let harness = Harness::new();
            let imported = harness.service.import(&known_mnemonic(), "").await.unwrap();
            // 以真实导入身份和密文构成单账户持久化夹具，不改变正式派生规则。 / The real import identity and secret text constitute single-account persistent fixtures without changing the formal derived rules.
            let anchor = imported
                .account_by_id(imported.master_account_id())
                .unwrap()
                .clone();
            for account in imported.accounts() {
                if account.account_id() != anchor.account_id() {
                    harness
                        .secrets
                        .remove_without_contract(account.secret_ref());
                }
            }
            let profile = crate::wallet::model::WalletProfile::try_new(
                imported.wallet_index(),
                imported.generation(),
                imported.master_account_id(),
                imported.origin(),
                imported.created_at_millis(),
                imported.master_account_id(),
                vec![anchor.clone()],
            )
            .unwrap();
            let before = harness.profiles.snapshot();
            *harness.profiles.state.lock().unwrap() = WalletState::try_from_parts(
                before.revision() + 1,
                Some(profile.clone()),
                None,
                None,
                Vec::new(),
            )
            .unwrap();
            assert_eq!(
                harness.service.usable_profile().await.unwrap(),
                Some(profile.clone())
            );
            assert_eq!(harness.secrets.envelope_count(), 1);
            harness
                .service
                .delete_account(anchor.account_id())
                .await
                .expect("唯一账户0通过原入口删除整钱包");
            assert!(harness.service.profile().await.unwrap().is_none());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert!(!harness
                .vault
                .has_key(profile.wallet_index(), profile.generation()));
        });
    }

    #[test]
    fn deleted_generation_and_secret_ref_reject_every_late_writer() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness
                .service
                .import(&known_mnemonic(), "")
                .await
                .expect("建立待删除钱包");
            let secret_ref = profile.accounts()[0].secret_ref();

            harness
                .service
                .wipe_wallets(Ok(()))
                .await
                .expect("删除钱包");
            let tombstone = harness.secrets.load(secret_ref).await.unwrap();
            assert!(tombstone.is_tombstone());

            let vault_error = harness
                .vault
                .seal(
                    [0xE1; 16],
                    secret_ref,
                    SecretBuffer::try_new(vec![0xA5; 32]).unwrap(),
                )
                .await
                .expect_err("退休 generation 不得由迟到 seal 复活硬件密钥");
            assert_eq!(vault_error.code(), ContractErrorCode::KeyInvalidated);

            let blob_error = harness
                .secrets
                .compare_and_swap(
                    secret_ref,
                    tombstone.revision(),
                    EncryptedSecretBlobState::Sealed {
                        provisioning_operation_id: [0xE1; 16],
                        envelope: test_envelope(secret_ref),
                    },
                )
                .await
                .expect_err("永久墓碑不得由迟到密文写入覆盖");
            assert_eq!(blob_error.code(), ContractErrorCode::Conflict);
            assert!(harness
                .secrets
                .load(secret_ref)
                .await
                .unwrap()
                .is_tombstone());
        });
    }

    #[test]
    fn reconcile_drains_queued_cleanup_before_the_active_cleanup() {
        block_on(async {
            let harness = Harness::new();
            let active_generation = VaultGeneration::from_bytes([0x11; 16]);
            let queued_generation = VaultGeneration::from_bytes([0x22; 16]);
            let active_ref = SecretRef::account_mini_secret(
                0,
                active_generation,
                SecretOwner::from_bytes([0x31; 16]),
                AccountId32::from_bytes([0x41; 32]),
            );
            let queued_ref = SecretRef::account_mini_secret(
                0,
                queued_generation,
                SecretOwner::from_bytes([0x32; 16]),
                AccountId32::from_bytes([0x42; 32]),
            );
            let active =
                WalletCleanupPlan::try_new([0x51; 16], 0, active_generation, vec![active_ref], true)
                    .unwrap();
            let queued =
                WalletCleanupPlan::try_new([0x52; 16], 0, queued_generation, vec![queued_ref], true)
                    .unwrap();
            harness.secrets.insert_envelope(active_ref);
            harness.secrets.insert_envelope(queued_ref);
            harness
                .vault
                .wallet_keys
                .lock()
                .unwrap()
                .extend([(0, active_generation), (0, queued_generation)]);
            *harness.profiles.state.lock().unwrap() =
                WalletState::try_from_parts(1, None, None, Some(active), vec![queued]).unwrap();

            harness.service.reconcile_cleanup().await.unwrap();
            assert_eq!(
                *harness.secrets.deletion_order.lock().unwrap(),
                vec![queued_ref, active_ref]
            );
            let state = harness.profiles.snapshot();
            assert!(state.cleanup().is_none());
            assert!(state.cleanup_queue().is_empty());
            assert_eq!(harness.secrets.envelope_count(), 0);
            assert!(harness.vault.wallet_keys.lock().unwrap().is_empty());
        });
    }

    fn known_mnemonic() -> SecretBuffer {
        SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap()
    }

    async fn create_confirmed(
        service: &WalletService,
        word_count: WalletWordCount,
        password: &str,
    ) -> (crate::wallet::model::WalletProfile, SecretBuffer) {
        let prepared = service
            .prepare_create(word_count, Zeroizing::new(password.to_owned()))
            .await
            .expect("准备创建钱包");
        // 测试副本模拟用户已完成的离线备份；生产绑定必须用受控一次性展示句柄。 / The test copy simulates the offline backup completed by the user; the production binding must be displayed with a controlled one-time handle.
        let backup = prepared.with_mnemonic(|words| SecretBuffer::try_new(words.to_vec()).unwrap());
        let profile = service
            .commit_create_after_backup(prepared)
            .await
            .expect("确认备份后提交钱包");
        (profile, backup)
    }

    fn assert_contract_code(error: EngineError, expected: ContractErrorCode) {
        match error {
            EngineError::Contract(contract) => assert_eq!(contract.code(), expected, "{contract:?}"),
            other => panic!("期望 typed contract error，实际为 {other:?}"),
        }
    }

    fn storage_error(message: &str) -> ContractError {
        ContractError::new(ContractErrorCode::Storage, message)
    }

    fn conflict_error(message: &str) -> ContractError {
        ContractError::new(ContractErrorCode::Conflict, message)
    }

    fn secret_ref_digest(secret_ref: SecretRef) -> [u8; 32] {
        let mut digest = [0_u8; 32];
        digest[..16].copy_from_slice(secret_ref.generation().as_bytes());
        digest[16..].copy_from_slice(secret_ref.owner().as_bytes());
        for (target, account) in digest.iter_mut().zip(secret_ref.account_id().as_bytes()) {
            *target ^= account;
        }
        digest[0] ^= secret_ref.wallet_index() as u8;
        digest
    }

    fn test_envelope(secret_ref: SecretRef) -> EncryptedSecretEnvelope {
        EncryptedSecretEnvelope::try_new(
            1,
            Hash32Bytes::from_bytes(secret_ref_digest(secret_ref)),
            vec![0xAA; 32],
        )
        .unwrap()
    }

    fn decode_fixed_hex<const N: usize>(encoded: &str) -> [u8; N] {
        assert_eq!(encoded.len(), N * 2);
        let mut output = [0_u8; N];
        for (index, byte) in output.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&encoded[index * 2..index * 2 + 2], 16).unwrap();
        }
        output
    }

    #[cfg(feature = "wallet")]
    #[test]
    fn private_key_view_requires_confirmation_and_holds_wallet_until_ui_and_notification_finish() {
        use crate::capability::Modules;
        block_on(async {
            let harness = Harness::new();
            harness.entropy.0.store(160, Ordering::SeqCst);
            let mnemonic = SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let view = engine
                .internal_private_key_view(profile.master_account_id(), None)
                .unwrap();
            let before_auth = harness.vault.open_calls.load(Ordering::SeqCst);
            assert!(view.reserve_work().unwrap());
            view.run_work(|_| panic!("准备阶段不得调用显示"))
                .await
                .unwrap();
            view.release_work().unwrap();
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), before_auth);
            assert_eq!(view.take_notification().unwrap(), Some(Ok(())));
            assert!(view.take_completion().unwrap().is_none());
            view.finish_notification().unwrap();
            assert!(view.take_notification().unwrap().is_none());
            assert!(view.take_completion().unwrap().is_none());
            assert!(engine.dispose().is_err());
            assert!(harness.second_service().wipe_wallets(Ok(())).await.is_err());
            assert!(harness
                .service
                .rename_account(profile.master_account_id(), "禁止变更")
                .await
                .is_err());
            let revision = harness.profiles.snapshot().revision();
            view.confirm().unwrap();
            assert!(view.confirm().is_err(), "用户确认只允许一次");
            assert!(view.reserve_work().unwrap());
            let displayed = AtomicUsize::new(0);
            view.run_work(|bytes| {
                assert_eq!(bytes.len(), 32);
                displayed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .await
            .unwrap();
            view.release_work().unwrap();
            assert_eq!(displayed.load(Ordering::SeqCst), 1);
            assert_eq!(
                harness.profiles.snapshot().revision(),
                revision,
                "查看不持久写入"
            );
            assert_eq!(view.take_notification().unwrap(), Some(Ok(())));
            view.finish().unwrap();
            assert!(
                view.take_completion().unwrap().is_none(),
                "settled 自身仍未返回"
            );
            view.finish_notification().unwrap();
            assert_eq!(view.take_completion().unwrap(), Some(Ok(())));
            assert!(view.take_completion().unwrap().is_none());
            assert!(view.take_notification().unwrap().is_none());
            assert!(!view.reserve_work().unwrap());
            harness.service.wipe_wallets(Ok(())).await.unwrap();
            engine.dispose().unwrap();
        });
    }

    #[cfg(feature = "wallet")]
    #[test]
    fn private_key_view_cancel_and_finish_do_not_drop_pending_authentication_or_allow_late_display() {
        use crate::capability::Modules;
        block_on(async {
            let harness = Harness::new();
            harness.entropy.0.store(176, Ordering::SeqCst);
            let mnemonic = SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let view = engine
                .internal_private_key_view(profile.master_account_id(), None)
                .unwrap();
            view.confirm().unwrap(); // open 准备尚未完成时原生确认可以先排队。 / When the open preparation is not completed, the native confirmation can be queued up first.
            assert!(view.reserve_work().unwrap());
            let (release, gate) = futures::channel::oneshot::channel();
            *harness.vault.open_gate.lock().unwrap() = Some(gate);
            let before_completed = harness.vault.open_completed.load(Ordering::SeqCst);
            let (entered, entered_rx) = futures::channel::oneshot::channel();
            *harness.vault.open_entered.lock().unwrap() = Some(entered);
            let displayed = AtomicUsize::new(0);
            let work = Box::pin(view.run_work(|_| {
                displayed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }));
            let work = match futures::future::select(work, entered_rx).await {
                futures::future::Either::Right((Ok(()), work)) => work,
                _ => panic!("必须先真实进入授权等待"),
            };
            view.cancel().unwrap();
            assert_eq!(
                view.take_notification().unwrap(),
                Some(Err(EngineError::Cancelled))
            );
            view.finish().unwrap();
            view.finish_notification().unwrap();
            assert!(
                view.take_completion().unwrap().is_none(),
                "取消不能丢弃实际授权 future"
            );
            assert_eq!(
                harness.vault.open_completed.load(Ordering::SeqCst),
                before_completed
            );
            assert!(harness.service.wipe_wallets(Ok(())).await.is_err());
            assert!(engine.dispose().is_err());
            release.send(()).unwrap();
            work.await.unwrap();
            view.release_work().unwrap();
            assert_eq!(displayed.load(Ordering::SeqCst), 0);
            assert_eq!(
                harness.vault.open_completed.load(Ordering::SeqCst),
                before_completed + 1
            );
            assert_eq!(
                view.take_completion().unwrap(),
                Some(Err(EngineError::Cancelled))
            );
            assert!(view.take_notification().unwrap().is_none());
            harness.service.wipe_wallets(Ok(())).await.unwrap();
            engine.dispose().unwrap();
        });
    }

    #[cfg(feature = "wallet")]
    #[test]
    fn private_key_view_cancel_before_work_never_loads_a_secret_and_missing_account_settles_once() {
        use crate::capability::Modules;
        block_on(async {
            let harness = Harness::new();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let missing = AccountId32::from_bytes([0; 32]);
            let view = engine.internal_private_key_view(missing, None).unwrap();
            view.cancel().unwrap();
            assert!(!view.reserve_work().unwrap());
            assert_eq!(
                view.take_notification().unwrap(),
                Some(Err(EngineError::Cancelled))
            );
            view.finish_notification().unwrap();
            view.finish().unwrap();
            assert_eq!(
                view.take_completion().unwrap(),
                Some(Err(EngineError::Cancelled))
            );
            let view = engine.internal_private_key_view(missing, None).unwrap();
            assert!(view.reserve_work().unwrap());
            let failure = view
                .run_work(|_| panic!("缺账户不得显示"))
                .await
                .unwrap_err();
            view.fail(failure).unwrap();
            let error = view.take_notification().unwrap().unwrap().unwrap_err();
            assert_contract_code(error, ContractErrorCode::NotFound);
            view.release_work().unwrap();
            view.finish().unwrap();
            assert!(view.take_completion().unwrap().is_none());
            view.finish_notification().unwrap();
            assert!(view.take_completion().unwrap().unwrap().is_err());
            assert_eq!(harness.vault.open_calls.load(Ordering::SeqCst), 0);
            assert_eq!(harness.profiles.cas_calls.load(Ordering::SeqCst), 0);
            assert!(harness
                .engine(Modules::try_new(Modules::SIGNING).unwrap())
                .internal_private_key_view(missing, None)
                .is_err());
        });
    }

    #[cfg(feature = "wallet")]
    #[test]
    fn private_key_view_rechecks_generation_after_pending_authorization() {
        use crate::capability::Modules;
        block_on(async {
            let harness = Harness::new();
            harness.entropy.0.store(192, Ordering::SeqCst);
            let replacement = Harness::new();
            replacement.entropy.0.store(208, Ordering::SeqCst);
            let mnemonic = SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            replacement.service.import(&mnemonic, "").await.unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let view = engine
                .internal_private_key_view(profile.master_account_id(), None)
                .unwrap();
            view.confirm().unwrap();
            assert!(view.reserve_work().unwrap());
            let (release, gate) = futures::channel::oneshot::channel();
            *harness.vault.open_gate.lock().unwrap() = Some(gate);
            let (entered, entered_rx) = futures::channel::oneshot::channel();
            *harness.vault.open_entered.lock().unwrap() = Some(entered);
            let work = Box::pin(view.run_work(|_| panic!("换代账户不得显示")));
            // Pending 也可能是钱包门竞争；必须等明确的 vault.open 进入信号后才能模拟换代。 / Pending may also be a wallet door competition; you must wait for a clear vault.open to enter the signal before you can simulate the generation replacement.
            let work = match futures::future::select(work, entered_rx).await {
                futures::future::Either::Right((Ok(()), work)) => work,
                _ => panic!("必须先真实进入授权等待"),
            };
            // 模拟外部持久层被置换，不绕过 SDK 变更门制造成功路径。 / Simulate the replacement of the external persistent layer without bypassing the success path of the SDK change door.
            *harness.profiles.state.lock().unwrap() = replacement.profiles.snapshot();
            release.send(()).unwrap();
            work.await.unwrap();
            view.release_work().unwrap();
            let failure = view.take_notification().unwrap().unwrap().unwrap_err();
            assert_contract_code(failure, ContractErrorCode::Conflict);
            view.finish_notification().unwrap();
            view.finish().unwrap();
            assert!(view.take_completion().unwrap().unwrap().is_err());
            engine.dispose().unwrap();
        });
    }

    #[cfg(feature = "wallet")]
    #[test]
    fn private_key_view_rejects_missing_ciphertext_invalidated_key_and_wrong_account_public_key() {
        use crate::capability::Modules;
        block_on(async {
            let harness = Harness::new();
            harness.entropy.0.store(224, Ordering::SeqCst);
            let mnemonic = SecretBuffer::try_new(KNOWN_MNEMONIC.as_bytes().to_vec()).unwrap();
            let profile = harness.service.import(&mnemonic, "").await.unwrap();
            let child = harness
                .service
                .add_accounts(&mnemonic, "", &[3], mldsa::AccountAlgorithm::default())
                .await
                .unwrap()
                .account_by_index(3)
                .unwrap()
                .clone();
            let master = profile.account_by_id(profile.master_account_id()).unwrap();
            let master_ref = master.secret_ref();
            let original = harness.secrets.entries.lock().unwrap()[&master_ref].clone();
            let child_envelope = harness.secrets.entries.lock().unwrap()[&child.secret_ref()]
                .envelope()
                .cloned()
                .unwrap();
            let engine = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            for expected in [
                ContractErrorCode::AuthenticationRequired,
                ContractErrorCode::KeyInvalidated,
                ContractErrorCode::Integrity,
            ] {
                harness
                    .secrets
                    .entries
                    .lock()
                    .unwrap()
                    .insert(master_ref, original.clone());
                harness
                    .vault
                    .wallet_keys
                    .lock()
                    .unwrap()
                    .insert((master_ref.wallet_index(), master_ref.generation()));
                match expected {
                    ContractErrorCode::AuthenticationRequired => {
                        harness.secrets.remove_without_contract(master_ref)
                    }
                    ContractErrorCode::KeyInvalidated => {
                        harness.vault.wallet_keys.lock().unwrap().clear();
                    }
                    ContractErrorCode::Integrity => {
                        // 仅复用已有公开向量派生的另一个 child；不输出或断言秘密内容。 / Only reuse another child derived from public vectors; do not output or assertions secret content.
                        let envelope = EncryptedSecretEnvelope::try_new(
                            1,
                            Hash32Bytes::from_bytes(secret_ref_digest(master_ref)),
                            child_envelope.ciphertext().to_vec(),
                        )
                        .unwrap();
                        let swapped = EncryptedSecretBlobSnapshot::empty()
                            .try_advance(EncryptedSecretBlobState::Sealed {
                                provisioning_operation_id: [0x61; 16],
                                envelope,
                            })
                            .unwrap();
                        harness
                            .secrets
                            .entries
                            .lock()
                            .unwrap()
                            .insert(master_ref, swapped);
                    }
                    _ => unreachable!(),
                }
                let view = engine
                    .internal_private_key_view(master.account_id(), None)
                    .unwrap();
                view.confirm().unwrap();
                assert!(view.reserve_work().unwrap());
                view.run_work(|_| panic!("无效设备秘密不得进入显示"))
                    .await
                    .unwrap();
                view.release_work().unwrap();
                assert_contract_code(
                    view.take_notification().unwrap().unwrap().unwrap_err(),
                    expected,
                );
                view.finish_notification().unwrap();
                view.finish().unwrap();
                assert!(view.take_completion().unwrap().unwrap().is_err());
            }
            engine.dispose().unwrap();
        });
    }

    #[cfg(all(feature = "wallet", feature = "signing"))]
    #[test]
    fn wallet_and_signing_modules_are_independent_without_a_chain_or_history() {
        use {crate::capability::CapabilityName, crate::capability::Modules, crate::sign::Sr25519PublicKey};
        block_on(async {
            let harness = Harness::new();
            let wallet = harness.engine(Modules::try_new(Modules::WALLET).unwrap());
            let prepared = wallet
                .prepare_wallet_creation(WalletWordCount::Words12, Zeroizing::new(String::new()))
                .await
                .expect("钱包独立创建不需要公开签名模块");
            let profile = wallet
                .commit_wallet_creation_after_backup(prepared)
                .await
                .expect("钱包独立备份提交");
            assert!(wallet.begin_provider_start().is_err(), "不能伪造轻节点启动");
            assert!(wallet.start_chain_monitor().await.is_err());
            let account_id = profile.master_account_id();
            assert!(wallet
                .sign_wallet_payload(account_id, b"module boundary".to_vec())
                .await
                .is_err());
            assert!(wallet
                .capabilities()
                .unwrap()
                .unwrap()
                .status(CapabilityName::WalletProfile)
                .unwrap()
                .is_ready());
            assert!(!wallet
                .capabilities()
                .unwrap()
                .unwrap()
                .status(CapabilityName::LocalSigning)
                .unwrap()
                .enabled());

            let signing = harness.engine(Modules::try_new(Modules::SIGNING).unwrap());
            assert!(
                signing.wallet_profile().await.is_err(),
                "签名不开放钱包管理"
            );
            assert!(
                signing
                    .capabilities()
                    .unwrap()
                    .unwrap()
                    .status(CapabilityName::LocalSigning)
                    .unwrap()
                    .is_ready(),
                "钱包管理关闭不应关闭独立签名"
            );
            let message = b"module boundary".to_vec();
            let signature = signing
                .sign_wallet_payload(account_id, message.clone())
                .await
                .expect("签名模块读取已有安全账户");
            assert!(crate::sign::verify(
                Sr25519PublicKey::from_bytes(*account_id.as_bytes()),
                message,
                signature,
            )
            .unwrap());
            let before = harness.profiles.snapshot();
            assert!(
                signing
                    .sign_wallet_payload(AccountId32::from_bytes([0x98; 32]), Vec::new(),)
                    .await
                    .is_err(),
                "独立签名不得伪造账户归属"
            );
            assert_eq!(harness.profiles.snapshot(), before);

            wallet
                .delete_wallet()
                .await
                .expect("本地删除不需要历史监控");
            assert!(signing
                .sign_wallet_payload(account_id, Vec::new())
                .await
                .is_err());
            signing.dispose().unwrap();
            assert!(
                !signing
                    .capabilities()
                    .unwrap()
                    .unwrap()
                    .status(CapabilityName::LocalSigning)
                    .unwrap()
                    .is_ready(),
                "关闭后本地签名也必须失效"
            );
        });
    }

    #[test]
    fn append_reuses_original_key_for_next_and_explicit_accounts() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let generation = profile.generation();
            let original = harness
                .secrets
                .load(profile.accounts()[0].secret_ref())
                .await
                .unwrap();
            assert_eq!(harness.vault.ensure_calls.load(Ordering::SeqCst), 1);
            let first = harness
                .service
                .add_next_account(&known_mnemonic(), "", mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            let final_profile = harness
                .service
                .add_accounts(&known_mnemonic(), "", &[5, 9], mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            assert_eq!(first.generation(), generation);
            assert_eq!(final_profile.generation(), generation);
            assert_eq!(final_profile.accounts().len(), profile.accounts().len() + 3);
            assert_eq!(
                harness.vault.ensure_calls.load(Ordering::SeqCst),
                1,
                "追加不能重新初始化钱包钥"
            );
            assert_eq!(
                harness
                    .secrets
                    .load(profile.accounts()[0].secret_ref())
                    .await
                    .unwrap(),
                original
            );
            assert_eq!(harness.vault.delete_wallet_calls.load(Ordering::SeqCst), 0);
            harness
                .signing_service()
                .sign(
                    profile.master_account_id(),
                    b"synthetic-after-append".to_vec(),
                )
                .await
                .expect("原账户追加后仍可签名");
            let before = harness.profiles.snapshot();
            assert!(harness
                .service
                .add_accounts(&known_mnemonic(), "", &[5], mldsa::AccountAlgorithm::default())
                .await
                .is_err());
            assert_eq!(harness.profiles.snapshot(), before);
            assert_eq!(harness.vault.ensure_calls.load(Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn append_cannot_recreate_a_missing_original_wallet_key() {
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            harness
                .vault
                .wallet_keys
                .lock()
                .unwrap()
                .remove(&(profile.wallet_index(), profile.generation()));
            let before = harness.profiles.snapshot();
            assert_contract_code(
                harness
                    .service
                    .add_next_account(&known_mnemonic(), "", mldsa::AccountAlgorithm::default())
                    .await
                    .unwrap_err(),
                // 追加先检查原钥是否存在，缺钥在认证和封装前即被拒绝。 / Check whether the original key exists first, and the missing key will be rejected before authentication and encapsulation.
                ContractErrorCode::AuthenticationRequired,
            );
            assert_eq!(harness.profiles.snapshot(), before);
            assert_eq!(harness.vault.ensure_calls.load(Ordering::SeqCst), 1);
            assert!(!harness
                .vault
                .has_key(profile.wallet_index(), profile.generation()));
        });
    }

    /// 明确验证每次请求次数；不能只断言初始化钥次数而漏掉交互解封。 / Clearly verify the number of times per request; you can't only assertions to initialize the number of keys and miss the interaction unblocking.
    #[test]
    fn append_authenticates_once_for_next_single_and_batch_without_opening_accounts() {
        block_on(async {
            let h = Harness::new();
            let mnemonic = known_mnemonic();
            let base = h.service.import(&mnemonic, "").await.unwrap();
            let original = h
                .secrets
                .load(base.accounts()[0].secret_ref())
                .await
                .unwrap();
            let opens = h.vault.open_calls.load(Ordering::SeqCst);
            h.service.add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default()).await.unwrap();
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 1);
            h.service.add_accounts(&mnemonic, "", &[7], mldsa::AccountAlgorithm::default()).await.unwrap();
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 2);
            let profile = h
                .service
                .add_accounts(&mnemonic, "", &[1989, 12, 4], mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 3);
            assert_eq!(h.vault.open_calls.load(Ordering::SeqCst), opens);
            assert_eq!(
                h.secrets
                    .load(base.accounts()[0].secret_ref())
                    .await
                    .unwrap(),
                original
            );
            // 新账户实际可签名；验收读取不作为追加流程的一部分。 / The new account can actually be signed; acceptance reading is not part of the additional process.
            for index in [3, 7, 1989, 12, 4] {
                h.signing_service()
                    .sign(
                        profile.account_by_index(index).unwrap().account_id(),
                        b"synthetic-append".to_vec(),
                    )
                    .await
                    .unwrap();
            }
        });
    }

    #[test]
    fn invalid_append_and_cancelled_authentication_leave_no_new_facts() {
        block_on(async {
            let h = Harness::new();
            let mnemonic = known_mnemonic();
            let base = h.service.import(&mnemonic, "").await.unwrap();
            let before = h.profiles.snapshot();
            for indices in [
                &[][..],
                &[0],
                &[3, 3],
                &[MAX_WALLET_ACCOUNT_INDEX + 1],
                &[8, MAX_WALLET_ACCOUNT_INDEX + 1],
            ] {
                assert!(h
                    .service
                    .add_accounts(&mnemonic, "", indices, mldsa::AccountAlgorithm::default())
                    .await
                    .is_err());
            }
            assert!(h
                .service
                .add_accounts(&mnemonic, "wrong!", &[3], mldsa::AccountAlgorithm::default())
                .await
                .is_err());
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 0);
            *h.vault.authorize_error.lock().unwrap() = Some(ContractErrorCode::AuthenticationCancelled);
            assert_contract_code(
                h.service
                    .add_accounts(&mnemonic, "", &[3, 4], mldsa::AccountAlgorithm::default())
                    .await
                    .unwrap_err(),
                ContractErrorCode::AuthenticationCancelled,
            );
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 1);
            assert_eq!(h.profiles.snapshot(), before);
            assert_eq!(h.secrets.envelope_count(), base.accounts().len());
        });
    }

    #[test]
    fn append_rejects_late_authorization_after_cancellation_or_state_replacement() {
        block_on(async {
            for replace in [false, true] {
                let h = Harness::new();
                let mnemonic = known_mnemonic();
                let base = h.service.import(&mnemonic, "").await.unwrap();
                let before = h.profiles.snapshot();
                let cancelled = Arc::new(AtomicBool::new(false));
                let service = WalletService::new(crate::chain::assets::network("CN").unwrap().config,
                    h.vault.clone(),
                    h.profiles.clone(),
                    h.secrets.clone(),
                    h.entropy.clone(),
                    h.clock.clone(),
                )
                .with_add_cancellation(cancelled.clone());
                let (send, gate) = futures::channel::oneshot::channel();
                let (entered, waiting) = futures::channel::oneshot::channel();
                *h.vault.authorize_gate.lock().unwrap() = Some(gate);
                *h.vault.authorize_entered.lock().unwrap() = Some(entered);
                let work = Box::pin(service.add_accounts(&mnemonic, "", &[3, 4], mldsa::AccountAlgorithm::default()));
                let work = match futures::future::select(work, waiting).await {
                    futures::future::Either::Right((Ok(()), work)) => work,
                    _ => panic!("必须进入追加认证"),
                };
                if replace {
                    *h.profiles.state.lock().unwrap() = WalletState::empty();
                } else {
                    cancelled.store(true, Ordering::Release);
                }
                send.send(()).unwrap();
                assert_contract_code(
                    work.await.unwrap_err(),
                    if replace {
                        ContractErrorCode::Conflict
                    } else {
                        ContractErrorCode::AuthenticationCancelled
                    },
                );
                assert_eq!(h.secrets.envelope_count(), base.accounts().len());
                assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 1);
                if !replace {
                    assert_eq!(h.profiles.snapshot(), before);
                }
            }
        });
    }

    #[test]
    fn append_storage_failure_rolls_back_without_another_authentication() {
        block_on(async {
            let h = Harness::new();
            let mnemonic = known_mnemonic();
            let base = h.service.import(&mnemonic, "").await.unwrap();
            *h.secrets.next_fault.lock().unwrap() = WriteFault::BeforeWrite;
            let opens = h.vault.open_calls.load(Ordering::SeqCst);
            assert!(h
                .service
                .add_accounts(&mnemonic, "", &[3, 4], mldsa::AccountAlgorithm::default())
                .await
                .is_err());
            assert_eq!(h.service.profile().await.unwrap(), Some(base.clone()));
            assert_eq!(h.secrets.envelope_count(), base.accounts().len());
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 1);
            assert_eq!(h.vault.open_calls.load(Ordering::SeqCst), opens);
            h.service
                .add_accounts(&mnemonic, "", &[3, 4], mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            assert_eq!(
                h.vault.authorize_calls.load(Ordering::SeqCst),
                2,
                "重试必须重新认证"
            );
        });
    }

    #[test]
    fn append_checks_fresh_persistent_envelope_instead_of_trusting_cas_response() {
        block_on(async {
            let h = Harness::new();
            let mnemonic = known_mnemonic();
            let base = h.service.import(&mnemonic, "").await.unwrap();
            h.secrets.corrupt_next_write.store(true, Ordering::SeqCst);
            assert!(h.service.add_accounts(&mnemonic, "", &[3], mldsa::AccountAlgorithm::default()).await.is_err());
            // 返回成功的CAS没有证明持久字节正确；损坏的新账户必须回滚。 / A successful CAS does not prove persistent bytes are correct; corrupted new accounts must be rolled back.
            assert_eq!(h.service.profile().await.unwrap(), Some(base));
            assert_eq!(h.vault.authorize_calls.load(Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn sparse_high_indices_roundtrip_sign_and_stop_sequential_append_at_upper_bound() {
        block_on(async {
            let h = Harness::new();
            let mnemonic = known_mnemonic();
            let base = h.service.import(&mnemonic, "").await.unwrap();
            let max = MAX_WALLET_ACCOUNT_INDEX;
            let profile = h
                .service
                .add_accounts(&mnemonic, "", &[max - 1, 1990, 1989], mldsa::AccountAlgorithm::default())
                .await
                .unwrap();
            assert_eq!(profile.accounts().len(), base.accounts().len() + 3);
            let profile = h.service.add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default()).await.unwrap();
            assert!(profile.account_by_index(max).is_some());
            let before = h.profiles.snapshot();
            assert!(h.service.add_next_account(&mnemonic, "", mldsa::AccountAlgorithm::default()).await.is_err());
            assert!(h.service.add_accounts(&mnemonic, "", &[max], mldsa::AccountAlgorithm::default()).await.is_err());
            assert_eq!(h.profiles.snapshot(), before);
            // 到顶只禁止max+1，仍可指定空缺；回读和签名只使用实际选择的账户。 / Only max+1 is prohibited at the top, and vacancies can still be designated; only the actual selected account is used for rereading and signing.
            h.service.add_accounts(&mnemonic, "", &[8], mldsa::AccountAlgorithm::default()).await.unwrap();
            let reloaded = h.service.profile().await.unwrap().unwrap();
            assert_eq!(reloaded.accounts().len(), base.accounts().len() + 5);
            for index in [8, 1989, 1990, max - 1, max] {
                h.signing_service()
                    .sign(
                        reloaded.account_by_index(index).unwrap().account_id(),
                        b"synthetic-upper-bound".to_vec(),
                    )
                    .await
                    .unwrap();
            }
        });
    }

    #[test]
    fn shared_mnemonic_appends_next_index_for_each_signature_algorithm() {
        use {crate::capability::Modules, crate::sign::SigningIntent, crate::sign::SigningTransform};
        block_on(async {
            let harness = Harness::new();
            let profile = harness.service.import(&known_mnemonic(), "").await.unwrap();
            let account = profile.accounts()[1].account_id();
            assert_eq!(
                hex::encode(account.as_bytes()),
                "2bf4ba2c02f8ed54231f3fa5b969f74af25c1176e031f420279e07c9dbdc9013"
            );
            let appended = harness
                .service
                .add_next_account(
                    &known_mnemonic(),
                    "",
                    mldsa::AccountAlgorithm::Mldsa65,
                )
                .await
                .unwrap();
            assert_eq!(appended.master_account_id(), profile.master_account_id());
            let quantum = appended.accounts().last().unwrap();
            assert_eq!(quantum.index(), 3);
            assert_eq!(quantum.name(), "量子账户3");
            let next = quantum.account_id();
            assert_ne!(next, account);
            let both = harness
                .service
                .add_next_account(
                    &known_mnemonic(),
                    "",
                    mldsa::AccountAlgorithm::Sr25519,
                )
                .await
                .unwrap();
            let classic = both.accounts().last().unwrap();
            assert_eq!(classic.index(), 3);
            assert_eq!(classic.name(), "经典账户3");
            assert_ne!(classic.account_id(), next);
            assert!(harness
                .service
                .add_accounts(
                    &known_mnemonic(),
                    "",
                    &[1],
                    mldsa::AccountAlgorithm::Mldsa65
                )
                .await
                .is_err());
            let engine = harness.engine(Modules::try_new(Modules::WALLET | Modules::SIGNING).unwrap());
            for id in [account, next] {
                let intent = SigningIntent::try_new(
                    id,
                    b"PQ signing regression".to_vec(),
                    SigningTransform::Raw,
                )
                .unwrap();
                let result = engine.sign_wallet_intent(intent).await.unwrap();
                assert_eq!(result.signature().to_wire().len(), 5261);
                assert!(crate::sign::verify(id, b"PQ signing regression", result.signature()).unwrap());
                assert!(!crate::sign::verify(id, b"changed", result.signature()).unwrap());
            }
            engine.dispose().unwrap();
        });
    }

    /// 使用真实Runtime metadata与官方SCALE编码构造已finalized的公开换绑证据。 / Use real Runtime metadata and official SCALE code to construct the finalized public rebinding evidence.
    /// 此处不伪造钱包签名，也不把热/冷模式变成另一条目录写路径。 / The wallet signature is not forged here, and the hot/cold mode is not changed into another directory write path.
    #[cfg(feature = "chain")]
    #[test]
    fn finalized_rebind_proof_commits_one_catalog_without_another_authorization() {
        use {crate::chain::AccountId32, crate::chain::ChainIdentity, crate::chain::ExportedChainState, crate::chain::FinalizedBlockRef, crate::chain::Hash32, crate::chain::RuntimeContext, crate::chain::RuntimeVersion, crate::chain::StateImportReceipt, crate::chain::VerifiedBlockRef, crate::chain::VerifiedChainClient, crate::transaction::ExecutionConclusion, crate::transaction::ExtrinsicWatchEvent, crate::transaction::SignedExtrinsic, crate::transaction::SubmittedExtrinsic, crate::transaction::TransactionExecutionCompleted, crate::transaction::TransactionExecutionId, crate::transaction::TransactionExecutionResolution, crate::wallet::model::WalletState, crate::ContractFuture, crate::ContractStream};
        use subxt_core::ext::scale_encode::EncodeAsType;
        use subxt_core::ext::scale_value::Value;
        use subxt_core::Metadata;
        struct Chain {
            block: FinalizedBlockRef,
            head: FinalizedBlockRef,
            metadata: Vec<u8>,
            values: HashMap<Vec<u8>, Vec<u8>>,
            wrong_runtime: bool,
        }
        fn unused<T>() -> ContractFuture<'static, T> {
            Box::pin(async { panic!("公开收尾不得广播、签名或读取其他链资源") })
        }
        impl VerifiedChainClient for Chain {
            fn identity(&self) -> ContractFuture<'_, ChainIdentity> {
                Box::pin(async { Ok(crate::chain::assets::network("CN").unwrap().config.identity().clone()) })
            }
            fn get_best_head(&self) -> ContractFuture<'_, VerifiedBlockRef> {
                unused()
            }
            fn get_finalized_head(&self) -> ContractFuture<'_, FinalizedBlockRef> {
                Box::pin(async { Ok(self.head) })
            }
            fn get_finalized_block_at(&self, number: u64) -> ContractFuture<'_, FinalizedBlockRef> {
                Box::pin(async move {
                    assert_eq!(number, self.block.number());
                    Ok(self.block)
                })
            }
            fn get_runtime_context_at(
                &self,
                block: VerifiedBlockRef,
            ) -> ContractFuture<'_, RuntimeContext> {
                assert!(block == self.block.verified() || block == self.head.verified());
                Box::pin(async move {
                    RuntimeContext::try_new(
                        if self.wrong_runtime {
                            VerifiedBlockRef::finalized(Hash32::from_bytes([8; 32]), 41)
                        } else {
                            block
                        },
                        RuntimeVersion::new(0, 0),
                        self.metadata.clone(),
                    )
                })
            }
            fn get_storage_at(
                &self,
                block: VerifiedBlockRef,
                key: Vec<u8>,
            ) -> ContractFuture<'_, Option<Vec<u8>>> {
                assert_eq!(block, self.block.verified());
                Box::pin(async move { Ok(self.values.get(&key).cloned()) })
            }
            fn get_storage_batch_at(
                &self,
                block: VerifiedBlockRef,
                keys: Vec<Vec<u8>>,
            ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>> {
                assert_eq!(block, self.head.verified());
                Box::pin(async move {
                    Ok(keys
                        .iter()
                        .map(|key| self.values.get(key).cloned())
                        .collect())
                })
            }
            fn get_block_extrinsics_at(&self, _: VerifiedBlockRef) -> ContractFuture<'_, Vec<Vec<u8>>> {
                unused()
            }
            fn submit_extrinsic(&self, _: SignedExtrinsic) -> ContractFuture<'_, SubmittedExtrinsic> {
                unused()
            }
            fn watch_extrinsic(&self, _: SignedExtrinsic) -> ContractStream<'_, ExtrinsicWatchEvent> {
                panic!("收尾不得广播")
            }
            fn export_state(&self) -> ContractFuture<'_, ExportedChainState> {
                unused()
            }
            fn import_state(&self, _: ExportedChainState) -> ContractFuture<'_, StateImportReceipt> {
                unused()
            }
        }
        fn encoded(metadata: &Metadata, entry: &str, value: Value) -> Vec<u8> {
            let pallet = if entry == "Events" {
                "System"
            } else {
                "Identity"
            };
            let ty = metadata
                .pallet_by_name(pallet)
                .unwrap()
                .storage()
                .unwrap()
                .entry_by_name(entry)
                .unwrap()
                .entry_type()
                .value_ty();
            let mut out = Vec::new();
            value
                .encode_as_type_to(ty, metadata.types(), &mut out)
                .unwrap();
            out
        }
        fn key(metadata: &Metadata, entry: &str, bytes: &[u8]) -> Vec<u8> {
            subxt_core::storage::get_address_bytes(
                &subxt_core::dynamic::storage("Identity", entry, vec![Value::from_bytes(bytes)]),
                metadata,
            )
            .unwrap()
        }
        for (old_cold, new_cold, case) in [
            (false, false, "ok"),
            (false, true, "ok"),
            (true, false, "ok"),
            (true, true, "ok"),
            (true, true, "wrong_runtime"),
            (true, true, "wrong_index"),
            (true, true, "wrong_cid"),
            (true, true, "wrong_previous"),
            (true, true, "wrong_target"),
            (true, true, "historical_binding_revision"),
            (true, true, "missing_event"),
            (true, true, "bad_reverse"),
            (true, true, "bad_owner"),
            (true, true, "changed_at_newer_finalized_head"),
            (true, true, "inactive"),
            (true, true, "cancelled"),
            (true, true, "catalog_race"),
            (true, true, "write_fail"),
            (true, true, "write_after_fail"),
        ] {
            block_on(async {
                let h = Harness::new();
                let profile = h.service.import(&known_mnemonic(), "").await.unwrap();
                let hot = profile.master_account_id();
                let quantum = profile.accounts()[1].account_id();
                let cold_old = AccountId32::from_bytes([0xa1; 32]);
                let cold_new = AccountId32::from_bytes([0xb2; 32]);
                h.service
                    .import_cold_account(cold_old, "旧冷账户")
                    .await
                    .unwrap();
                h.service
                    .import_cold_account(cold_new, "新冷账户")
                    .await
                    .unwrap();
                let old = if old_cold { cold_old } else { hot };
                let target = if new_cold { cold_new } else { quantum };
                let state = h.profiles.snapshot();
                let order = std::iter::once(old)
                    .chain(
                        state
                            .ordered_account_ids()
                            .iter()
                            .copied()
                            .filter(|id| *id != old),
                    )
                    .collect();
                *h.profiles.state.lock().unwrap() = WalletState::try_from_catalog_parts(
                    state.revision(),
                    state.profile().cloned(),
                    state.cold_accounts().to_vec(),
                    order,
                    state.next_cold_wallet_index(),
                    None,
                    None,
                    Vec::new(),
                )
                .unwrap();
                let before = h.service.state().await.unwrap();
                let auth = h.vault.open_calls.load(Ordering::SeqCst);
                let fixture: serde_json::Value =
                    serde_json::from_str(crate::fixtures::FIXTURE_MLDSA_JSON).unwrap();
                let metadata_bytes = hex::decode(fixture["metadata"].as_str().unwrap()).unwrap();
                let historical = crate::chain::codec::decode_metadata_strict(&metadata_bytes).unwrap();
                let historical_identity = historical.pallet_by_index(10).unwrap().name().to_owned();
                // 历史V16原件只在内存映射现行模块名称，保留事件类型、字段和索引。 / The original of historical V16 only maps the current module name in memory, and retains the event type, field and index.
                use subxt_core::ext::codec::{Decode, Encode};
                let mut current =
                    frame_metadata::RuntimeMetadataPrefixed::decode(&mut metadata_bytes.as_slice())
                        .unwrap();
                let frame_metadata::RuntimeMetadata::V16(meta) = &mut current.1 else {
                    panic!("V16 fixture")
                };
                let pallet = meta
                    .pallets
                    .iter_mut()
                    .find(|p| p.index == 10)
                    .unwrap();
                pallet.name = "Identity".into();
                if let Some(storage) = &mut pallet.storage {
                    storage.prefix = "Identity".into();
                }
                let metadata_bytes = current.encode();
                let metadata = crate::chain::codec::decode_metadata_strict(&metadata_bytes).unwrap();
                let cid = b"CN583-CTZN2-763721825-2026";
                let event = Value::named_composite([
                    (
                        "phase",
                        Value::unnamed_variant(
                            "ApplyExtrinsic",
                            [Value::u128(if case == "wrong_index" { 2 } else { 1 })],
                        ),
                    ),
                    (
                        "event",
                        Value::unnamed_variant(
                            historical_identity.clone(),
                            [Value::named_variant(
                                "CidAccountIdRebound",
                                [
                                    (
                                        "cid_number",
                                        Value::from_bytes(if case == "wrong_cid" {
                                            b"other".as_slice()
                                        } else {
                                            cid.as_slice()
                                        }),
                                    ),
                                    (
                                        "previous_account_id",
                                        Value::from_bytes(if case == "wrong_previous" {
                                            target.as_bytes()
                                        } else {
                                            old.as_bytes()
                                        }),
                                    ),
                                    (
                                        "new_account_id",
                                        Value::from_bytes(if case == "wrong_target" {
                                            old.as_bytes()
                                        } else {
                                            target.as_bytes()
                                        }),
                                    ),
                                    (
                                        "binding_revision",
                                        Value::u128(if case == "historical_binding_revision" { 3 } else { 2 }),
                                    ),
                                ],
                            )],
                        ),
                    ),
                    ("topics", Value::unnamed_composite(Vec::<Value>::new())),
                ]);
                let mut values = HashMap::new();
                values.insert(
                    crate::chain::codec::SYSTEM_EVENTS_STORAGE_KEY.to_vec(),
                    encoded(
                        &metadata,
                        "Events",
                        Value::unnamed_composite(if case == "missing_event" {
                            vec![]
                        } else {
                            vec![event]
                        }),
                    ),
                );
                values.insert(
                    key(&metadata, "AccountIdByCid", cid),
                    encoded(
                        &metadata,
                        "AccountIdByCid",
                        Value::from_bytes(if matches!(case, "bad_owner" | "changed_at_newer_finalized_head") {
                            old.as_bytes()
                        } else {
                            target.as_bytes()
                        }),
                    ),
                );
                values.insert(
                    key(&metadata, "CidByAccountId", target.as_bytes()),
                    encoded(
                        &metadata,
                        "CidByAccountId",
                        Value::from_bytes(if case == "bad_reverse" {
                            b"other".as_slice()
                        } else {
                            cid.as_slice()
                        }),
                    ),
                );
                values.insert(
                    key(&metadata, "CidRegistry", cid),
                    encoded(
                        &metadata,
                        "CidRegistry",
                        Value::named_composite([
                            ("registrar_cid_number", Value::from_bytes(b"SELF")),
                            ("commitment", Value::from_bytes([0u8; 32])),
                            ("residence_province_code", Value::from_bytes([])),
                            ("residence_city_code", Value::from_bytes([])),
                            (
                                "status",
                                Value::unnamed_variant(
                                    if case == "inactive" {
                                        "Revoked"
                                    } else {
                                        "Active"
                                    },
                                    Vec::<Value>::new(),
                                ),
                            ),
                            ("registered_at", Value::u128(1)),
                            (
                                "revoked_at",
                                Value::unnamed_variant("None", Vec::<Value>::new()),
                            ),
                        ]),
                    ),
                );
                if case == "catalog_race" {
                    h.service
                        .rename_wallet(before.revision(), 0, "并发改名")
                        .await
                        .unwrap();
                }
                if case == "write_fail" {
                    *h.profiles.next_fault.lock().unwrap() = WriteFault::BeforeWrite;
                }
                if case == "write_after_fail" {
                    h.profiles.fail_next_after_write();
                }
                let unchanged = h.profiles.snapshot();
                let block = FinalizedBlockRef::from_parts(Hash32::from_bytes([9; 32]), 42);
                let chain = Arc::new(Chain {
                    block,
                    head: if case == "changed_at_newer_finalized_head" {
                        FinalizedBlockRef::from_parts(Hash32::from_bytes([10; 32]), 43)
                    } else { block },
                    metadata: metadata_bytes,
                    values,
                    wrong_runtime: case == "wrong_runtime",
                });
                let engine = crate::engine::CitizenEngine::new(Some(crate::chain::assets::network("CN").unwrap().config),
                    Some(chain),
                    Some(h.vault.clone()),
                    None,
                    None,
                    Some(h.profiles.clone()),
                    None,
                    Some(h.secrets.clone()),
                );
                let completed = TransactionExecutionCompleted::new(
                    TransactionExecutionId::try_new([1; 16]).unwrap(),
                    target,
                    Hash32::from_bytes([2; 32]),
                    Hash32::from_bytes([3; 32]),
                    TransactionExecutionResolution::Finalized(ExecutionConclusion::Success {
                        block: block.verified(),
                        extrinsic_index: 1,
                    }),
                );
                let result = engine
                    .finish_identity_rebind(&before, cid, None, &completed, || {
                        if case == "cancelled" {
                            Err(EngineError::Cancelled)
                        } else {
                            Ok(())
                        }
                    })
                    .await;
                if matches!(case, "ok" | "historical_binding_revision" | "write_after_fail") {
                    result.unwrap();
                    let committed = h.profiles.snapshot();
                    assert_eq!(committed.default_account_id(), Some(target));
                    let expected = std::iter::once(target)
                        .chain(
                            before
                                .ordered_account_ids()
                                .iter()
                                .copied()
                                .filter(|id| *id != target),
                        )
                        .collect::<Vec<_>>();
                    assert_eq!(committed.ordered_account_ids(), expected);
                    assert_eq!(committed.revision(), before.revision() + 1);
                    assert!(engine
                        .finish_identity_rebind(&before, cid, None, &completed, || Ok(()))
                        .await
                        .is_err());
                    assert_eq!(h.profiles.snapshot(), committed, "重复完成不能再次改目录");
                } else {
                    assert!(result.is_err(), "{case}");
                    assert_eq!(h.profiles.snapshot(), unchanged, "{case}");
                }
                assert_eq!(
                    h.vault.open_calls.load(Ordering::SeqCst),
                    auth,
                    "默认同步不能触发第三次认证"
                );
            });
        }
    }

    #[test]
    fn independent_countries_keep_addresses_engines_and_signing_locks_in_their_scope() {
        use futures::FutureExt;
        block_on(async {
            let networks=crate::chain::assets::test_networks();
            let a=networks[0].config.clone();let b=networks[1].config.clone();
            let first=Harness::new();let second=Harness::new();
            let scope_a=format!("{}/{}",a.scope(),"a".repeat(32));
            let scope_b=format!("{}/{}",b.scope(),"b".repeat(32));
            let wallet_a=WalletService::new(a.clone(),first.vault.clone(),first.profiles.clone(),first.secrets.clone(),first.entropy.clone(),first.clock.clone()).with_scope(scope_a.clone());
            let wallet_b=WalletService::new(b.clone(),second.vault.clone(),second.profiles.clone(),second.secrets.clone(),second.entropy.clone(),second.clock.clone()).with_scope(scope_b.clone());
            let id=AccountId32::from_bytes([0xa4;32]);
            wallet_a.import_cold_account(id,"甲国冷账户").await.unwrap();
            let gate_a=crate::wallet::wallet_operation_gate(&scope_a);
            let gate_b=crate::wallet::wallet_operation_gate(&scope_b);
            assert!(!Arc::ptr_eq(&gate_a,&gate_b));
            let held=gate_a.lock().await;
            wallet_b.import_cold_account(id,"乙国冷账户").await.unwrap();
            let signing_a=SigningService::new(a.clone(),&scope_a,first.vault.clone(),first.profiles.clone(),first.secrets.clone());
            let signing_b=SigningService::new(b.clone(),&scope_b,second.vault.clone(),second.profiles.clone(),second.secrets.clone());
            assert!(signing_a.sign(id,vec![7]).now_or_never().is_none());
            assert!(signing_b.sign(id,vec![7]).now_or_never().unwrap().is_err());
            drop(held);
            let address_a=crate::wallet::model::citizen_cc58_address(id,a.cc58_prefix());
            let address_b=crate::wallet::model::citizen_cc58_address(id,b.cc58_prefix());
            assert_ne!(address_a,address_b);
            assert!(wallet_b.import_cold_cc58_account(&address_a,"错误国家").await.is_err());
            let foreign=WalletService::new(b.clone(),first.vault.clone(),first.profiles.clone(),first.secrets.clone(),first.entropy.clone(),first.clock.clone()).with_scope(scope_b.clone());
            assert!(foreign.state().await.is_err());
            assert_eq!(first.profiles.snapshot().ordered_account_ids(),&[id]);
            let make_engine=|n:Arc<crate::chain::assets::ChainConfig>,scope:String| crate::engine::CitizenEngine::new(Some(n),None,None,None,None,None,None,None).with_scope(scope);
            let engine_a=make_engine(a.clone(),scope_a);let engine_b=make_engine(b.clone(),scope_b);
            assert_eq!(engine_a.network_identity().unwrap(),*a.identity());
            assert_eq!(engine_b.network_identity().unwrap(),*b.identity());
            assert_ne!(engine_a.storage_scope(),engine_b.storage_scope());
            #[cfg(feature="chain")] {
                assert_eq!(engine_a.genesis_hash().unwrap(),a.identity().genesis_hash());
                assert_eq!(engine_b.genesis_hash().unwrap(),b.identity().genesis_hash());
            }
            assert_eq!(first.vault.open_calls.load(Ordering::SeqCst),0);
            assert_eq!(second.vault.open_calls.load(Ordering::SeqCst),0);
        });
    }
}

use crate::sign::SigningService;
use crate::wallet::model::{current_account, stable_profile};
use crate::wallet::vault::require_secure_device;
pub mod input {
    //! 校验钱包助记词和密码并提供词表补全，返回不含秘密的原因和位置。 / Check the wallet mnemonic phrase and password and provide the word list to complete, and return the reason and location without secrets.

    use crate::error::ContractErrorCode;
    use bip39::Language;
    use bip39::Mnemonic;

    use crate::error::EngineError;

    const MAX_INPUT_BYTES: usize = 1024;
    const MAX_SUGGESTIONS: usize = 6;

    /// 跨语言输入校验原因；只携带功能事实，不提供界面文案或回显输入。 / Cross-language input verification reason; only carry functional facts, do not provide interface copywriting or echo input.
    #[repr(u32)]
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum WalletInputReason {
        Valid = 0,
        InputTooLong = 1,
        WordCount = 2,
        UnknownWord = 3,
        Checksum = 4,
        PasswordFormat = 5,
        MnemonicFormat = 6,
        PasswordLength = 7,
        PasswordNormalization = 8,
    }

    /// position仅在UnknownWord时包含零起始词位置，所有其它原因均为None。 / Position only contains zero starting word position when unknownWord, and all other reasons are None.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct WalletInputValidation {
        pub reason: WalletInputReason,
        pub position: Option<usize>,
    }

    impl WalletInputValidation {
        pub const fn new(reason: WalletInputReason) -> Self {
            Self {
                reason,
                position: None,
            }
        }

        fn into_error(self) -> EngineError {
            let message = match self.reason {
                WalletInputReason::Valid => "钱包输入有效".to_owned(),
                WalletInputReason::InputTooLong => "助记词输入超过长度上限".to_owned(),
                WalletInputReason::WordCount => "助记词只允许与所选词数一致的12、18或24词".to_owned(),
                WalletInputReason::UnknownWord => format!(
                    "第 {} 个助记词不在英文词表中",
                    self.position.unwrap_or(0) + 1,
                ),
                WalletInputReason::Checksum => "助记词校验和不正确".to_owned(),
                WalletInputReason::PasswordFormat => "钱包派生密码格式不符".to_owned(),
                WalletInputReason::MnemonicFormat => "助记词无效".to_owned(),
                WalletInputReason::PasswordLength => "密码长度必须为 6–30 位".to_owned(),
                WalletInputReason::PasswordNormalization => {
                    "密码包含规范化后无法安全恢复的字符".to_owned()
                }
            };
            invalid(message)
        }
    }

    /// 密码规范化与派生共用既有唯一规则；成功后立即释放规范化的可清零副本。 / There is a unique rule for password normalization and derived sharing; after success, the standardized zero-clearable copy will be released immediately.
    pub fn wallet_password_validation(password: &str) -> WalletInputValidation {
        let reason = if password.len() > MAX_INPUT_BYTES {
            WalletInputReason::InputTooLong
        } else {
            match crate::wallet::input::normalize_wallet_password_checked(password) {
                Ok(_) => WalletInputReason::Valid,
                Err(reason) => reason,
            }
        };
        WalletInputValidation::new(reason)
    }

    /// 返回无UI校验事实；与实际导入/派生走同一解析器，不在绑定层复制BIP-39。 / Return the fact that there is no UI verification; the same parser as the actual import/derivation, and do not copy BIP-39 at the binding layer.
    pub fn wallet_mnemonic_validation(
        sentence: &str,
        word_count: WalletWordCount,
    ) -> WalletInputValidation {
        match parse_mnemonic_checked(sentence, Some(word_count)) {
            Ok(_) => WalletInputValidation::new(WalletInputReason::Valid),
            Err(validation) => validation,
        }
    }

    /// 校验所选词数和 English BIP-39 checksum；成功不返回助记词副本。 / Check the number of selected words and English BIP-39 checksum; success does not return a copy of mnemonic phrase.
    pub fn validate_wallet_mnemonic(
        sentence: &str,
        word_count: WalletWordCount,
    ) -> Result<(), EngineError> {
        parse_wallet_mnemonic(sentence, Some(word_count)).map(|_| ())
    }

    /// 只返回官方词表中的静态候选词，最多六项；不会返回调用方输入。 / Only return static candidates in the official word list, up to six items; will not return the input of the caller.
    /// 空前缀无建议。前缀仅接受小写 ASCII，不隐式改写用户正在输入的单词。 / There is no suggestion for empty prefixes. The prefix only accepts lowercase ASCII, and does not implicitly rewrite the words that the user is typing.
    pub fn wallet_word_suggestions(prefix: &str) -> Result<Vec<&'static str>, EngineError> {
        if prefix.len() > MAX_INPUT_BYTES || !prefix.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err(invalid("助记词前缀必须是小写英文字母"));
        }
        if prefix.is_empty() {
            return Ok(Vec::new());
        }
        Ok(Language::English
            .word_list()
            .iter()
            .copied()
            .filter(|word| word.starts_with(prefix))
            .take(MAX_SUGGESTIONS)
            .collect())
    }

    /// `None`仅供核心派生从输入识别词数；公开校验必须传入显式选择值。 / `None` is only used for kernel derivation from the input to identify the number of words; public verification must enter the explicit selection value.
    /// Mnemonic 开启上游 zeroize 特性，验证和派生返回后其内部索引也会清零。 / Mnemonic turns on the upstream zeroize feature, and its internal index will also be cleared after verification and derivation return.
    pub(crate) fn parse_wallet_mnemonic(
        sentence: &str,
        selected: Option<WalletWordCount>,
    ) -> Result<Mnemonic, EngineError> {
        parse_mnemonic_checked(sentence, selected).map_err(WalletInputValidation::into_error)
    }

    fn parse_mnemonic_checked(
        sentence: &str,
        selected: Option<WalletWordCount>,
    ) -> Result<Mnemonic, WalletInputValidation> {
        if sentence.len() > MAX_INPUT_BYTES {
            return Err(WalletInputValidation::new(WalletInputReason::InputTooLong));
        }
        let count = sentence.split_whitespace().count();
        if !matches!(count, 12 | 18 | 24) {
            return Err(WalletInputValidation::new(WalletInputReason::WordCount));
        }
        if selected.is_some_and(|word_count| word_count.words() != count) {
            return Err(WalletInputValidation::new(WalletInputReason::WordCount));
        }
        Mnemonic::parse_in(Language::English, sentence.trim()).map_err(|error| match error {
            bip39::Error::UnknownWord(index) => WalletInputValidation {
                reason: WalletInputReason::UnknownWord,
                position: Some(index),
            },
            bip39::Error::InvalidChecksum => WalletInputValidation::new(WalletInputReason::Checksum),
            _ => WalletInputValidation::new(WalletInputReason::MnemonicFormat),
        })
    }

    fn invalid(message: impl Into<String>) -> EngineError {
        EngineError::contract(ContractErrorCode::InvalidArgument, message)
    }

    // 在受控秘密缓冲区中按BIP39密码及硬派生序号生成钱包账户。 / Generate a wallet account according to the BIP39 password and hard derivative serial number in the controlled secret buffer.


    use crate::error::ContractError;
    use crate::error::ContractResult;
    use crate::sign::DerivationJunction;
    use crate::wallet::vault::SecretBuffer;
    use crate::sign::Sr25519PublicKey;
    use crate::wallet::model::MAX_WALLET_ACCOUNT_INDEX;
    use hmac::Hmac;
    use pbkdf2::pbkdf2;
    use sha2::Sha512;
    use unicode_normalization::UnicodeNormalization;
    use unicode_segmentation::UnicodeSegmentation;
    use zeroize::Zeroize;
    use zeroize::Zeroizing;


    const BIP39_ROUNDS: u32 = 2_048;
    const BIP39_SEED_BYTES: usize = 64;
    const MINI_SECRET_BYTES: usize = 32;
    const OWNER_BYTES: usize = 16;

    /// SDK 创建与恢复只接受 12、18、24 词，不接受 BIP-39 的其他词数。 / SDK creation and recovery only accepts 12, 18 and 24 words, and does not accept other words of BIP-39.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum WalletWordCount {
        Words12,
        Words18,
        Words24,
    }

    impl WalletWordCount {
        pub const fn words(self) -> usize {
            match self {
                Self::Words12 => 12,
                Self::Words18 => 18,
                Self::Words24 => 24,
            }
        }

        const fn entropy_bytes(self) -> usize {
            match self {
                Self::Words12 => 16,
                Self::Words18 => 24,
                Self::Words24 => 32,
            }
        }
    }

    /// 可注入的安全熵源。测试使用确定性实现，正式 Engine 使用操作系统 CSPRNG。 / A safe entropy source that can be injected. The test uses certainty implementation, and the official Engine uses the operating system CSPRNG.
    pub trait WalletEntropySource: Send + Sync {
        fn fill(&self, output: &mut [u8]) -> ContractResult<()>;
    }

    /// 操作系统安全随机数实现。 / Operating system security random number realization.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct SystemWalletEntropy;

    impl WalletEntropySource for SystemWalletEntropy {
        fn fill(&self, output: &mut [u8]) -> ContractResult<()> {
            getrandom::fill(output).map_err(|_| {
                ContractError::new(ContractErrorCode::Unavailable, "操作系统安全随机数不可用")
            })
        }
    }

    /// 一个已验证派生账户。`secret` 不实现 Clone，并在析构时清零。 / A verified derived account. `secret` does not implement Clone, and it is cleared at the time of decomposition.
    pub struct DerivedWalletAccount {
        index: u32,
        public_key: Sr25519PublicKey,
        secret: SecretBuffer,
    }

    impl DerivedWalletAccount {
        pub const fn index(&self) -> u32 {
            self.index
        }

        pub const fn public_key(&self) -> Sr25519PublicKey {
            self.public_key
        }

        pub fn pq_account_id(&self) -> ContractResult<crate::chain::AccountId32> {
            Ok(crate::chain::AccountId32::from_bytes(mldsa::account_id(&crate::sign::pq_public_key(&self.secret)?)))
        }

        pub fn into_secret(self) -> SecretBuffer {
            self.secret
        }
    }

    impl core::fmt::Debug for DerivedWalletAccount {
        fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            formatter
                .debug_struct("DerivedWalletAccount")
                .field("index", &self.index)
                .field("public_key", &self.public_key)
                .field("secret", &"[REDACTED]")
                .finish()
        }
    }

    /// 生成 English BIP-39 助记词；返回值仍是不透明可清零缓冲区。 / Generate English BIP-39 mnemonic phrase; the return value is still opaque and can be cleared to zero buffer.
    pub fn generate_mnemonic(
        entropy_source: &dyn WalletEntropySource,
        word_count: WalletWordCount,
    ) -> Result<SecretBuffer, EngineError> {
        let mut entropy = Zeroizing::new(vec![0_u8; word_count.entropy_bytes()]);
        entropy_source.fill(entropy.as_mut_slice())?;
        let mnemonic =
            Mnemonic::from_entropy_in(Language::English, entropy.as_slice()).map_err(|error| {
                EngineError::contract(
                    ContractErrorCode::Internal,
                    format!("BIP-39 助记词生成失败：{error}"),
                )
            })?;
        let mut sentence = Zeroizing::new(mnemonic.to_string());
        let result = SecretBuffer::try_new(sentence.as_bytes().to_vec()).map_err(EngineError::from);
        sentence.zeroize();
        result
    }

    /// 从助记词派生多个 child mini-secret；输出顺序与输入 index 完全一致。 / Multiple child mini-secrets are derived from mnemonic phrase; the output order is exactly the same as the input index.
    pub fn derive_wallet_accounts(
        mnemonic: &SecretBuffer,
        password: &str,
        indices: &[u32],
    ) -> Result<Vec<DerivedWalletAccount>, EngineError> {
        if indices.is_empty() {
            return Err(EngineError::contract(
                ContractErrorCode::InvalidArgument,
                "派生账户列表不能为空",
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        if indices
            .iter()
            .any(|index| *index > MAX_WALLET_ACCOUNT_INDEX || !seen.insert(*index))
        {
            return Err(EngineError::contract(
                ContractErrorCode::InvalidArgument,
                "派生账户 index 必须唯一且位于 0..19890604",
            ));
        }

        let normalized_password = validate_wallet_password(password)?;
        let master = mnemonic
            .with_secret(|bytes| derive_master_mini_secret(bytes, normalized_password.as_str()))?;
        let mut accounts = Vec::with_capacity(indices.len());
        for index in indices {
            let junction = DerivationJunction::from_chain_code(hard_junction_chain_code(*index));
            let child = crate::sign::derive_hard(&master, junction)?;
            let public_key = crate::sign::public_key(&child)?;
            accounts.push(DerivedWalletAccount {
                index: *index,
                public_key,
                secret: child,
            });
        }
        Ok(accounts)
    }

    /// 验证并规范化当前产品允许的 BIP-39 password。 / Verify and standardize the BIP-39 password allowed by the current product.
    ///
    /// 行为与 `WalletPassword.parse` 一致：空值允许；非空原文和 NFKD 后都必须为 / The behavior is consistent with `WalletPassword.parse`: empty values are allowed; non-empty original text and NFKD must be
    /// 6–30 个 grapheme，且每个 grapheme 只能是单个 ASCII graphic 或 Han 字符。 / 6–30 grapheme, and each grapheme can only be a single ASCII graphic or Han character.
    pub fn validate_wallet_password(password: &str) -> Result<Zeroizing<String>, EngineError> {
        normalize_wallet_password_checked(password).map_err(|reason| {
            use crate::wallet::input::WalletInputReason;
            let message = match reason {
                WalletInputReason::PasswordLength => "密码长度必须为 6–30 位",
                WalletInputReason::PasswordNormalization => "密码包含规范化后无法安全恢复的字符",
                _ => "密码只能使用大写字母、小写字母、数字、指定符号或汉字",
            };
            EngineError::contract(ContractErrorCode::InvalidArgument, message)
        })
    }

    /// 校验、规范化及错误原因共用此实现，供实际派生与无UI输入事实共同调用。 / Verification, normalization and error causes share this implementation for the actual derivation and no UI input facts to be called together.
    pub(crate) fn normalize_wallet_password_checked(
        password: &str,
    ) -> Result<Zeroizing<String>, crate::wallet::input::WalletInputReason> {
        if password.is_empty() {
            return Ok(Zeroizing::new(String::new()));
        }
        validate_password_form(password)?;
        // 先进入可清零容器再做第二次校验；NFKD 后失败也不能遗留普通 String。 / Enter the zero-clearable container first and then do the second verification; failure after NFKD cannot leave an ordinary String.
        let normalized = Zeroizing::new(password.nfkd().collect::<String>());
        validate_password_form(normalized.as_str())
            .map_err(|_| crate::wallet::input::WalletInputReason::PasswordNormalization)?;
        Ok(normalized)
    }

    fn validate_password_form(value: &str) -> Result<(), crate::wallet::input::WalletInputReason> {
        use crate::wallet::input::WalletInputReason;
        let graphemes: Vec<_> = UnicodeSegmentation::graphemes(value, true).collect();
        if !(6..=30).contains(&graphemes.len()) {
            return Err(WalletInputReason::PasswordLength);
        }
        if graphemes.iter().any(|grapheme| {
            let mut chars = grapheme.chars();
            let Some(character) = chars.next() else {
                return true;
            };
            chars.next().is_some() || !(character.is_ascii_graphic() || is_han_character(character))
        }) {
            return Err(WalletInputReason::PasswordFormat);
        }
        Ok(())
    }

    fn is_han_character(character: char) -> bool {
        // Unicode 16 `Script=Han` 的完整区间。不能用连续 CJK block 粗略代替：例如 / The complete interval of Unicode 16 `Script=Han`. It cannot be roughly replaced by continuous CJK block: for example
        // U+2E9A、U+FA6E 与扩展区间的保留空洞并不属于 Han，而 U+3005、U+3007、 / The reserved void of U+2E9A, U+FA6E and the extended interval does not belong to Han, while U+3005, U+3007,
        // U+16FE2 又确实属于 Han。这里与 `\p{Script=Han}` 的语义逐项对齐。 / U+16FE2 does belong to Han. Here is the semantic alignment of `\p{Script=Han}` item by item.
        matches!(
            character as u32,
            0x2E80..=0x2E99
                | 0x2E9B..=0x2EF3
                | 0x2F00..=0x2FD5
                | 0x3005..=0x3005
                | 0x3007..=0x3007
                | 0x3021..=0x3029
                | 0x3038..=0x303B
                | 0x3400..=0x4DBF
                | 0x4E00..=0x9FFF
                | 0xF900..=0xFA6D
                | 0xFA70..=0xFAD9
                | 0x16FE2..=0x16FE3
                | 0x16FF0..=0x16FF1
                | 0x20000..=0x2A6DF
                | 0x2A700..=0x2B739
                | 0x2B740..=0x2B81D
                | 0x2B820..=0x2CEA1
                | 0x2CEB0..=0x2EBE0
                | 0x2EBF0..=0x2EE5D
                | 0x2F800..=0x2FA1D
                | 0x30000..=0x3134A
                | 0x31350..=0x323AF
        )
    }

    fn derive_master_mini_secret(
        mnemonic_bytes: &[u8],
        password: &str,
    ) -> Result<SecretBuffer, EngineError> {
        let sentence = core::str::from_utf8(mnemonic_bytes).map_err(|_| {
            EngineError::contract(
                ContractErrorCode::InvalidArgument,
                "助记词必须是 UTF-8 English BIP-39 文本",
            )
        })?;
        // UI 校验、导入、恢复和追加账户必须使用同一个词数与 checksum 入口。 / UI verification, import, recovery and addition of accounts must use the same number of words and checksum entrance.
        let mnemonic = crate::wallet::input::parse_wallet_mnemonic(sentence, None)?;

        let mut entropy = Zeroizing::new(mnemonic.to_entropy());
        let mut salt = Zeroizing::new(String::with_capacity(8 + password.len()));
        salt.push_str("mnemonic");
        salt.push_str(password);
        let mut seed = Zeroizing::new([0_u8; BIP39_SEED_BYTES]);
        pbkdf2::<Hmac<Sha512>>(
            entropy.as_slice(),
            salt.as_bytes(),
            BIP39_ROUNDS,
            seed.as_mut(),
        )
        .map_err(|_| EngineError::contract(ContractErrorCode::Internal, "Substrate BIP-39 派生失败"))?;
        entropy.zeroize();
        SecretBuffer::try_new(seed[..MINI_SECRET_BYTES].to_vec()).map_err(EngineError::from)
    }

    /// Substrate `DeriveJunction::fromStr('/index')` 的固定数字 junction 编码。 / Substrate the fixed number junction code of `DeriveJunction::fromStr('/index')`.
    pub const fn hard_junction_chain_code(index: u32) -> [u8; 32] {
        let mut chain_code = [0_u8; 32];
        let encoded = (index as u64).to_le_bytes();
        let mut offset = 0;
        while offset < encoded.len() {
            chain_code[offset] = encoded[offset];
            offset += 1;
        }
        chain_code
    }

    /// 从安全熵源铸造不可复用 128 位身份。 / Cast a non-reusable 128-bit identity from a secure entropy source.
    pub fn mint_owner(
        entropy_source: &dyn WalletEntropySource,
        forbidden: &std::collections::BTreeSet<[u8; OWNER_BYTES]>,
    ) -> Result<[u8; OWNER_BYTES], EngineError> {
        for _ in 0..64 {
            let mut candidate = [0_u8; OWNER_BYTES];
            entropy_source.fill(&mut candidate)?;
            if !forbidden.contains(&candidate) {
                return Ok(candidate);
            }
        }
        Err(EngineError::contract(
            ContractErrorCode::Internal,
            "无法生成不可复用的钱包所有权标识",
        ))
    }
}
pub mod model {
    //! 定义钱包公开状态及其校验、地址编解码和状态变换。 / Define the public status of the wallet and its verification, address codec and state transformation.

    #![forbid(unsafe_code)]

    // 不含助记词、母种子、mini-secret 或私钥的钱包公开状态模型。 / The wallet public status model does not include mnemonic phrase, parent seed, mini-secret or private key.

    use std::collections::BTreeSet;
    use std::collections::HashSet;

    use blake2::Blake2b512;
    use blake2::Digest;

    use crate::chain::AccountId32;
    use crate::error::ContractError;
    use crate::error::ContractErrorCode;
    use crate::error::ContractResult;
    use crate::wallet::vault::SecretRef;
    use crate::wallet::vault::VaultGeneration;

    /// 与当前已验证热钱包一致的最大硬派生账户 index。 / The largest hard derivative account index consistent with the currently verified hot wallet.
    pub const MAX_WALLET_ACCOUNT_INDEX: u32 = 19_890_604;
    /// 含创建锚点0的热账户结构边界；只按实际账户数分配，不预生成整个序号范围。 / Including the hot account structure boundary of creating anchor point 0; only distributed according to the actual number of accounts, and the entire serial number range is not pre-generated.
    pub const MAX_WALLET_ACCOUNTS: usize = MAX_WALLET_ACCOUNT_INDEX as usize + 1;
    /// 当前已验证公民链热钱包只有一只无根钱包，固定使用 wallet index 0。 / At present, it has been verified that there is only one rootless wallet in the CitizenChain hot wallet, and the wallet index 0 is fixed.
    pub const CITIZEN_WALLET_INDEX: u32 = 0;
    /// CitizenChain Runtime 使用的 CC58 前缀，经公开 ABI 交付给调用方。 / The CC58 prefix used by CitizenChain Runtime is delivered to the caller by public ABI.
    /// 本机钱包及账户名称最多包含 10 个 Unicode scalar，与现有 `runes.length` 一致。 / The local wallet and account name contain up to 10 Unicode scalars, which is consistent with the existing `runes.length`.
    pub const MAX_WALLET_ACCOUNT_NAME_SCALARS: usize = 10;
    /// 冷账户是独立导入的公开身份；容量独立约束宿主持久化分配，wallet index 不受热派生序号上限限制。 / The cold account is an independently imported public identity; the capacity is independently constrained by the persistent allocation of the host, and the wallet index is not limited by the upper limit of the hot derived serial number.
    pub const MAX_COLD_WALLET_ACCOUNTS: usize = 1990;
    /// `0` 永久保留给唯一热钱包；冷账户使用单调且不复用的本机 wallet index。 / `0` is permanently reserved for the only hot wallet; the cold account uses the monotonous and non-reused local wallet index.
    pub const FIRST_COLD_WALLET_INDEX: u32 = 1;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum WalletOrigin {
        Created,
        Imported,
    }

    /// 一个账户由本机秘密直接签名，或由独立公民钱包通过二维码完成离线签名。 / An account is signed directly by local secret, or offline signature by independent CitizenWallet through QR code.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum WalletSignMode {
        Hot,
        Cold,
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct WalletAccount {
        index: u32,
        account_id: AccountId32,
        secret_ref: SecretRef,
        cc58_address: String,
        name: String,
        created_at_millis: u64,
    }

    impl WalletAccount {
        pub fn try_new(
            index: u32,
            account_id: AccountId32,
            secret_ref: SecretRef,
            cc58_address: impl Into<String>,
            name: impl Into<String>,
            created_at_millis: u64,
        ) -> ContractResult<Self> {
            let cc58_address = cc58_address.into();
            let name = normalize_wallet_account_name(name.into())?;
            if secret_ref.account_id() != account_id || !canonical_cc58(&cc58_address,account_id)
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "钱包账户、秘密引用和 CC58 展示地址不一致",
                ));
            }
            Ok(Self {
                index,
                account_id,
                secret_ref,
                cc58_address,
                name,
                created_at_millis,
            })
        }

        pub const fn index(&self) -> u32 {
            self.index
        }

        pub const fn account_id(&self) -> AccountId32 {
            self.account_id
        }

        pub const fn secret_ref(&self) -> SecretRef {
            self.secret_ref
        }

        pub fn cc58_address(&self) -> &str {
            &self.cc58_address
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub const fn created_at_millis(&self) -> u64 {
            self.created_at_millis
        }

        /// 重建只改变本机展示名称的账户事实；账户、秘密引用和创建时间保持逐字节不变。 / Rebuilding only changes the account facts of the local display name; the account, secret reference and creation time remain unchanged by byte.
        pub fn try_with_name(&self, name: impl Into<String>) -> ContractResult<Self> {
            Self::try_new(
                self.index,
                self.account_id,
                self.secret_ref,
                self.cc58_address.clone(),
                name,
                self.created_at_millis,
            )
        }
    }

    /// 仅公钥冷账户。它没有派生账户、`SecretRef`、generation 或任何设备秘密生命周期。 / Only public key cold account. It does not have a derived account, `SecretRef`, generation or any device secret lifecycle.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct ColdWalletAccount {
        wallet_index: u32,
        account_id: AccountId32,
        cc58_address: String,
        name: String,
        created_at_millis: u64,
    }

    impl ColdWalletAccount {
        pub fn try_new(
            wallet_index: u32,
            account_id: AccountId32,
            cc58_address: impl Into<String>,
            name: impl Into<String>,
            created_at_millis: u64,
        ) -> ContractResult<Self> {
            let cc58_address = cc58_address.into();
            if wallet_index < FIRST_COLD_WALLET_INDEX
                || !canonical_cc58(&cc58_address,account_id)
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "冷账户必须使用非零 wallet index 且 AccountId 与规范 CC58 地址一致",
                ));
            }
            Ok(Self {
                wallet_index,
                account_id,
                cc58_address,
                name: normalize_wallet_account_name(name.into())?,
                created_at_millis,
            })
        }

        pub const fn wallet_index(&self) -> u32 {
            self.wallet_index
        }

        pub const fn account_id(&self) -> AccountId32 {
            self.account_id
        }

        pub fn cc58_address(&self) -> &str {
            &self.cc58_address
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub const fn created_at_millis(&self) -> u64 {
            self.created_at_millis
        }

        pub fn try_with_name(&self, name: impl Into<String>) -> ContractResult<Self> {
            Self::try_new(
                self.wallet_index,
                self.account_id,
                self.cc58_address.clone(),
                name,
                self.created_at_millis,
            )
        }
    }

    /// 由 AccountId32 生成唯一规范的 CitizenChain CC58 展示地址。 / The unique and standardized CitizenChain CC58 display address is generated by AccountId32.
    pub fn citizen_cc58_address(account_id: AccountId32, prefix:u16) -> String {
        cc58_address_with_prefix(account_id, prefix)
    }

    pub(crate) fn cc58_address_with_prefix(account_id: AccountId32, prefix: u16) -> String {
        let mut payload = Vec::with_capacity(36);
        payload.extend_from_slice(&cc58_prefix_bytes(prefix));
        payload.extend_from_slice(account_id.as_bytes());

        let mut hasher = Blake2b512::new();
        hasher.update(&[0x53, 0x53, 0x35, 0x38, 0x50, 0x52, 0x45]);
        hasher.update(&payload);
        let checksum = hasher.finalize();
        payload.extend_from_slice(&checksum[..2]);
        bs58::encode(payload).into_string()
    }

    /// 严格解析 CitizenChain AccountId32 地址，并拒绝其它网络、坏校验和及非规范 Base58。 / Strictly parse the CitizenChain AccountId32 address, and reject other networks, bad checksums and non-standard Base58.
    pub fn parse_citizen_cc58_address(address: &str, prefix:u16) -> ContractResult<AccountId32> {
        parse_cc58_with_prefix(address, prefix)
    }

    fn parse_cc58_with_prefix(address: &str, prefix: u16) -> ContractResult<AccountId32> {
        // 单字节与双字节前缀共用相同的AccountId32及校验和合同。 / Single-byte and double-byte prefixes share the same AccountId32 and checksum contract.
        if address.is_empty() || address.len() > 64 {
            return Err(invalid_cc58());
        }
        let decoded = bs58::decode(address)
            .into_vec()
            .map_err(|_| invalid_cc58())?;
        let prefix_len = cc58_prefix_bytes(prefix).len();
        if decoded.len() != prefix_len + 34 {
            return Err(invalid_cc58());
        }
        let mut account_id = [0_u8; 32];
        account_id.copy_from_slice(&decoded[prefix_len..prefix_len + 32]);
        let account_id = AccountId32::from_bytes(account_id);
        // 同一编码器复核网络前缀、校验和及 Base58 表达。 / The same encoder reviews the network prefix, checksum and Base58 expression.
        if cc58_address_with_prefix(account_id, prefix) != address {
            return Err(invalid_cc58());
        }
        Ok(account_id)
    }

    pub(crate) fn cc58_network(address:&str)->ContractResult<(AccountId32,u16)> {
        let data=bs58::decode(address).into_vec().map_err(|_|invalid_cc58())?;
        let first=*data.first().ok_or_else(invalid_cc58)?;
        let prefix=if first<64 {u16::from(first)} else if first<128 && data.len()>1 {
            ((u16::from(first)&63)<<2) | (u16::from(data[1])>>6) | ((u16::from(data[1])&63)<<8)
        } else {return Err(invalid_cc58());};
        Ok((parse_cc58_with_prefix(address,prefix)?,prefix))
    }
    fn parse_registered_cc58(address:&str)->ContractResult<AccountId32> {
        let (id,prefix)=cc58_network(address)?;
        if !crate::chain::assets::registered_prefix(prefix) {return Err(invalid_cc58());}
        Ok(id)
    }
    fn canonical_cc58(address:&str,id:AccountId32)->bool {parse_registered_cc58(address).is_ok_and(|actual|actual==id)}

    fn cc58_prefix_bytes(prefix: u16) -> Vec<u8> {
        if prefix < 64 {
            return vec![prefix as u8];
        }
        vec![
            ((prefix & 0b0000_0000_1111_1100) as u8) >> 2 | 0b0100_0000,
            ((prefix >> 8) as u8) | ((prefix & 0b11) as u8) << 6,
        ]
    }

    fn invalid_cc58() -> ContractError {
        ContractError::new(
            ContractErrorCode::InvalidArgument,
            "必须提供校验和正确的规范 CitizenChain CC58 地址",
        )
    }

    fn normalize_wallet_account_name(name: String) -> ContractResult<String> {
        let normalized = name.trim();
        if normalized.is_empty()
            || normalized.chars().count() > MAX_WALLET_ACCOUNT_NAME_SCALARS
            || normalized.chars().any(|character| {
                character <= '\u{001f}' || ('\u{007f}'..='\u{009f}').contains(&character)
            })
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                format!("账户名称修剪后必须包含 1..{MAX_WALLET_ACCOUNT_NAME_SCALARS} 个 Unicode scalar 且不得含控制字符"),
            ));
        }
        Ok(normalized.to_owned())
    }

    /// 单只无根热钱包的公开资料。 / The public information of a single rootless hot wallet.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct WalletProfile {
        wallet_index: u32,
        wallet_name: String,
        generation: VaultGeneration,
        master_account_id: AccountId32,
        origin: WalletOrigin,
        created_at_millis: u64,
        active_account_id: AccountId32,
        accounts: Vec<WalletAccount>,
    }

    impl WalletProfile {
        #[allow(clippy::too_many_arguments)]
        pub fn try_new(
            wallet_index: u32,
            generation: VaultGeneration,
            master_account_id: AccountId32,
            origin: WalletOrigin,
            created_at_millis: u64,
            active_account_id: AccountId32,
            accounts: Vec<WalletAccount>,
        ) -> ContractResult<Self> {
            if wallet_index != CITIZEN_WALLET_INDEX || accounts.is_empty() {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "公民链热钱包必须使用 wallet index 0 且至少包含一个账户",
                ));
            }
            let mut indices = std::collections::BTreeMap::new();
            for account in &accounts {
                *indices.entry(account.index()).or_insert(0_usize) += 1;
            }
            let account_ids: BTreeSet<_> = accounts.iter().map(WalletAccount::account_id).collect();
            if indices.values().any(|count| *count > 2) || account_ids.len() != accounts.len() {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "钱包 AccountId 必须唯一，每个序号最多包含经典、量子两个账户",
                ));
            }
            let account_zero_matches_master = accounts
                .iter()
                .any(|account| account.index() == 0 && account.account_id() == master_account_id);
            if !account_zero_matches_master
                || accounts
                    .iter()
                    .any(|account| account.index() > MAX_WALLET_ACCOUNT_INDEX)
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "账户0必须是 masterAccountId，且账户 index 不得超过 19890604",
                ));
            }
            if !account_ids.contains(&active_account_id)
                || accounts.iter().any(|account| {
                    account.secret_ref().wallet_index() != wallet_index
                        || account.secret_ref().generation() != generation
                })
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "active account 或秘密引用不属于当前钱包生命周期",
                ));
            }
            let secret_owners: HashSet<_> = accounts
                .iter()
                .map(|account| account.secret_ref().owner())
                .collect();
            if secret_owners.len() != accounts.len()
                || accounts
                    .iter()
                    .any(|account| account.secret_ref().owner().as_bytes() == generation.as_bytes())
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "账户秘密 owner 必须唯一且不得复用钱包 generation",
                ));
            }
            Ok(Self {
                wallet_index,
                wallet_name: format!("钱包{wallet_index}"),
                generation,
                master_account_id,
                origin,
                created_at_millis,
                active_account_id,
                accounts,
            })
        }

        pub const fn wallet_index(&self) -> u32 {
            self.wallet_index
        }

        /// 钱包级本机名称独立于每个账户的name，不影响任何链上身份。 / The wallet-level local name is independent of the name of each account and does not affect any on-chain identity.
        pub fn wallet_name(&self) -> &str {
            &self.wallet_name
        }

        pub fn try_with_wallet_name(&self, wallet_name: impl Into<String>) -> ContractResult<Self> {
            let mut next = self.clone();
            next.wallet_name = normalize_wallet_account_name(wallet_name.into())?;
            Ok(next)
        }

        pub const fn generation(&self) -> VaultGeneration {
            self.generation
        }

        pub const fn master_account_id(&self) -> AccountId32 {
            self.master_account_id
        }

        pub const fn origin(&self) -> WalletOrigin {
            self.origin
        }

        pub const fn created_at_millis(&self) -> u64 {
            self.created_at_millis
        }

        pub const fn active_account_id(&self) -> AccountId32 {
            self.active_account_id
        }

        pub fn accounts(&self) -> &[WalletAccount] {
            &self.accounts
        }

        pub fn account_by_id(&self, account_id: AccountId32) -> Option<&WalletAccount> {
            self.accounts
                .iter()
                .find(|account| account.account_id() == account_id)
        }

        /// 同序号并存时返回保存顺序中的首个账户；精确定位使用账户标识。 / When the serial number coexists, return to the first account in the saving order; accurately locate and use the account identification.
        pub fn account_by_index(&self, index: u32) -> Option<&WalletAccount> {
            self.accounts
                .iter()
                .find(|account| account.index() == index)
        }

        /// 只切换当前账户；其它 profile 字段和账户顺序保持不变。 / Only switch the current account; other profile fields and account order remain unchanged.
        pub fn try_with_active_account(&self, active_account_id: AccountId32) -> ContractResult<Self> {
            Self::try_new(
                self.wallet_index,
                self.generation,
                self.master_account_id,
                self.origin,
                self.created_at_millis,
                active_account_id,
                self.accounts.clone(),
            )?
            .try_with_wallet_name(self.wallet_name.clone())
        }

        /// 只重命名一个已存在账户，不触碰任何秘密或链上身份。 / Only rename an existing account and do not touch any secrets or on-chain identities.
        pub fn try_with_account_name(
            &self,
            account_id: AccountId32,
            name: impl Into<String>,
        ) -> ContractResult<Self> {
            let Some(position) = self
                .accounts
                .iter()
                .position(|account| account.account_id() == account_id)
            else {
                return Err(ContractError::new(
                    ContractErrorCode::NotFound,
                    "未找到待重命名的钱包账户",
                ));
            };
            let mut accounts = self.accounts.clone();
            accounts[position] = accounts[position].try_with_name(name)?;
            Self::try_new(
                self.wallet_index,
                self.generation,
                self.master_account_id,
                self.origin,
                self.created_at_millis,
                self.active_account_id,
                accounts,
            )?
            .try_with_wallet_name(self.wallet_name.clone())
        }

        /// 生成删除一个非锚点账户后的公开 profile，并返回被移除账户供 Engine 建立 exact cleanup。 / Generate a public profile after deleting a non-anchor account, and return the removed account for Engine to establish exact cleanup.
        ///
        /// 账户0只能通过整钱包删除路径移除；若删除当前账户，active 自动回到账户0锚点。 / Account 0 can only be removed through the whole wallet deletion path; if the current account is deleted, active will automatically return to the account 0 anchor point.
        pub fn try_without_child_account(
            &self,
            account_id: AccountId32,
        ) -> ContractResult<(Self, WalletAccount)> {
            let Some(position) = self
                .accounts
                .iter()
                .position(|account| account.account_id() == account_id)
            else {
                return Err(ContractError::new(
                    ContractErrorCode::NotFound,
                    "未找到待删除的钱包账户",
                ));
            };
            if self.accounts[position].index() == 0 {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidState,
                    "账户0是钱包锚点，只能通过整钱包删除路径移除",
                ));
            }
            let mut accounts = self.accounts.clone();
            let removed = accounts.remove(position);
            let active_account_id = if self.active_account_id == account_id {
                self.master_account_id
            } else {
                self.active_account_id
            };
            let next = Self::try_new(
                self.wallet_index,
                self.generation,
                self.master_account_id,
                self.origin,
                self.created_at_millis,
                active_account_id,
                accounts,
            )?
            .try_with_wallet_name(self.wallet_name.clone())?;
            Ok((next, removed))
        }
    }

    /// 秘密写入前必须先以 CAS 持久化的操作所有权。 / Before writing secretly, the operation ownership must be persisted with CAS.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct WalletProvisioningPlan {
        operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
        previous_profile: Option<WalletProfile>,
        secret_refs: Vec<SecretRef>,
        delete_wallet_key_on_rollback: bool,
    }

    impl WalletProvisioningPlan {
        pub fn try_new(
            operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
            previous_profile: Option<WalletProfile>,
            secret_refs: Vec<SecretRef>,
            delete_wallet_key_on_rollback: bool,
        ) -> ContractResult<Self> {
            let unique_refs: HashSet<_> = secret_refs.iter().copied().collect();
            if wallet_index != CITIZEN_WALLET_INDEX
                || secret_refs.is_empty()
                || unique_refs.len() != secret_refs.len()
                || secret_refs.iter().any(|secret_ref| {
                    secret_ref.wallet_index() != wallet_index || secret_ref.generation() != generation
                })
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "provisioning 计划必须精确拥有当前钱包生命周期的秘密集合",
                ));
            }
            Ok(Self {
                operation_id,
                wallet_index,
                generation,
                previous_profile,
                secret_refs,
                delete_wallet_key_on_rollback,
            })
        }

        pub const fn operation_id(&self) -> &[u8; 16] {
            &self.operation_id
        }

        pub const fn wallet_index(&self) -> u32 {
            self.wallet_index
        }

        pub const fn generation(&self) -> VaultGeneration {
            self.generation
        }

        pub fn previous_profile(&self) -> Option<&WalletProfile> {
            self.previous_profile.as_ref()
        }

        pub fn secret_refs(&self) -> &[SecretRef] {
            &self.secret_refs
        }

        pub const fn delete_wallet_key_on_rollback(&self) -> bool {
            self.delete_wallet_key_on_rollback
        }
    }

    /// 已提交公开事实后仍需幂等完成的精确补偿计划。 / An exact compensation plan that must still complete idempotently after public facts have committed.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct WalletCleanupPlan {
        operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
        secret_refs: Vec<SecretRef>,
        delete_wallet_key: bool,
    }

    /// 实际cleanup计划和只读目标投影共用这一条精确引用边界；不构造假operation_id。 / The actual cleanup plan and the read-only target projection share this precise reference boundary; do not construct false operation_id.
    fn validate_cleanup_refs(
        wallet_index: u32,
        generation: VaultGeneration,
        secret_refs: &[SecretRef],
    ) -> ContractResult<()> {
        let unique_refs: HashSet<_> = secret_refs.iter().copied().collect();
        if wallet_index != CITIZEN_WALLET_INDEX
            || secret_refs.is_empty()
            || unique_refs.len() != secret_refs.len()
            || secret_refs.iter().any(|secret_ref| {
                secret_ref.wallet_index() != wallet_index || secret_ref.generation() != generation
            })
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "cleanup 计划不得命中其它钱包生命周期",
            ));
        }
        Ok(())
    }

    impl WalletCleanupPlan {
        pub fn try_new(
            operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
            secret_refs: Vec<SecretRef>,
            delete_wallet_key: bool,
        ) -> ContractResult<Self> {
            validate_cleanup_refs(wallet_index, generation, &secret_refs)?;
            Ok(Self {
                operation_id,
                wallet_index,
                generation,
                secret_refs,
                delete_wallet_key,
            })
        }

        pub const fn operation_id(&self) -> &[u8; 16] {
            &self.operation_id
        }

        pub const fn wallet_index(&self) -> u32 {
            self.wallet_index
        }

        pub const fn generation(&self) -> VaultGeneration {
            self.generation
        }

        pub fn secret_refs(&self) -> &[SecretRef] {
            &self.secret_refs
        }

        pub const fn delete_wallet_key(&self) -> bool {
            self.delete_wallet_key
        }
    }

    /// 诊断只描述不合法事实，不新增第三种可签名模式。 / The diagnosis only describes illegal facts, and does not add a third signatureable mode.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    #[repr(u32)]
    pub enum WalletDiagnosticReason {
        InvalidSignMode = 1,
        InvalidIdentity = 2,
        InvalidStructure = 3,
    }

    /// 持久槽中的原始公开账户。不能直接用于签名；有效性仍由WalletAccount唯一校验器裁决。 / The original public account in the persistent slot. It cannot be used directly for signatures; the validity is still judged by the unique checker of WalletAccount.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct WalletRecordAccount {
        pub index: u32,
        pub account_id: AccountId32,
        pub secret_ref: SecretRef,
        pub cc58_address: String,
        pub name: String,
        pub created_at_millis: u64,
    }
    impl WalletRecordAccount {
        fn validate_shape(&self) -> ContractResult<()> {
            if self.cc58_address.len() > 128
                || self.name.len() > 120
                || normalize_wallet_account_name(self.name.clone())? != self.name
            {
                return Err(invalid_wallet_record());
            }
            Ok(())
        }
        fn validated(&self) -> ContractResult<WalletAccount> {
            self.validate_shape()?;
            WalletAccount::try_new(
                self.index,
                self.account_id,
                self.secret_ref,
                self.cc58_address.clone(),
                self.name.clone(),
                self.created_at_millis,
            )
        }
        fn from_account(value: &WalletAccount) -> Self {
            Self {
                index: value.index(),
                account_id: value.account_id(),
                secret_ref: value.secret_ref(),
                cc58_address: value.cc58_address().to_owned(),
                name: value.name().to_owned(),
                created_at_millis: value.created_at_millis(),
            }
        }
    }

    /// Profile/Account只表示唯一v3的原持久槽形状，绝不依据形状猜测hot/cold授权。 / Profile/Account only represents the original persistent slot shape of the unique v3, and never guesses hot/cold authorization based on the shape.
    /// 异常原文只保存在原槽，正常投影仍使用既有严格模型，不建立另一份持久目录。 / The abnormal original text is only saved in the original slot, and the normal projection still uses the existing strict model and does not establish another persistent catalog.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub enum WalletRecord {
        Profile {
            wallet_index: u32,
            wallet_name: String,
            sign_mode: String,
            generation: VaultGeneration,
            master_account_id: AccountId32,
            origin: WalletOrigin,
            created_at_millis: u64,
            active_account_id: AccountId32,
            accounts: Vec<WalletRecordAccount>,
        },
        Account {
            wallet_index: u32,
            sign_mode: String,
            account_id: AccountId32,
            cc58_address: String,
            name: String,
            created_at_millis: u64,
        },
    }
    impl WalletRecord {
        pub fn from_profile(value: &WalletProfile) -> Self {
            Self::Profile {
                wallet_index: value.wallet_index(),
                wallet_name: value.wallet_name().to_owned(),
                sign_mode: "hot".to_owned(),
                generation: value.generation(),
                master_account_id: value.master_account_id(),
                origin: value.origin(),
                created_at_millis: value.created_at_millis(),
                active_account_id: value.active_account_id(),
                accounts: value
                    .accounts()
                    .iter()
                    .map(WalletRecordAccount::from_account)
                    .collect(),
            }
        }
        pub fn from_cold_account(value: &ColdWalletAccount) -> Self {
            Self::Account {
                wallet_index: value.wallet_index(),
                sign_mode: "cold".to_owned(),
                account_id: value.account_id(),
                cc58_address: value.cc58_address().to_owned(),
                name: value.name().to_owned(),
                created_at_millis: value.created_at_millis(),
            }
        }
        pub fn validate_shape(&self) -> ContractResult<()> {
            if self.sign_mode().len() > 32
                || self.wallet_name().len() > 120
                || normalize_wallet_account_name(self.wallet_name().to_owned())? != self.wallet_name()
            {
                return Err(invalid_wallet_record());
            }
            match self {
                Self::Profile {
                    wallet_index,
                    accounts,
                    ..
                } => {
                    if *wallet_index != CITIZEN_WALLET_INDEX || accounts.len() > MAX_WALLET_ACCOUNTS {
                        return Err(invalid_wallet_record());
                    }
                    for account in accounts {
                        account.validate_shape()?;
                    }
                }
                Self::Account {
                    wallet_index,
                    cc58_address,
                    ..
                } => {
                    if *wallet_index < FIRST_COLD_WALLET_INDEX || cc58_address.len() > 128 {
                        return Err(invalid_wallet_record());
                    }
                }
            }
            Ok(())
        }
        pub fn wallet_index(&self) -> u32 {
            match self {
                Self::Profile { wallet_index, .. } | Self::Account { wallet_index, .. } => {
                    *wallet_index
                }
            }
        }
        pub fn wallet_name(&self) -> &str {
            match self {
                Self::Profile { wallet_name, .. } => wallet_name,
                Self::Account { name, .. } => name,
            }
        }
        pub fn account_id(&self) -> AccountId32 {
            match self {
                Self::Profile {
                    master_account_id, ..
                } => *master_account_id,
                Self::Account { account_id, .. } => *account_id,
            }
        }
        pub fn sign_mode(&self) -> &str {
            match self {
                Self::Profile { sign_mode, .. } | Self::Account { sign_mode, .. } => sign_mode,
            }
        }
        pub fn mode_is_invalid(&self) -> bool {
            !matches!(self.sign_mode(), "hot" | "cold")
        }
        /// 仅投影原文的已知模式供宿主展示；异常记录仍不进入普通签名目录。 / Only the known mode of the original text is projected for display by the host; abnormal records are still not included in the ordinary signature directory.
        pub fn known_sign_mode(&self) -> Option<WalletSignMode> {
            match self.sign_mode() {
                "hot" => Some(WalletSignMode::Hot),
                "cold" => Some(WalletSignMode::Cold),
                _ => None,
            }
        }
        /// 公开关联清理只投影精确拥有的账户，不携带秘密引用或把CC58别名扩大成目标。 / Public association cleanup only projects exactly owned accounts, and does not carry secret references or expand the CC58 alias into the target.
        pub fn cleanup_targets(&self) -> ContractResult<(Vec<AccountId32>, bool)> {
            self.validate_shape()?;
            match self {
                Self::Profile { .. } => {
                    let refs = self.cleanup_refs()?;
                    let ids: BTreeSet<_> = refs.iter().copied().map(SecretRef::account_id).collect();
                    Ok((ids.into_iter().collect(), true))
                }
                Self::Account { account_id, .. } => Ok((vec![*account_id], false)),
            }
        }
        pub fn generation(&self) -> Option<VaultGeneration> {
            match self {
                Self::Profile { generation, .. } => Some(*generation),
                Self::Account { .. } => None,
            }
        }
        pub fn cc58_address(&self) -> Option<&str> {
            match self {
                Self::Account { cc58_address, .. } => Some(cc58_address),
                Self::Profile { accounts, .. } => {
                    accounts.iter().find(|account| account.account_id == self.account_id())
                        .map(|account| account.cc58_address.as_str())
                }
            }
        }

        /// 修复和普通解码共用原严格身份校验；本函数本身不授予合法模式或设备控制权。 / Repair and ordinary decoding share the original strict identity verification; this function itself does not grant legal mode or device control.
        pub fn validate_profile_identity(&self) -> ContractResult<WalletProfile> {
            self.validate_shape()?;
            let Self::Profile {
                wallet_index,
                wallet_name,
                generation,
                master_account_id,
                origin,
                created_at_millis,
                active_account_id,
                accounts,
                ..
            } = self
            else {
                return Err(invalid_wallet_record());
            };
            let accounts = accounts
                .iter()
                .map(WalletRecordAccount::validated)
                .collect::<ContractResult<Vec<_>>>()?;
            WalletProfile::try_new(
                *wallet_index,
                *generation,
                *master_account_id,
                *origin,
                *created_at_millis,
                *active_account_id,
                accounts,
            )?
            .try_with_wallet_name(wallet_name.clone())
        }
        pub fn validate_cold_identity(&self) -> ContractResult<ColdWalletAccount> {
            self.validate_shape()?;
            let Self::Account {
                wallet_index,
                account_id,
                cc58_address,
                name,
                created_at_millis,
                ..
            } = self
            else {
                return Err(invalid_wallet_record());
            };
            ColdWalletAccount::try_new(
                *wallet_index,
                *account_id,
                cc58_address.clone(),
                name.clone(),
                *created_at_millis,
            )
        }
        pub fn diagnostic_reason(&self) -> Option<WalletDiagnosticReason> {
            if self.validate_shape().is_err() {
                return Some(WalletDiagnosticReason::InvalidStructure);
            }
            if self.mode_is_invalid() {
                return Some(WalletDiagnosticReason::InvalidSignMode);
            }
            if self
                .cc58_address()
                .is_some_and(|address| !canonical_cc58(address,self.account_id()))
            {
                return Some(WalletDiagnosticReason::InvalidIdentity);
            }
            if let Self::Profile { accounts, .. } = self {
                if accounts.iter().any(|account| {
                    account.account_id != account.secret_ref.account_id()
                        || !canonical_cc58(&account.cc58_address,account.account_id)
                }) {
                    return Some(WalletDiagnosticReason::InvalidIdentity);
                }
            }
            let valid = match self {
                Self::Profile { sign_mode, .. } => {
                    sign_mode == "hot" && self.validate_profile_identity().is_ok()
                }
                Self::Account { sign_mode, .. } => {
                    sign_mode == "cold" && self.validate_cold_identity().is_ok()
                }
            };
            (!valid).then_some(WalletDiagnosticReason::InvalidStructure)
        }
        pub fn try_with_wallet_name(&self, value: &str) -> ContractResult<Self> {
            let value = normalize_wallet_account_name(value.to_owned())?;
            let mut next = self.clone();
            match &mut next {
                Self::Profile { wallet_name, .. } => *wallet_name = value,
                Self::Account { name, .. } => *name = value,
            }
            Ok(next)
        }

        /// 清理只接受同一完整wallet/generation的精确引用；展示地址损坏不允许改指其它秘密。 / Cleanup only accepts precise references to the same complete wallet/generation; display address damage is not allowed to refer to other secrets.
        pub fn cleanup_refs(&self) -> ContractResult<Vec<SecretRef>> {
            self.validate_shape()?;
            let Self::Profile {
                wallet_index,
                generation,
                accounts,
                ..
            } = self
            else {
                return Err(invalid_wallet_record());
            };
            let refs: Vec<_> = accounts.iter().map(|account| account.secret_ref).collect();
            validate_cleanup_refs(*wallet_index, *generation, &refs)?;
            if accounts.iter().any(|account| {
                account.secret_ref.wallet_index() != *wallet_index
                    || account.secret_ref.generation() != *generation
                    || account.secret_ref.account_id() != account.account_id
            }) {
                return Err(invalid_wallet_record());
            }
            Ok(refs)
        }
        pub fn account_ids(&self) -> BTreeSet<AccountId32> {
            let mut ids = BTreeSet::from([self.account_id()]);
            if let Some(address) = self.cc58_address() {
                if let Ok(account_id) = parse_registered_cc58(address) {
                    ids.insert(account_id);
                }
            }
            if let Self::Profile { accounts, .. } = self {
                for account in accounts {
                    ids.insert(account.account_id);
                    ids.insert(account.secret_ref.account_id());
                    if let Ok(account_id) = parse_registered_cc58(&account.cc58_address) {
                        ids.insert(account_id);
                    }
                }
            }
            ids
        }
        pub fn contains_account(&self, account_id: AccountId32) -> bool {
            self.account_ids().contains(&account_id)
        }
    }

    fn invalid_wallet_record() -> ContractError {
        ContractError::new(
            ContractErrorCode::InvalidArgument,
            "钱包记录边界或身份归属无效",
        )
    }

    /// 钱包公开事实、在途所有权和补偿队列的一次原子快照。 / An atomic snapshot of the wallet's public facts, in- transit ownership and compensation queue.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct WalletState {
        revision: u64,
        active_wallet_index: Option<u32>,
        profile: Option<WalletProfile>,
        cold_accounts: Vec<ColdWalletAccount>,
        diagnostics: Vec<WalletRecord>,
        ordered_account_ids: Vec<AccountId32>,
        next_cold_wallet_index: u32,
        provisioning: Option<WalletProvisioningPlan>,
        cleanup: Option<WalletCleanupPlan>,
        cleanup_queue: Vec<WalletCleanupPlan>,
    }

    impl WalletState {
        /// 目录可以展示损坏槽；结构合法的外网地址不能进入当前实例。 / The catalog may display corrupted slots; even a structurally valid foreign-network address must not enter the current instance.
        pub(crate) fn require_network(&self,prefix:u16)->ContractResult<()> {
            let check=|address:&str| {
                if cc58_network(address).is_ok_and(|(_,p)|p!=prefix) {
                    Err(ContractError::new(ContractErrorCode::Integrity,"钱包记录属于其他网络"))
                } else {Ok(())}
            };
            if let Some(p)=&self.profile {for a in p.accounts(){check(a.cc58_address())?;}}
            for a in &self.cold_accounts {check(a.cc58_address())?;}
            for r in &self.diagnostics {
                if let Some(a)=r.cc58_address(){check(a)?;}
                if let WalletRecord::Profile{accounts,..}=r {for a in accounts {check(&a.cc58_address)?;}}
            }
            if let Some(p)=self.provisioning.as_ref().and_then(|p|p.previous_profile()) {for a in p.accounts(){check(a.cc58_address())?;}}
            Ok(())
        }
        pub const fn empty() -> Self {
            Self {
                revision: 0,
                active_wallet_index: None,
                profile: None,
                cold_accounts: Vec::new(),
                diagnostics: Vec::new(),
                ordered_account_ids: Vec::new(),
                next_cold_wallet_index: FIRST_COLD_WALLET_INDEX,
                provisioning: None,
                cleanup: None,
                cleanup_queue: Vec::new(),
            }
        }

        pub fn try_from_parts(
            revision: u64,
            profile: Option<WalletProfile>,
            provisioning: Option<WalletProvisioningPlan>,
            cleanup: Option<WalletCleanupPlan>,
            cleanup_queue: Vec<WalletCleanupPlan>,
        ) -> ContractResult<Self> {
            let ordered_account_ids = profile
                .as_ref()
                .map(|profile| {
                    profile
                        .accounts()
                        .iter()
                        .map(WalletAccount::account_id)
                        .collect()
                })
                .unwrap_or_default();
            Self::try_from_catalog_parts(
                revision,
                profile,
                Vec::new(),
                ordered_account_ids,
                FIRST_COLD_WALLET_INDEX,
                provisioning,
                cleanup,
                cleanup_queue,
            )
        }

        /// 重建完整钱包事实。该入口是宿主持久化解码和 Engine CAS 的唯一完整状态构造器。 / Rebuild the facts of the complete wallet. This entrance is the only complete state constructor for host persistent decoding and Engine CAS.
        #[allow(clippy::too_many_arguments)]
        pub fn try_from_catalog_parts(
            revision: u64,
            profile: Option<WalletProfile>,
            cold_accounts: Vec<ColdWalletAccount>,
            ordered_account_ids: Vec<AccountId32>,
            next_cold_wallet_index: u32,
            provisioning: Option<WalletProvisioningPlan>,
            cleanup: Option<WalletCleanupPlan>,
            cleanup_queue: Vec<WalletCleanupPlan>,
        ) -> ContractResult<Self> {
            validate_account_catalog(
                profile.as_ref(),
                &cold_accounts,
                &ordered_account_ids,
                next_cold_wallet_index,
            )?;
            if cleanup_queue.len() > 64 {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "cleanup queue 不得超过 64 项",
                ));
            }
            if provisioning.is_some() && cleanup.is_some() {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "provisioning 与 cleanup 不能同时取得钱包操作所有权",
                ));
            }

            let mut wallet_indices = BTreeSet::new();
            if let Some(profile) = profile.as_ref() {
                wallet_indices.insert(profile.wallet_index());
            }
            if let Some(plan) = provisioning.as_ref() {
                wallet_indices.insert(plan.wallet_index());
                let Some(target) = profile.as_ref() else {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "provisioning 必须携带本次操作的目标公开事实",
                    ));
                };
                if plan.wallet_index() != target.wallet_index()
                    || plan.generation() != target.generation()
                {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "provisioning 必须属于目标钱包生命周期",
                    ));
                }
                match plan.previous_profile() {
                    None => {
                        let target_refs: HashSet<_> = target
                            .accounts()
                            .iter()
                            .map(WalletAccount::secret_ref)
                            .collect();
                        let planned_refs: HashSet<_> = plan.secret_refs().iter().copied().collect();
                        if !plan.delete_wallet_key_on_rollback() || planned_refs != target_refs {
                            return Err(ContractError::new(
                                ContractErrorCode::InvalidArgument,
                                "新钱包 provisioning 必须拥有全部目标秘密并在回滚时删除钱包密钥",
                            ));
                        }
                    }
                    Some(previous) => {
                        if plan.delete_wallet_key_on_rollback()
                            || !profile_is_exact_subset(previous, target)
                        {
                            return Err(ContractError::new(
                                ContractErrorCode::InvalidArgument,
                                "追加账户 provisioning 的前态必须是目标 profile 的严格前缀",
                            ));
                        }
                        let previous_owners: HashSet<_> = previous
                            .accounts()
                            .iter()
                            .map(|account| account.secret_ref().owner())
                            .collect();
                        let added_refs: HashSet<_> = target
                            .accounts()
                            .iter()
                            .filter(|account| !previous_owners.contains(&account.secret_ref().owner()))
                            .map(WalletAccount::secret_ref)
                            .collect();
                        let planned_refs: HashSet<_> = plan.secret_refs().iter().copied().collect();
                        if planned_refs != added_refs {
                            return Err(ContractError::new(
                                ContractErrorCode::InvalidArgument,
                                "追加账户 provisioning 必须精确拥有新增账户秘密",
                            ));
                        }
                    }
                }
            }
            if let Some(plan) = cleanup.as_ref() {
                wallet_indices.insert(plan.wallet_index());
                if profile.is_none() && !plan.delete_wallet_key() {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "整钱包删除计划必须清理钱包硬件密钥",
                    ));
                }
                if profile
                    .as_ref()
                    .is_some_and(|profile| !cleanup_can_coexist_with_profile(plan, profile))
                {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "活动 cleanup 不得指向现存公开账户或钱包密钥",
                    ));
                }
            }
            for plan in &cleanup_queue {
                wallet_indices.insert(plan.wallet_index());
            }
            if wallet_indices.len() > 1 {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "一个 WalletState 不得混合不同 wallet index",
                ));
            }

            let mut operation_ids = HashSet::new();
            let mut accepted_cleanup = Vec::new();
            if let Some(plan) = provisioning.as_ref() {
                operation_ids.insert(*plan.operation_id());
            }
            if let Some(plan) = cleanup.as_ref() {
                if !operation_ids.insert(*plan.operation_id()) {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "钱包操作所有权标识不得重复",
                    ));
                }
                accepted_cleanup.push(plan);
            }
            for plan in &cleanup_queue {
                if !operation_ids.insert(*plan.operation_id()) {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "钱包在途操作与补偿队列的 operation id 必须唯一",
                    ));
                }
                if profile
                    .as_ref()
                    .is_some_and(|profile| !cleanup_can_coexist_with_profile(plan, profile))
                {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "cleanup queue 不得指向现存公开账户或钱包密钥",
                    ));
                }
                if accepted_cleanup
                    .iter()
                    .any(|accepted| cleanup_plans_overlap(accepted, plan))
                {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "cleanup 计划不得重复拥有相同物理清理目标",
                    ));
                }
                accepted_cleanup.push(plan);
            }

            Ok(Self {
                revision,
                active_wallet_index: None,
                profile,
                cold_accounts,
                diagnostics: Vec::new(),
                ordered_account_ids,
                next_cold_wallet_index,
                provisioning,
                cleanup,
                cleanup_queue,
            })
        }

        /// 将原槽中的异常记录附着到同一快照；禁止把合法记录复制成第二目录。 / Attach the abnormal records in the original slot to the same snapshot; it is forbidden to copy legal records into the second directory.
        pub fn try_with_diagnostics(&self, mut diagnostics: Vec<WalletRecord>) -> ContractResult<Self> {
            if diagnostics.len() > MAX_COLD_WALLET_ACCOUNTS + 1 {
                return Err(invalid_wallet_record());
            }
            let cold_count = self.cold_accounts.len()
                + diagnostics
                    .iter()
                    .filter(|record| matches!(record, WalletRecord::Account { .. }))
                    .count();
            if cold_count > MAX_COLD_WALLET_ACCOUNTS || diagnostics.len() > MAX_COLD_WALLET_ACCOUNTS + 1
            {
                return Err(invalid_wallet_record());
            }
            let mut indices: BTreeSet<_> = self
                .profile
                .iter()
                .map(WalletProfile::wallet_index)
                .chain(
                    self.cold_accounts
                        .iter()
                        .map(ColdWalletAccount::wallet_index),
                )
                .collect();
            let mut accounts: BTreeSet<_> = self
                .profile
                .iter()
                .flat_map(WalletProfile::accounts)
                .map(WalletAccount::account_id)
                .chain(self.cold_accounts.iter().map(ColdWalletAccount::account_id))
                .collect();
            for record in &diagnostics {
                record.validate_shape()?;
                if record.diagnostic_reason().is_none()
                    || !indices.insert(record.wallet_index())
                    || (matches!(record, WalletRecord::Account { .. })
                        && record.wallet_index() >= self.next_cold_wallet_index)
                {
                    return Err(invalid_wallet_record());
                }
                let record_accounts = record.account_ids();
                if record_accounts
                    .iter()
                    .any(|account| accounts.contains(account))
                {
                    return Err(invalid_wallet_record());
                }
                accounts.extend(record_accounts);
                if let Some(generation) = record.generation() {
                    // 异常热槽也不能与在途写入/清理争夺同一生命周期；这种状态无法局部修复。 / The abnormal hot slot cannot compete for the same lifecycle as the in-way write/cleanup; this state cannot be partially repaired.
                    if self.provisioning.is_some()
                        || self
                            .cleanup
                            .iter()
                            .chain(self.cleanup_queue.iter())
                            .any(|plan| plan.generation() == generation)
                    {
                        return Err(invalid_wallet_record());
                    }
                }
            }
            diagnostics.sort_by_key(WalletRecord::wallet_index);
            let mut next = self.clone();
            next.diagnostics = diagnostics;
            if next
                .active_wallet_index
                .is_some_and(|index| !next.contains_wallet(index))
            {
                return Err(ContractError::new(
                    ContractErrorCode::NotFound,
                    "付款钱包不存在",
                ));
            }
            Ok(next)
        }
        pub fn diagnostics(&self) -> &[WalletRecord] {
            &self.diagnostics
        }
        pub fn diagnostic(&self, wallet_index: u32) -> Option<&WalletRecord> {
            self.diagnostics
                .iter()
                .find(|record| record.wallet_index() == wallet_index)
        }
        pub fn diagnostic_for_account(&self, account_id: AccountId32) -> Option<&WalletRecord> {
            self.diagnostics
                .iter()
                .find(|record| record.contains_account(account_id))
        }
        pub fn has_hot_wallet_record(&self) -> bool {
            self.profile.is_some()
                || self
                    .diagnostics
                    .iter()
                    .any(|record| matches!(record, WalletRecord::Profile { .. }))
        }

        /// 付款钱包选择与全局默认账户、热钱包内部当前账户完全独立。 / The payment wallet selection is completely independent of the global default account and the internal current account of the hot wallet.
        pub const fn active_wallet_index(&self) -> Option<u32> {
            self.active_wallet_index
        }

        /// 从完整目录恢复/改变已选钱包，只接受当前存在的索引，不修改修订或账户顺序。 / Restore/change the selected wallet from the complete directory, only accept the current index, and do not modify the revision or account order.
        pub fn try_with_active_wallet(&self, wallet_index: Option<u32>) -> ContractResult<Self> {
            if wallet_index.is_some_and(|index| !self.contains_wallet(index)) {
                return Err(ContractError::new(
                    ContractErrorCode::NotFound,
                    "付款钱包不存在",
                ));
            }
            let mut next = self.clone();
            next.active_wallet_index = wallet_index;
            Ok(next)
        }

        pub fn contains_wallet(&self, wallet_index: u32) -> bool {
            self.profile
                .as_ref()
                .is_some_and(|profile| profile.wallet_index() == wallet_index)
                || self.cold_account_by_index(wallet_index).is_some()
                || self.diagnostic(wallet_index).is_some()
        }

        /// 原删除交互选择剩余最后一个钱包，不按账户排序或冷热优先级重新定义。 / The original deletion interaction selects the remaining last wallet, which is not sorted by account or redefined by hot and cold priority.
        pub fn last_wallet_index(&self) -> Option<u32> {
            self.profile
                .iter()
                .map(WalletProfile::wallet_index)
                .chain(
                    self.cold_accounts
                        .iter()
                        .map(ColdWalletAccount::wallet_index),
                )
                .chain(self.diagnostics.iter().map(WalletRecord::wallet_index))
                .max()
        }

        pub const fn revision(&self) -> u64 {
            self.revision
        }

        pub fn profile(&self) -> Option<&WalletProfile> {
            self.profile.as_ref()
        }

        pub fn cold_accounts(&self) -> &[ColdWalletAccount] {
            &self.cold_accounts
        }

        /// 热、冷账户共享的稳定顺序；第一项是全局默认账户。 / The stable order of hot and cold account sharing; the first is the global default account.
        pub fn ordered_account_ids(&self) -> &[AccountId32] {
            &self.ordered_account_ids
        }

        pub const fn next_cold_wallet_index(&self) -> u32 {
            self.next_cold_wallet_index
        }

        pub fn default_account_id(&self) -> Option<AccountId32> {
            self.ordered_account_ids.first().copied()
        }

        pub fn cold_account_by_id(&self, account_id: AccountId32) -> Option<&ColdWalletAccount> {
            self.cold_accounts
                .iter()
                .find(|account| account.account_id() == account_id)
        }

        pub fn cold_account_by_index(&self, wallet_index: u32) -> Option<&ColdWalletAccount> {
            self.cold_accounts
                .iter()
                .find(|account| account.wallet_index() == wallet_index)
        }

        pub fn account_sign_mode(&self, account_id: AccountId32) -> Option<WalletSignMode> {
            if self
                .profile
                .as_ref()
                .is_some_and(|profile| profile.account_by_id(account_id).is_some())
            {
                Some(WalletSignMode::Hot)
            } else if self.cold_account_by_id(account_id).is_some() {
                Some(WalletSignMode::Cold)
            } else {
                None
            }
        }

        pub fn provisioning(&self) -> Option<&WalletProvisioningPlan> {
            self.provisioning.as_ref()
        }

        pub fn cleanup(&self) -> Option<&WalletCleanupPlan> {
            self.cleanup.as_ref()
        }

        pub fn cleanup_queue(&self) -> &[WalletCleanupPlan] {
            &self.cleanup_queue
        }
    }

    fn validate_account_catalog(
        profile: Option<&WalletProfile>,
        cold_accounts: &[ColdWalletAccount],
        ordered_account_ids: &[AccountId32],
        next_cold_wallet_index: u32,
    ) -> ContractResult<()> {
        if cold_accounts.len() > MAX_COLD_WALLET_ACCOUNTS
            || next_cold_wallet_index < FIRST_COLD_WALLET_INDEX
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "冷账户数量或下一个 wallet index 超出合同边界",
            ));
        }

        let cold_indices: BTreeSet<_> = cold_accounts
            .iter()
            .map(ColdWalletAccount::wallet_index)
            .collect();
        let cold_ids: BTreeSet<_> = cold_accounts
            .iter()
            .map(ColdWalletAccount::account_id)
            .collect();
        if cold_indices.len() != cold_accounts.len()
            || cold_ids.len() != cold_accounts.len()
            || cold_accounts.iter().any(|account| {
                account.wallet_index() < FIRST_COLD_WALLET_INDEX
                    || account.wallet_index() >= next_cold_wallet_index
            })
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "冷账户 wallet index 与 AccountId 必须唯一，且已分配 index 必须小于单调计数器",
            ));
        }

        let mut all_ids: BTreeSet<AccountId32> = profile
            .into_iter()
            .flat_map(WalletProfile::accounts)
            .map(WalletAccount::account_id)
            .collect();
        let hot_count = all_ids.len();
        all_ids.extend(cold_ids);
        if all_ids.len() != hot_count + cold_accounts.len() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "同一 AccountId 不得同时或重复存在于热钱包与冷账户",
            ));
        }

        let ordered_set: BTreeSet<_> = ordered_account_ids.iter().copied().collect();
        if ordered_set.len() != ordered_account_ids.len()
            || ordered_account_ids.len() != all_ids.len()
            || ordered_set != all_ids
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "orderedAccountIds 必须是全部热、冷账户 AccountId 的无重复精确排列",
            ));
        }
        Ok(())
    }

    /// 与已验证 钱包一致：追加账户只能在列表尾部扩展，既有 profile 字段与账户逐项不变。 / Consistent with the verified wallet: additional accounts can only be expanded at the end of the list, and the existing profile fields and accounts remain unchanged one by one.
    fn profile_is_exact_subset(previous: &WalletProfile, target: &WalletProfile) -> bool {
        previous.wallet_index() == target.wallet_index()
            && previous.wallet_name() == target.wallet_name()
            && previous.generation() == target.generation()
            && previous.master_account_id() == target.master_account_id()
            && previous.origin() == target.origin()
            && previous.created_at_millis() == target.created_at_millis()
            && previous.active_account_id() == target.active_account_id()
            && previous.accounts().len() < target.accounts().len()
            && previous
                .accounts()
                .iter()
                .zip(target.accounts())
                .all(|(left, right)| left == right)
    }

    fn cleanup_can_coexist_with_profile(cleanup: &WalletCleanupPlan, profile: &WalletProfile) -> bool {
        if cleanup.delete_wallet_key() && cleanup.generation() == profile.generation() {
            return false;
        }
        cleanup.secret_refs().iter().all(|secret_ref| {
            !profile.accounts().iter().any(|account| {
                secret_ref.generation() == profile.generation()
                    && secret_ref.owner() == account.secret_ref().owner()
                    && secret_ref.account_id() == account.account_id()
            })
        })
    }

    fn cleanup_plans_overlap(left: &WalletCleanupPlan, right: &WalletCleanupPlan) -> bool {
        if left == right || left.operation_id() == right.operation_id() {
            return true;
        }
        if left.delete_wallet_key()
            && right.delete_wallet_key()
            && left.generation() == right.generation()
        {
            return true;
        }
        let left_refs: HashSet<_> = left.secret_refs().iter().copied().collect();
        right
            .secret_refs()
            .iter()
            .any(|secret_ref| left_refs.contains(secret_ref))
    }

    /// Provisioning 期间只允许读取操作开始前已经提交的公开 profile。创建钱包的 / During the Provisioning period, only the public profile submitted before the start of the operation is allowed to be read. Create a wallet
    /// `previous_profile` 明确为 `None`；不能再回退到尚未完成密文写入与复核的目标 profile。 / `previous_profile` is clearly `None`; it can no longer be reverted to the target profile that has not completed the ciric writing and review.
    pub(crate) fn stable_profile(state: &WalletState) -> Option<WalletProfile> {
        match state.provisioning() {
            Some(plan) => plan.previous_profile().cloned(),
            None => state.profile().cloned(),
        }
    }

    // 钱包清理队列的业务容量同时约束持久编码与操作接纳。 / The business capacity of the wallet cleaning queue constrains persistent coding and operation acceptance at the same time.
    pub(crate) const MAX_CLEANUP_QUEUE: usize = 64;

    #[cfg(test)]
    mod tests {
        //! 验证公开账户、钱包目录、准确nonce及费用策略的强类型合同。 / Verify the strong type of contracts for public accounts, wallet catalogs, accurate nonce and cost strategies.

        use crate::wallet::model::citizen_cc58_address;
        use crate::chain::AccountId32;

        use crate::error::ContractResult;

        use crate::wallet::vault::SecretOwner;
        use crate::wallet::vault::SecretRef;
        use crate::wallet::vault::VaultGeneration;

        use crate::wallet::model::WalletAccount;
        use crate::wallet::model::WalletOrigin;
        use crate::wallet::model::WalletProfile;

        fn value_or_panic<T>(result: ContractResult<T>) -> T {
            match result {
                Ok(value) => value,
                Err(error) => panic!("合同调用失败: {error}"),
            }
        }

        fn wallet_account(index: u32, account_byte: u8, owner_byte: u8) -> WalletAccount {
            let account_id = AccountId32::from_bytes([account_byte; 32]);
            value_or_panic(WalletAccount::try_new(
                index,
                account_id,
                SecretRef::account_mini_secret(
                    0,
                    VaultGeneration::from_bytes([1; 16]),
                    SecretOwner::from_bytes([owner_byte; 16]),
                    account_id,
                ),
                citizen_cc58_address(account_id, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()),
                format!("账户 {index}"),
                100 + u64::from(index),
            ))
        }

        #[test]
        fn wallet_profile_rebuild_helpers_preserve_identity_and_delete_only_children() {
            let master = AccountId32::from_bytes([1; 32]);
            let child = AccountId32::from_bytes([2; 32]);
            let profile = value_or_panic(WalletProfile::try_new(
                0,
                VaultGeneration::from_bytes([1; 16]),
                master,
                WalletOrigin::Created,
                100,
                master,
                vec![wallet_account(0, 1, 3), wallet_account(2, 2, 4)],
            ));
            assert_eq!(
                profile.account_by_index(2).map(WalletAccount::account_id),
                Some(child)
            );

            let active = value_or_panic(profile.try_with_active_account(child));
            assert_eq!(active.active_account_id(), child);
            let renamed = value_or_panic(active.try_with_account_name(child, "  一二三四五六七八九十  "));
            assert_eq!(
                renamed.account_by_id(child).map(WalletAccount::name),
                Some("一二三四五六七八九十")
            );

            let (remaining, removed) = value_or_panic(renamed.try_without_child_account(child));
            assert_eq!(removed.account_id(), child);
            assert_eq!(remaining.active_account_id(), master);
            assert_eq!(remaining.accounts().len(), 1);
            assert!(remaining.try_without_child_account(master).is_err());
            assert!(remaining.try_with_account_name(master, " ").is_err());
            assert!(remaining
                .try_with_account_name(master, "中".repeat(11))
                .is_err());
            for control in ['\u{001c}', '\u{001f}', '\u{007f}', '\u{009f}'] {
                assert!(remaining
                    .try_with_account_name(master, format!("账户{control}"))
                    .is_err());
            }
        }

        #[test]
        fn wallet_profile_allows_two_algorithms_at_one_index_but_keeps_account_ids_unique() {
            let master = AccountId32::from_bytes([1; 32]);
            let build = |accounts| {
                WalletProfile::try_new(
                    0,
                    VaultGeneration::from_bytes([1; 16]),
                    master,
                    WalletOrigin::Created,
                    100,
                    master,
                    accounts,
                )
            };
            let accounts = vec![wallet_account(0, 1, 3), wallet_account(0, 2, 4)];
            assert!(build(accounts.clone()).is_ok());
            let mut three = accounts.clone();
            three.push(wallet_account(0, 5, 6));
            assert!(build(three).is_err());
            let duplicate = vec![accounts[0].clone(), accounts[0].clone()];
            assert!(build(duplicate).is_err());
        }
    }

    pub(crate) async fn current_account(
        prefix:u16,
        profiles: &dyn crate::store::contract::WalletProfileStore,
        account_id: AccountId32,
        expected: Option<(VaultGeneration, crate::wallet::vault::SecretOwner)>,
    ) -> Result<(WalletProfile, WalletAccount), crate::error::EngineError> {
        let state = profiles.load().await?;
        state.require_network(prefix)?;
        let profile =
            stable_profile(&state).ok_or_else(|| crate::error::EngineError::contract(ContractErrorCode::NotFound, "钱包不存在"))?;
        let account = profile
            .account_by_id(account_id)
            .cloned()
            .ok_or_else(|| crate::error::EngineError::contract(ContractErrorCode::NotFound, "账户不存在"))?;
        if let Some((generation, owner)) = expected {
            if profile.generation() != generation || account.secret_ref().owner() != owner {
                return Err(crate::error::EngineError::contract(ContractErrorCode::Conflict,"签名账户 generation/owner 已改变"));
            }
        }
        Ok((profile, account))
    }


    #[cfg(test)]
    mod chain_prefix_tests {
        use super::*;

        #[test]
        fn bundled_country_address_uses_the_packaged_prefix() {
            let account = AccountId32::from_bytes([7; 32]);
            let prefix = crate::chain::assets::network("CN").unwrap().config.cc58_prefix;
            let address = citizen_cc58_address(account, crate::chain::assets::network("CN").unwrap().config.cc58_prefix());
            assert_eq!(address, cc58_address_with_prefix(account, prefix));
            assert_eq!(parse_citizen_cc58_address(&address, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()).unwrap(), account);
            let other = cc58_address_with_prefix(account, if prefix == 1 { 2 } else { 1 });
            assert!(parse_citizen_cc58_address(&other, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()).is_err());
        }

        #[test]
        fn country_prefixes_use_canonical_short_and_long_wire_forms() {
            let account = AccountId32::from_bytes([7; 32]);
            for prefix in [1, 42, 63, 64, 1000, 16383] {
                let address = cc58_address_with_prefix(account, prefix);
                assert_eq!(parse_cc58_with_prefix(&address, prefix).unwrap(), account);
                assert!(parse_cc58_with_prefix(&address, if prefix == 1 { 2 } else { 1 }).is_err());
                assert_eq!(bs58::decode(&address).into_vec().unwrap().len(), if prefix < 64 { 35 } else { 36 });
            }
            assert_eq!(cc58_prefix_bytes(42), vec![42]);
        }
    }
}
pub mod vault {
    //! 定义金库、秘密引用和受控秘密缓冲区，并核对设备可用性。 / Define vaults, secret references and controlled secret buffers, and check the availability of the device.

    #![forbid(unsafe_code)]

    // 系统金库和 Rust 受控秘密缓冲区合同。 / System vault and Rust controlled secret buffer contract.

    use std::fmt;

    use zeroize::Zeroizing;

    use crate::chain::AccountId32;
    use crate::error::ContractError;
    use crate::error::ContractErrorCode;
    use crate::ContractFuture;
    use crate::error::ContractResult;

    /// 只能保存在热钱包中的账户 child mini-secret；本合同不增加第二套母种子持久化入口。 / The account child mini-secret can only be saved in the hot wallet; this contract does not add a second set of parent seed persistent access.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum SecretKind {
        AccountMiniSecret,
    }

    /// 每次钱包生命周期独占的 128 位硬件密钥 generation。 / 128-bit hardware key generation exclusive to each wallet lifecycle.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub struct VaultGeneration([u8; 16]);

    impl VaultGeneration {
        pub const fn from_bytes(bytes: [u8; 16]) -> Self {
            Self(bytes)
        }

        pub const fn as_bytes(&self) -> &[u8; 16] {
            &self.0
        }
    }

    /// 每个秘密槽不可复用的 128 位 owner。 / Each secret slot cannot be reused 128-bit owner.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub struct SecretOwner([u8; 16]);

    impl SecretOwner {
        pub const fn from_bytes(bytes: [u8; 16]) -> Self {
            Self(bytes)
        }

        pub const fn as_bytes(&self) -> &[u8; 16] {
            &self.0
        }
    }

    /// 一份账户秘密的完整、不可复用身份，也作为系统金库 AAD 的结构化输入。 / A complete, non-reusable identity of an account secret is also a structured input of the system vault AAD.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub struct SecretRef {
        wallet_index: u32,
        generation: VaultGeneration,
        owner: SecretOwner,
        account_id: AccountId32,
        kind: SecretKind,
    }

    impl SecretRef {
        pub const fn account_mini_secret(
            wallet_index: u32,
            generation: VaultGeneration,
            owner: SecretOwner,
            account_id: AccountId32,
        ) -> Self {
            Self {
                wallet_index,
                generation,
                owner,
                account_id,
                kind: SecretKind::AccountMiniSecret,
            }
        }

        pub const fn wallet_index(self) -> u32 {
            self.wallet_index
        }

        pub const fn generation(self) -> VaultGeneration {
            self.generation
        }

        pub const fn owner(self) -> SecretOwner {
            self.owner
        }

        pub const fn account_id(self) -> AccountId32 {
            self.account_id
        }

        pub const fn kind(self) -> SecretKind {
            self.kind
        }
    }

    /// 本类型拥有的一份 Rust 缓冲区会在析构时清零；它不承诺锁页、进程硬隔离或清除受信任闭包另行产生的副本。 / A Rust buffer owned by this type will be cleared at the time of deconstruction; it does not promise to lock the page, process hard isolation or clear the trusted closure to generate another copy.
    ///
    /// ```compile_fail
    /// use citizensdk::wallet::vault::SecretBuffer;
    /// let secret = SecretBuffer::try_new(vec![7; 32]).unwrap();
    /// let copied = secret.clone();
    /// # let _ = copied;
    /// ```
    pub struct SecretBuffer {
        bytes: Zeroizing<Vec<u8>>,
    }

    impl SecretBuffer {
        pub fn try_new(bytes: Vec<u8>) -> ContractResult<Self> {
            if bytes.is_empty() {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "秘密缓冲区不能为空",
                ));
            }
            Ok(Self {
                bytes: Zeroizing::new(bytes),
            })
        }

        /// 只直接借给同步 Rust 闭包；本 API 不直接归还切片或普通 `Vec`。 / Only lend directly to the synchronous Rust closure; this API does not directly return the slice or ordinary `Vec`.
        ///
        /// 闭包实现仍属于受信任 Rust 边界，技术上可以复制输入，因此 provider 审查与后续 / The closure implementation still belongs to the trusted Rust boundary, and technically the input can be copied, so the provider review and follow-up
        /// C ABI 的不透明所有权同样是安全合同的一部分，不能把本方法描述成进程内硬隔离。 / The opaque ownership of C ABI is also part of the security contract, and this method cannot be described as in-process hard isolation.
        pub fn with_secret<T>(&self, operation: impl FnOnce(&[u8]) -> T) -> T {
            operation(self.bytes.as_slice())
        }
    }

    impl fmt::Debug for SecretBuffer {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("SecretBuffer([REDACTED])")
        }
    }

    /// 系统金库产生的密文信封；它不是秘密明文，可以交给专用密文仓储。 / The ciphertext envelope generated by the system vault; it is not a secret plaintext and can be handed over to the special ciphertext storage.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct EncryptedSecretEnvelope {
        format_version: u32,
        associated_data_digest: Hash32Bytes,
        ciphertext: Vec<u8>,
    }

    /// AAD 摘要使用独立类型，避免与区块哈希混用。 / AAD abstract uses independent types to avoid mixing with block hashes.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct Hash32Bytes([u8; 32]);

    impl Hash32Bytes {
        pub const fn from_bytes(bytes: [u8; 32]) -> Self {
            Self(bytes)
        }

        pub const fn as_bytes(&self) -> &[u8; 32] {
            &self.0
        }
    }

    impl EncryptedSecretEnvelope {
        pub fn try_new(
            format_version: u32,
            associated_data_digest: Hash32Bytes,
            ciphertext: Vec<u8>,
        ) -> ContractResult<Self> {
            if format_version == 0 || ciphertext.is_empty() {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "密文信封格式版本和正文必须有效",
                ));
            }
            Ok(Self {
                format_version,
                associated_data_digest,
                ciphertext,
            })
        }

        pub const fn format_version(&self) -> u32 {
            self.format_version
        }

        pub const fn associated_data_digest(&self) -> Hash32Bytes {
            self.associated_data_digest
        }

        pub fn ciphertext(&self) -> &[u8] {
            &self.ciphertext
        }
    }

    /// 当前设备上的系统金库能力事实。 / The fact of the system vault capacity on the current device.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum VaultAvailability {
        Available,
        NoStrongUserAuthentication,
        Unsupported,
        Unavailable,
    }

    /// 系统硬件/安全金库合同。它不能冒充 sr25519 签名器。 / System hardware/security vault contract. It cannot pretend to be a sr25519 signer.
    pub trait SecretVault: Send + Sync {
        fn availability(&self) -> ContractFuture<'_, VaultAvailability>;

        /// 对一次完整追加请求进行生物认证；不解封账户，不缓存成功，不修改金库密钥。 / Bio-authenticate a complete additional request; do not unblock the account, do not cache success, and do not modify the vault key.
        /// Core固定本次钱包与目标集合，并在认证后重新核对状态；平台仅回报真实认证终态。 / Core fixes the collection of wallets and targets, and rechecks the status after authentication; the platform only returns the real authentication final state.
        fn authorize_add_accounts(
            &self,
            provisioning_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()>;

        /// 仅新建/导入钱包在取得 provisioning 后调用；同一 generation 只允许原创建操作初始化。 / Only the new/import wallet is called after obtaining provisioning; the same generation is only allowed to initialize the original creation operation.
        /// 永久退休的 generation 不能复活；追加账户不得调用本方法。 / Permanently retired generation cannot be revived; additional accounts cannot call this method.
        fn ensure_wallet_key(
            &self,
            provisioning_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()>;

        /// 使用既有活动密钥，以完整 SecretRef 作为 AAD 保护秘密；成功后输入缓冲区结束生命周期。 / Use the existing active key and use the complete SecretRef as the AAD protection secret; after success, enter the buffer to end the lifecycle.
        /// Core 在封装前后核对本次 provisioning 对账户秘密的所有权；平台在持久锁内核对 / Core checks the ownership of account secrets this provisioning before and after encapsulation; the platform checks within the persistent lock.
        /// generation 与物理钥仍有效。缺钥或已退休必须失败，本方法不得初始化或重建密钥。 / Generation and the physical key are still valid. Missing keys or retired must fail, and this method shall not initialize or rebuild the key.
        fn seal(
            &self,
            provisioning_operation_id: [u8; 16],
            secret_ref: SecretRef,
            secret: SecretBuffer,
        ) -> ContractFuture<'_, EncryptedSecretEnvelope>;

        /// 解锁后的秘密只返回 Rust `SecretBuffer`，后续绑定层不得导出它。 / After unlocking, the secret only returns to Rust `SecretBuffer`, and the subsequent binding layer cannot export it.
        fn open(
            &self,
            secret_ref: SecretRef,
            envelope: EncryptedSecretEnvelope,
        ) -> ContractFuture<'_, SecretBuffer>;

        /// 检查同一钱包索引全部实际物理钥，不因代际退休就忽略尚未删除的钥。 / Check all the actual physical keys indexed by the same wallet, and do not ignore the keys that have not been deleted due to intergenerational retirement.
        /// 只返回存在性，不解锁/导出钥；无法完整查询时必须报错，不能猜测不存在。 / Only return the existence, do not unlock/export the key; when the complete query cannot be completed, it must report an error, and it cannot be guessed that it does not exist.
        fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool>;

        fn has_wallet_key(
            &self,
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, bool>;

        /// 删除必须幂等，并持久写入 generation 退休墓碑；只有整钱包删除或已取得所有权的 / Deletion must be idempotent and persist a generation-retirement tombstone; only whole-wallet deletion or an owned
        /// 补偿计划可以调用。墓碑必须先于返回成功落盘，使旧 `seal` 永远不能复活密钥。 / compensation plan may call this. Persist the tombstone before reporting success so an old `seal` can never revive the key.
        fn delete_wallet_key(
            &self,
            cleanup_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()>;
    }

    use crate::error::EngineError;

    pub(crate) async fn require_secure_device(vault: &dyn SecretVault) -> Result<(), EngineError> {
        match vault.availability().await? {
            VaultAvailability::Available => Ok(()),
            VaultAvailability::NoStrongUserAuthentication => Err(EngineError::contract(
                ContractErrorCode::AuthenticationRequired,
                "设备没有可用的强用户认证",
            )),
            VaultAvailability::Unsupported => Err(EngineError::contract(
                ContractErrorCode::Unsupported,
                "当前设备不支持 CitizenSDK 系统金库",
            )),
            VaultAvailability::Unavailable => Err(EngineError::contract(
                ContractErrorCode::Unavailable,
                "当前设备系统金库暂不可用",
            )),
        }
    }

    #[cfg(test)]
    mod tests {
        //! SecretBuffer、同步sr25519函数与SecretVault的隔离合同。 / SecretBuffer, synchronization sr25519 function and SecretVault's isolation contract.

        use std::collections::HashSet;
        use std::future::Future;
        use std::sync::Mutex;
        use std::task::Context;
        use std::task::Poll;
        use std::task::Waker;

        use crate::chain::AccountId32;

        use crate::ContractFuture;
        use crate::error::ContractResult;

        use crate::wallet::vault::EncryptedSecretEnvelope;
        use crate::wallet::vault::Hash32Bytes;
        use crate::wallet::vault::SecretBuffer;
        use crate::wallet::vault::SecretOwner;
        use crate::wallet::vault::SecretRef;
        use crate::wallet::vault::SecretVault;

        use crate::wallet::vault::VaultAvailability;
        use crate::wallet::vault::VaultGeneration;
        use crate::sign::SR25519_SIGNING_CONTEXT;

        fn block_on<F: Future>(future: F) -> F::Output {
            let waker = Waker::noop();
            let mut context = Context::from_waker(waker);
            let mut future = std::pin::pin!(future);
            loop {
                match future.as_mut().poll(&mut context) {
                    Poll::Ready(output) => return output,
                    Poll::Pending => std::thread::yield_now(),
                }
            }
        }

        fn value_or_panic<T>(result: ContractResult<T>) -> T {
            match result {
                Ok(value) => value,
                Err(error) => panic!("合同调用失败: {error}"),
            }
        }

        #[derive(Default)]
        struct FakeVault {
            keys: Mutex<HashSet<(u32, VaultGeneration)>>,
            query_error: Mutex<Option<crate::error::ContractErrorCode>>,
        }

        impl SecretVault for FakeVault {
            fn authorize_add_accounts(
                &self,
                _: [u8; 16],
                _: u32,
                _: VaultGeneration,
            ) -> ContractFuture<'_, ()> {
                panic!("此夹具不得执行追加认证")
            }
            fn ensure_wallet_key(
                &self,
                _: [u8; 16],
                wallet_index: u32,
                generation: VaultGeneration,
            ) -> ContractFuture<'_, ()> {
                Box::pin(async move {
                    self.keys
                        .lock()
                        .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                        .insert((wallet_index, generation));
                    Ok(())
                })
            }
            fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool> {
                Box::pin(async move {
                    if let Some(code) = *self
                        .query_error
                        .lock()
                        .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                    {
                        return Err(crate::error::ContractError::new(
                            code,
                            "合成金库查询失败",
                        ));
                    }
                    Ok(self
                        .keys
                        .lock()
                        .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                        .iter()
                        .any(|(index, _)| *index == wallet_index))
                })
            }

            fn availability(&self) -> ContractFuture<'_, VaultAvailability> {
                Box::pin(async { Ok(VaultAvailability::Available) })
            }

            fn seal(
                &self,
                _provisioning_operation_id: [u8; 16],
                secret_ref: SecretRef,
                secret: SecretBuffer,
            ) -> ContractFuture<'_, EncryptedSecretEnvelope> {
                Box::pin(async move {
                    if !self
                        .has_wallet_key(secret_ref.wallet_index(), secret_ref.generation())
                        .await?
                    {
                        return Err(crate::error::ContractError::new(
                            crate::error::ContractErrorCode::KeyInvalidated,
                            "合成密钥缺失",
                        ));
                    }
                    let ciphertext =
                        secret.with_secret(|bytes| bytes.iter().map(|byte| *byte ^ 0xaa).collect());
                    EncryptedSecretEnvelope::try_new(1, Hash32Bytes::from_bytes([3; 32]), ciphertext)
                })
            }

            fn open(
                &self,
                _secret_ref: SecretRef,
                envelope: EncryptedSecretEnvelope,
            ) -> ContractFuture<'_, SecretBuffer> {
                Box::pin(async move {
                    let plaintext = envelope
                        .ciphertext()
                        .iter()
                        .map(|byte| *byte ^ 0xaa)
                        .collect();
                    SecretBuffer::try_new(plaintext)
                })
            }

            fn has_wallet_key(
                &self,
                wallet_index: u32,
                generation: VaultGeneration,
            ) -> ContractFuture<'_, bool> {
                Box::pin(async move {
                    Ok(self
                        .keys
                        .lock()
                        .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                        .contains(&(wallet_index, generation)))
                })
            }

            fn delete_wallet_key(
                &self,
                _cleanup_operation_id: [u8; 16],
                wallet_index: u32,
                generation: VaultGeneration,
            ) -> ContractFuture<'_, ()> {
                Box::pin(async move {
                    self.keys
                        .lock()
                        .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                        .remove(&(wallet_index, generation));
                    Ok(())
                })
            }
        }

        #[test]
        fn secret_debug_is_redacted_and_direct_access_is_scoped_to_rust_closure() {
            let secret = value_or_panic(SecretBuffer::try_new(b"secret-never-print".to_vec()));
            let debug = format!("{secret:?}");
            assert_eq!(debug, "SecretBuffer([REDACTED])");
            assert!(!debug.contains("secret-never-print"));
            assert_eq!(secret.with_secret(<[u8]>::len), 18);
        }

        #[test]
        fn vault_secret_is_borrowed_only_by_real_substrate_crypto() {
            assert_eq!(SR25519_SIGNING_CONTEXT, b"substrate");

            let vault: Box<dyn SecretVault> = Box::new(FakeVault::default());
            let generation = VaultGeneration::from_bytes([1; 16]);
            let secret_ref = SecretRef::account_mini_secret(
                0,
                generation,
                SecretOwner::from_bytes([2; 16]),
                AccountId32::from_bytes([4; 32]),
            );

            assert_eq!(
                value_or_panic(block_on(vault.availability())),
                VaultAvailability::Available
            );
            let secret = value_or_panic(SecretBuffer::try_new(vec![7; 32]));
            value_or_panic(block_on(vault.ensure_wallet_key([9; 16], 0, generation)));
            let envelope = value_or_panic(block_on(vault.seal([9; 16], secret_ref, secret)));
            let unlocked = value_or_panic(block_on(vault.open(secret_ref, envelope)));
            let public_key = value_or_panic(crate::sign::public_key(&unlocked));
            let signature = value_or_panic(crate::sign::sign(&unlocked, b"payload".to_vec()));
            assert!(value_or_panic(crate::sign::verify(
                public_key,
                b"payload".to_vec(),
                signature,
            )));
        }

        #[test]
        fn wallet_key_presence_covers_all_generations_and_propagates_query_failure() {
            use crate::error::ContractErrorCode;
            let vault = FakeVault::default();
            let first = VaultGeneration::from_bytes([1; 16]);
            let second = VaultGeneration::from_bytes([2; 16]);
            assert!(!value_or_panic(block_on(vault.has_any_wallet_key(7))));
            vault
                .keys
                .lock()
                .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                .extend([(7, first), (7, second), (u32::MAX, first)]);
            assert!(value_or_panic(block_on(vault.has_any_wallet_key(7))));
            assert!(!value_or_panic(block_on(vault.has_any_wallet_key(8))));
            value_or_panic(block_on(vault.delete_wallet_key([3; 16], 7, first)));
            assert!(value_or_panic(block_on(vault.has_any_wallet_key(7))));
            value_or_panic(block_on(vault.delete_wallet_key([4; 16], 7, second)));
            assert!(!value_or_panic(block_on(vault.has_any_wallet_key(7))));
            assert!(value_or_panic(block_on(vault.has_any_wallet_key(u32::MAX))));
            for code in [
                ContractErrorCode::Unsupported,
                ContractErrorCode::PermissionDenied,
                ContractErrorCode::AuthenticationCancelled,
            ] {
                *vault
                    .query_error
                    .lock()
                    .unwrap_or_else(|_| panic!("合成测试锁不可用")) = Some(code);
                assert!(block_on(vault.has_any_wallet_key(7)).is_err());
            }
        }
    }
}
#[allow(unsafe_code)]
pub(crate) mod host {
    //! 桥接真实系统金库回调，管理操作登记、借用和秘密字节所有权。 / Bridge actual system-vault callbacks, managing operation registration, borrowing, and ownership of secret bytes.

    // 桥接系统金库异步C回调，校验结果并管理宿主操作及秘密字节所有权。 / Bridge system vault asynchronous C callback, check results and manage host operation and secret byte ownership.

    use std::collections::hash_map::Entry;

    use std::collections::HashMap;

    use std::ffi::c_void;

    use std::sync::atomic::AtomicU64;

    use std::sync::atomic::Ordering;

    use std::sync::Arc;

    use std::sync::Mutex;

    use std::sync::OnceLock;

    use crate::error::ContractError;

    use crate::error::ContractErrorCode;

    use crate::ContractFuture;

    use crate::wallet::vault::EncryptedSecretEnvelope;

    use crate::wallet::vault::Hash32Bytes;

    use crate::wallet::vault::SecretBuffer;

    use crate::wallet::vault::SecretKind;

    use crate::wallet::vault::SecretRef;

    use crate::wallet::vault::SecretVault;

    use crate::wallet::vault::VaultAvailability;

    use crate::wallet::vault::VaultGeneration;

    use aes_gcm::aead::Aead;

    use aes_gcm::aead::KeyInit;

    use aes_gcm::aead::Payload;

    use aes_gcm::Aes256Gcm;

    use aes_gcm::Nonce;

    use futures_channel::oneshot;

    use sha2::Digest;

    use sha2::Sha256;

    use zeroize::Zeroize;

    use zeroize::Zeroizing;

    use crate::abi::value::CitizenSdkBytesView;

    use crate::abi::value::CitizenSdkErrorCode;

    use crate::abi::value::{CITIZENSDK_HOST_DEK_BYTES, CitizenSdkMutableBytesView, CitizenSdkHostVaultAvailability, CitizenSdkHostBytesKind, CitizenSdkHostId128, CitizenSdkHostWalletKeyRefV1, CitizenSdkHostStatusResultV1, CitizenSdkHostBoolResultV1, CitizenSdkHostVaultAvailabilityResultV1, CitizenSdkHostBytesResultV1, CitizenSdkHostStatusCompletionV1, CitizenSdkHostBoolCompletionV1, CitizenSdkHostVaultAvailabilityCompletionV1, CitizenSdkHostBytesCompletionV1, CitizenSdkHostSecretVaultV1, HostProviderError, decode_host_error_code, validate_secret_vault_v1, validate_status_result_v1, validate_bool_result_v1, validate_vault_availability_result_v1, validate_bytes_result_v1, validate_mutable_dek_view};

    // ------------------------------------------------------------------------ 生产桥梁。 完成回调使用进程全局64位令牌 注册表，永不取消引用`sdk_context`，消除实例指向器 UAF当主机在SDK期货被取消后完成时。
    // -------------------------------------------------------------------------
    // Production bridge. Completion callbacks use a process-global 64-bit token
    // registry and never dereference `sdk_context`, eliminating instance-pointer
    // UAF when a host completes after an SDK future was cancelled.

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum PendingKind {
        Status,
        Bool,
        VaultAvailability,
        WrappedDek,
        UnwrappedDek,
    }

    enum HostCompletion {
        Status(CitizenSdkErrorCode),
        Bool(CitizenSdkErrorCode, bool),
        VaultAvailability(CitizenSdkErrorCode, Option<CitizenSdkHostVaultAvailability>),
        WrappedDek(CitizenSdkErrorCode, Option<Vec<u8>>),
        UnwrappedDek(CitizenSdkErrorCode, Zeroizing<Vec<u8>>),
    }

    struct PendingHostOperation {
        owner_id: u64,
        kind: PendingKind,
        sender: oneshot::Sender<Result<HostCompletion, ContractError>>,
        secret_buffer: Option<Zeroizing<Vec<u8>>>,
    }

    #[derive(Default)]
    struct HostOperationRegistry {
        pending: HashMap<u64, PendingHostOperation>,
        /// 完成操作已原子领取此操作，但回调尚未返回。destroy 必须将此阶段计入未完成工作，因为回调仍在执行 SDK 代码，也可能继续复制宿主内存。
        /// A completion has atomically claimed this operation but its callback has
        /// not returned yet. Destroy must count this phase as outstanding because
        /// the callback still executes SDK code and may still copy host memory.
        completing: HashMap<u64, u64>,
    }

    static NEXT_HOST_OWNER_ID: AtomicU64 = AtomicU64::new(1);
    static NEXT_HOST_OPERATION_ID: AtomicU64 = AtomicU64::new(1);
    static HOST_OPERATIONS: OnceLock<Mutex<HostOperationRegistry>> = OnceLock::new();

    fn host_operations() -> &'static Mutex<HostOperationRegistry> {
        HOST_OPERATIONS.get_or_init(|| Mutex::new(HostOperationRegistry::default()))
    }

    fn next_global_id(counter: &AtomicU64, message: &'static str) -> Result<u64, ContractError> {
        counter
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                value.checked_add(1).filter(|next| *next != 0)
            })
            .map_err(|_| ContractError::new(ContractErrorCode::Internal, message))
    }

    fn reserve_host_operation(
        owner_id: u64,
        kind: PendingKind,
        secret_buffer: Option<Zeroizing<Vec<u8>>>,
    ) -> Result<
        (
            u64,
            oneshot::Receiver<Result<HostCompletion, ContractError>>,
        ),
        ContractError,
    > {
        let operation_id = next_global_id(
            &NEXT_HOST_OPERATION_ID,
            "host operation id space is exhausted",
        )?;
        let (sender, receiver) = oneshot::channel();
        let mut registry = host_operations().lock().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation registry is poisoned",
            )
        })?;
        if registry.completing.contains_key(&operation_id) {
            return Err(ContractError::new(
                ContractErrorCode::Internal,
                "host operation id collided with an active completion",
            ));
        }
        match registry.pending.entry(operation_id) {
            Entry::Vacant(entry) => {
                entry.insert(PendingHostOperation {
                    owner_id,
                    kind,
                    sender,
                    secret_buffer,
                });
            }
            Entry::Occupied(_) => {
                return Err(ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation id collided with a pending operation",
                ));
            }
        }
        Ok((operation_id, receiver))
    }

    fn operation_token(operation_id: u64) -> *mut c_void {
        operation_id as usize as *mut c_void
    }

    fn token_operation_id(context: *mut c_void) -> u64 {
        context as usize as u64
    }

    fn reject_host_operation(operation_id: u64) -> Result<(), ContractError> {
        let removed = host_operations()
            .lock()
            .map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation registry is poisoned",
                )
            })?
            .pending
            .remove(&operation_id);
        if removed.is_none() {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "host completed an operation and then rejected its dispatch",
            ));
        }
        Ok(())
    }

    fn settle_production_dispatch(operation_id: u64, status: i32) -> Result<(), ContractError> {
        match decode_host_error_code(status) {
            Ok(CitizenSdkErrorCode::Ok) => Ok(()),
            Ok(code) => {
                reject_host_operation(operation_id)?;
                Err(host_error(code, "host rejected CitizenSDK operation"))
            }
            Err(error) => {
                // 未知的同步整数仍然是接受前的拒绝： 在显示他们稳定的INTERNAL地图之前删除预订。
                // Unknown synchronous integers are still rejection-before-acceptance:
                // remove the reservation before surfacing their stable INTERNAL map.
                reject_host_operation(operation_id)?;
                Err(host_provider_contract_error(error))
            }
        }
    }

    async fn await_host_completion(
        receiver: oneshot::Receiver<Result<HostCompletion, ContractError>>,
    ) -> Result<HostCompletion, ContractError> {
        receiver.await.map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host completion channel closed before exactly-once completion",
            )
        })?
    }

    fn complete_host_operation(
        operation_id: u64,
        actual_kind: PendingKind,
        build: impl FnOnce(PendingKind, Option<Zeroizing<Vec<u8>>>) -> Result<HostCompletion, ContractError>,
    ) {
        let Some(mut claim) = claim_host_operation(operation_id) else {
            // 重复的、拒绝的延迟和未知的完成会被忽略 不去引用任何实例拥有的指针。
            // Duplicate, late-after-rejection, and unknown completions are ignored
            // without dereferencing any instance-owned pointer.
            return;
        };
        let Some(entry) = claim.entry.take() else {
            // `claim_host_operation` 使用一个条目构造此 guard。保持回调边界不发生 panic；若未来内部修改破坏该不变量，应直接拒绝。
            // `claim_host_operation` constructs this guard with an entry. Keep the
            // callback boundary panic-free and fail closed if that invariant is
            // ever broken by a future internal change.
            return;
        };
        let completion = if pending_kinds_match(entry.kind, actual_kind) {
            build(entry.kind, entry.secret_buffer)
        } else {
            Err(ContractError::new(
                ContractErrorCode::Integrity,
                "host completion kind does not match the accepted operation",
            ))
        };
        let _ = entry.sender.send(completion);
        // `claim` 在校验、复制宿主内存与交付结果期间一直存活。其 Drop 是线性化点，经过此点 destroy 才能不再把当前回调计入未完成工作。
        // `claim` remains alive through validation, host-memory copying and result
        // delivery. Its Drop is the linearization point at which destroy may stop
        // counting this callback as outstanding.
    }

    struct ClaimedHostOperation {
        operation_id: u64,
        owner_id: u64,
        entry: Option<PendingHostOperation>,
    }

    impl Drop for ClaimedHostOperation {
        fn drop(&mut self) {
            if let Ok(mut registry) = host_operations().lock() {
                let removed = registry.completing.remove(&self.operation_id);
                debug_assert_eq!(removed, Some(self.owner_id));
            }
        }
    }

    /// 以原子方式将一个操作从待定状态移动到正在进行的回调。 这 保留精确一次的索赔，同时关闭销毁/删除回调间隙。
    /// Atomically moves one operation from pending to callback-in-progress. This
    /// preserves exactly-once claim while closing the destroy/remove callback gap.
    fn claim_host_operation(operation_id: u64) -> Option<ClaimedHostOperation> {
        let mut registry = host_operations().lock().ok()?;
        let entry = registry.pending.remove(&operation_id)?;
        let owner_id = entry.owner_id;
        if registry.completing.contains_key(&operation_id) {
            // 单调递增 ID 使此情况不可达；若发现注册表损坏，恢复 pending 事实并直接拒绝。
            // Monotonic IDs make this unreachable; restore the pending fact and
            // fail closed if registry corruption is ever observed.
            registry.pending.insert(operation_id, entry);
            return None;
        }
        registry.completing.insert(operation_id, owner_id);
        Some(ClaimedHostOperation {
            operation_id,
            owner_id,
            entry: Some(entry),
        })
    }

    const fn pending_kinds_match(expected: PendingKind, actual: PendingKind) -> bool {
        matches!(
            (expected, actual),
            (PendingKind::Status, PendingKind::Status)
                | (PendingKind::Bool, PendingKind::Bool)
                | (
                    PendingKind::VaultAvailability,
                    PendingKind::VaultAvailability
                )
                | (PendingKind::WrappedDek, PendingKind::WrappedDek)
                | (PendingKind::UnwrappedDek, PendingKind::UnwrappedDek)
        )
    }

    fn completion_guard(operation: impl FnOnce() + std::panic::UnwindSafe) {
        let _ = std::panic::catch_unwind(operation);
    }

    /// 在可以声明不相关的之前，拒绝交叉的非空完成 操作。 主机在派发时收到这两个值，并且必须将它们返回为 一对不可分割的身份。 此检查故意不执行注册 访问；延迟或恶意回调不能使用真正的令牌 另一个结果ID取消、完成或以其他方式观察该操作。
    /// Rejects a crossed non-null completion before it can claim an unrelated
    /// operation. The host receives both values at dispatch and must return them as
    /// one inseparable identity pair. This check deliberately performs no registry
    /// access; a late or malicious callback cannot use a real token together with
    /// another result ID to cancel, complete, or otherwise observe that operation.
    const fn completion_identity_matches(token: u64, result_operation_id: u64) -> bool {
        token == result_operation_id
    }

    unsafe extern "C" fn production_status_completion(
        sdk_context: *mut c_void,
        result: *const CitizenSdkHostStatusResultV1,
    ) {
        completion_guard(|| {
            let token = token_operation_id(sdk_context);
            if token == 0 {
                return;
            }
            if result.is_null() {
                complete_host_operation(token, PendingKind::Status, |_, _| {
                    Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "host status completion result is null",
                    ))
                });
                return;
            }
            // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
            let result = unsafe { *result };
            if !completion_identity_matches(token, result.host_operation_id) {
                return;
            }
            let kind = host_operations()
                .lock()
                .ok()
                .and_then(|registry| registry.pending.get(&token).map(|entry| entry.kind));
            let Some(kind @ (PendingKind::Status | PendingKind::UnwrappedDek)) = kind else {
                complete_host_operation(token, PendingKind::Status, |_, _| {
                    Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "host status completion reached the wrong operation kind",
                    ))
                });
                return;
            };
            complete_host_operation(token, kind, |expected, secret_buffer| {
                let code =
                    validate_status_result_v1(&result, token).map_err(host_provider_contract_error)?;
                match expected {
                    PendingKind::Status => Ok(HostCompletion::Status(code)),
                    PendingKind::UnwrappedDek => {
                        let buffer = secret_buffer.ok_or_else(|| {
                            ContractError::new(
                                ContractErrorCode::Internal,
                                "unwrap operation lost its Rust-owned DEK buffer",
                            )
                        })?;
                        Ok(HostCompletion::UnwrappedDek(code, buffer))
                    }
                    _ => Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "host status completion reached an incompatible operation",
                    )),
                }
            });
        });
    }

    unsafe extern "C" fn production_bool_completion(
        sdk_context: *mut c_void,
        result: *const CitizenSdkHostBoolResultV1,
    ) {
        completion_guard(|| {
            let token = token_operation_id(sdk_context);
            if token == 0 {
                return;
            }
            if result.is_null() {
                complete_host_operation(token, PendingKind::Bool, |_, _| {
                    Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "host boolean completion result is null",
                    ))
                });
                return;
            }
            // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
            let result = unsafe { *result };
            if !completion_identity_matches(token, result.host_operation_id) {
                return;
            }
            complete_host_operation(token, PendingKind::Bool, |_, _| {
                let (code, value) =
                    validate_bool_result_v1(&result, token).map_err(host_provider_contract_error)?;
                Ok(HostCompletion::Bool(code, value))
            });
        });
    }

    unsafe extern "C" fn production_vault_availability_completion(
        sdk_context: *mut c_void,
        result: *const CitizenSdkHostVaultAvailabilityResultV1,
    ) {
        completion_guard(|| {
            let token = token_operation_id(sdk_context);
            if token == 0 {
                return;
            }
            if result.is_null() {
                complete_host_operation(token, PendingKind::VaultAvailability, |_, _| {
                    Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "vault availability completion result is null",
                    ))
                });
                return;
            }
            // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
            let result = unsafe { *result };
            if !completion_identity_matches(token, result.host_operation_id) {
                return;
            }
            complete_host_operation(token, PendingKind::VaultAvailability, |_, _| {
                let (code, availability) = validate_vault_availability_result_v1(&result, token)
                    .map_err(host_provider_contract_error)?;
                Ok(HostCompletion::VaultAvailability(code, availability))
            });
        });
    }

    unsafe extern "C" fn production_wrapped_dek_completion(
        sdk_context: *mut c_void,
        result: *const CitizenSdkHostBytesResultV1,
    ) {
        completion_guard(|| {
            let token = token_operation_id(sdk_context);
            if token == 0 {
                return;
            }
            if result.is_null() {
                complete_host_operation(token, PendingKind::WrappedDek, |_, _| {
                    Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "wrapped DEK completion result is null",
                    ))
                });
                return;
            }
            // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
            let result = unsafe { *result };
            if !completion_identity_matches(token, result.host_operation_id) {
                return;
            }
            complete_host_operation(token, PendingKind::WrappedDek, |_, _| {
                let code =
                    validate_bytes_result_v1(&result, token, CitizenSdkHostBytesKind::WrappedDek)
                        .map_err(host_provider_contract_error)?;
                let bytes = if code == CitizenSdkErrorCode::Ok {
                    Some(copy_host_view(result.bytes)?)
                } else {
                    None
                };
                Ok(HostCompletion::WrappedDek(code, bytes))
            });
        });
    }

    fn copy_host_view(view: CitizenSdkBytesView) -> Result<Vec<u8>, ContractError> {
        let len = usize::try_from(view.len).map_err(|_| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "host byte view length exceeds this platform",
            )
        })?;
        if len == 0 {
            return Ok(Vec::new());
        }
        if view.data.is_null() {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "host returned a null non-empty byte view",
            ));
        }
        // SAFETY：主机合同保持此视图可读以完成 呼叫；在此副本之前，所有公共验证者都绑定了`len`。
        // SAFETY: the host contract keeps this view readable for the completion
        // call; all public validators bounded `len` before this copy.
        Ok(unsafe { std::slice::from_raw_parts(view.data, len) }.to_vec())
    }

    fn host_provider_contract_error(error: HostProviderError) -> ContractError {
        host_error(error.code(), error.message())
    }

    pub(crate) fn host_error(code: CitizenSdkErrorCode, message: &'static str) -> ContractError {
        let contract = match code {
            CitizenSdkErrorCode::InvalidArgument | CitizenSdkErrorCode::InvalidHandle => {
                ContractErrorCode::InvalidArgument
            }
            CitizenSdkErrorCode::InvalidState | CitizenSdkErrorCode::Busy => {
                ContractErrorCode::InvalidState
            }
            CitizenSdkErrorCode::Unsupported => ContractErrorCode::Unsupported,
            CitizenSdkErrorCode::Unavailable => ContractErrorCode::Unavailable,
            CitizenSdkErrorCode::NotReady | CitizenSdkErrorCode::QueueFull => {
                ContractErrorCode::NotReady
            }
            CitizenSdkErrorCode::NotFound => ContractErrorCode::NotFound,
            CitizenSdkErrorCode::Conflict => ContractErrorCode::Conflict,
            CitizenSdkErrorCode::Integrity => ContractErrorCode::Integrity,
            CitizenSdkErrorCode::AuthenticationCancelled | CitizenSdkErrorCode::Cancelled => {
                ContractErrorCode::AuthenticationCancelled
            }
            CitizenSdkErrorCode::AuthenticationRequired => ContractErrorCode::AuthenticationRequired,
            CitizenSdkErrorCode::KeyInvalidated => ContractErrorCode::KeyInvalidated,
            CitizenSdkErrorCode::PermissionDenied => ContractErrorCode::PermissionDenied,
            CitizenSdkErrorCode::Storage => ContractErrorCode::Storage,
            CitizenSdkErrorCode::Network => ContractErrorCode::Network,
            CitizenSdkErrorCode::Decode => ContractErrorCode::Decode,
            CitizenSdkErrorCode::Timeout => ContractErrorCode::Timeout,
            CitizenSdkErrorCode::Ok | CitizenSdkErrorCode::Internal | CitizenSdkErrorCode::Panic => {
                ContractErrorCode::Internal
            }
        };
        ContractError::new(contract, message)
    }

    #[derive(Clone, Copy)]
    struct SendSecretVault(CitizenSdkHostSecretVaultV1);
    // SAFETY: 宿主保证回调/context线程安全并持有到Core成功销毁。 / SAFETY: The host ensures that the callback/context thread is safe and holds it to Core for successful destruction.
    unsafe impl Send for SendSecretVault {}
    // SAFETY: 宿主保证回调/context线程安全并持有到Core成功销毁。 / SAFETY: The host ensures that the callback/context thread is safe and holds it to Core for successful destruction.
    unsafe impl Sync for SendSecretVault {}

    struct Host {
        owner_id: u64,
        operation_gate: Mutex<HostOperationGate>,
        vault: Option<SendSecretVault>,
    }

    struct HostOperationGate {
        accepting: bool,
    }

    impl Host {
        /// 将受理检查与全局 pending 注册表插入操作线性化；`close_operation_gate` 返回后，显式重开之前不得再插入属于该所有者的操作。
        /// Linearizes the accepting check and insertion into the global pending
        /// registry. Once `close_operation_gate` returns, no operation for this
        /// owner can be inserted until an explicit reopen.
        fn reserve_operation(
            &self,
            kind: PendingKind,
            secret_buffer: Option<Zeroizing<Vec<u8>>>,
        ) -> Result<
            (
                u64,
                oneshot::Receiver<Result<HostCompletion, ContractError>>,
            ),
            ContractError,
        > {
            let gate = self.operation_gate.lock().map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation gate is poisoned",
                )
            })?;
            if !gate.accepting {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidState,
                    "host operation gate is closed for teardown",
                ));
            }
            // 保持准入门加锁直到 pending 条目可见，使并发 close 完整发生在本次预留之前或之后。
            // Keep the gate locked until the pending entry is visible. A concurrent
            // close therefore happens entirely before this reservation or after it.
            reserve_host_operation(self.owner_id, kind, secret_buffer)
        }

        fn close_operation_gate(&self) -> Result<(), ContractError> {
            let mut gate = self.operation_gate.lock().map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation gate is poisoned",
                )
            })?;
            gate.accepting = false;
            Ok(())
        }

        fn reopen_operation_gate(&self) -> Result<(), ContractError> {
            let mut gate = self.operation_gate.lock().map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation gate is poisoned",
                )
            })?;
            gate.accepting = true;
            Ok(())
        }

        async fn call_status(
            &self,
            dispatch: impl FnOnce(u64, *mut c_void, CitizenSdkHostStatusCompletionV1) -> i32,
        ) -> Result<CitizenSdkErrorCode, ContractError> {
            let (operation_id, receiver) = self.reserve_operation(PendingKind::Status, None)?;
            let status = dispatch(
                operation_id,
                operation_token(operation_id),
                Some(production_status_completion),
            );
            settle_production_dispatch(operation_id, status)?;
            match await_host_completion(receiver).await? {
                HostCompletion::Status(code) => Ok(code),
                _ => Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host status operation received a different completion payload",
                )),
            }
        }

        async fn call_bool(
            &self,
            dispatch: impl FnOnce(u64, *mut c_void, CitizenSdkHostBoolCompletionV1) -> i32,
        ) -> Result<(CitizenSdkErrorCode, bool), ContractError> {
            let (operation_id, receiver) = self.reserve_operation(PendingKind::Bool, None)?;
            let status = dispatch(
                operation_id,
                operation_token(operation_id),
                Some(production_bool_completion),
            );
            settle_production_dispatch(operation_id, status)?;
            match await_host_completion(receiver).await? {
                HostCompletion::Bool(code, value) => Ok((code, value)),
                _ => Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host boolean operation received a different completion payload",
                )),
            }
        }

        async fn call_availability(
            &self,
            dispatch: impl FnOnce(u64, *mut c_void, CitizenSdkHostVaultAvailabilityCompletionV1) -> i32,
        ) -> Result<(CitizenSdkErrorCode, Option<CitizenSdkHostVaultAvailability>), ContractError> {
            let (operation_id, receiver) =
                self.reserve_operation(PendingKind::VaultAvailability, None)?;
            let status = dispatch(
                operation_id,
                operation_token(operation_id),
                Some(production_vault_availability_completion),
            );
            settle_production_dispatch(operation_id, status)?;
            match await_host_completion(receiver).await? {
                HostCompletion::VaultAvailability(code, availability) => Ok((code, availability)),
                _ => Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "vault availability received a different completion payload",
                )),
            }
        }

        async fn call_wrap_dek(
            &self,
            plaintext_dek: Zeroizing<Vec<u8>>,
            dispatch: impl FnOnce(
                u64,
                CitizenSdkBytesView,
                *mut c_void,
                CitizenSdkHostBytesCompletionV1,
            ) -> i32,
        ) -> Result<(CitizenSdkErrorCode, Option<Vec<u8>>), ContractError> {
            if plaintext_dek.len() != CITIZENSDK_HOST_DEK_BYTES as usize {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "vault wrap input must be exactly 32 bytes",
                ));
            }
            // 当其所有者搬入时，Vec分配保持稳定 待注册。 它在第一次完成时被归零/丢掉或 同步拒绝，即使等待的SDK期货被取消。
            // The Vec allocation remains stable when its owner moves into the
            // pending registry. It is zeroized/dropped by the first completion or
            // synchronous rejection, even if the awaiting SDK future is cancelled.
            let input = input_view(plaintext_dek.as_ref());
            let (operation_id, receiver) =
                self.reserve_operation(PendingKind::WrappedDek, Some(plaintext_dek))?;
            let status = dispatch(
                operation_id,
                input,
                operation_token(operation_id),
                Some(production_wrapped_dek_completion),
            );
            settle_production_dispatch(operation_id, status)?;
            match await_host_completion(receiver).await? {
                HostCompletion::WrappedDek(code, bytes) => Ok((code, bytes)),
                _ => Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "vault wrap received a different completion payload",
                )),
            }
        }

        async fn call_unwrap_dek(
            &self,
            dispatch: impl FnOnce(
                u64,
                CitizenSdkMutableBytesView,
                *mut c_void,
                CitizenSdkHostStatusCompletionV1,
            ) -> i32,
        ) -> Result<(CitizenSdkErrorCode, Zeroizing<Vec<u8>>), ContractError> {
            // 将原始可变视图完全保持在同步调度端 这个未来。 待定注册表拥有支持缓冲区 等待，只有在完全完成一次后才把它交还。
            // Keep the raw mutable view entirely on the synchronous dispatch side
            // of this future.  The pending registry owns the backing buffer across
            // the await and hands it back only after the exactly-once completion.
            let receiver = {
                let mut buffer = Zeroizing::new(vec![0_u8; CITIZENSDK_HOST_DEK_BYTES as usize]);
                let output = CitizenSdkMutableBytesView {
                    data: buffer.as_mut_ptr(),
                    len: buffer.len() as u64,
                };
                validate_mutable_dek_view(output).map_err(host_provider_contract_error)?;
                let (operation_id, receiver) =
                    self.reserve_operation(PendingKind::UnwrappedDek, Some(buffer))?;
                let status = dispatch(
                    operation_id,
                    output,
                    operation_token(operation_id),
                    Some(production_status_completion),
                );
                settle_production_dispatch(operation_id, status)?;
                receiver
            };
            match await_host_completion(receiver).await? {
                HostCompletion::UnwrappedDek(code, buffer) => Ok((code, buffer)),
                _ => Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "vault unwrap received a different completion payload",
                )),
            }
        }

        fn pending_count(&self) -> Result<usize, ContractError> {
            let registry = host_operations().lock().map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation registry is poisoned",
                )
            })?;
            let pending = registry
                .pending
                .values()
                .filter(|entry| entry.owner_id == self.owner_id)
                .count();
            let completing = registry
                .completing
                .values()
                .filter(|owner_id| **owner_id == self.owner_id)
                .count();
            pending.checked_add(completing).ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::Internal,
                    "host operation outstanding count overflowed",
                )
            })
        }
    }

    /// 实际金库拥有者；保有宿主回调和所有未完成的秘密缓冲。 / The actual owner of the vault; retain the host callback and all unfinished secret buffers.
    #[derive(Clone)]
    pub struct HostSecretVault {
        bridge: Arc<Host>,
        authorizing: Option<Arc<dyn Fn(u64) -> i32 + Send + Sync>>,
    }

    impl HostSecretVault {
        pub(crate) unsafe fn from_vault(
            value: *const CitizenSdkHostSecretVaultV1,
        ) -> Result<Self, ContractError> {
            let vault = crate::abi::read_versioned(value, "secret vault").map_err(|_| {
                ContractError::new(ContractErrorCode::InvalidArgument, "vault ABI differs")
            })?;
            validate_secret_vault_v1(&vault).map_err(host_provider_contract_error)?;
            Ok(Self {
                authorizing: None,
                bridge: Arc::new(Host {
                    owner_id: next_global_id(&NEXT_HOST_OWNER_ID, "host provider owner id exhausted")?,
                    operation_gate: Mutex::new(HostOperationGate { accepting: true }),
                    vault: Some(SendSecretVault(vault)),
                }),
            })
        }

        /// 只为当前查看创建值级观察器，仍共享本实例原 Host/AES 路径；禁止全局认证标记。 / Create a value-level observer only for the current view, and still share the original Host/AES path of this instance; prohibit global authentication marks.
        pub(crate) fn private_key_view_vault(
            &self,
            authorizing: Arc<dyn Fn(u64) -> i32 + Send + Sync>,
        ) -> Option<Arc<dyn SecretVault>> {
            self.bridge.vault.map(|_| {
                Arc::new(HostSecretVault {
                    bridge: Arc::clone(&self.bridge),
                    authorizing: Some(authorizing),
                }) as Arc<dyn SecretVault>
            })
        }

        pub fn pending_host_operations(&self) -> Result<usize, ContractError> {
            self.bridge.pending_count()
        }

        /// 无所能地冻结主机操作的创建以进行拆解。 足够的 接受检查和待定地图插入共享一个互斥，因此待定 在此返回后进行的扫描不能错过并发预约。
        /// Idempotently freezes creation of host operations for teardown. The
        /// accepting check and pending-map insertion share one mutex, so a pending
        /// scan performed after this returns cannot miss a concurrent reservation.
        pub fn close_host_operation_gate(&self) -> Result<(), ContractError> {
            self.bridge.close_operation_gate()
        }

        /// 在可恢复的销毁预检之后幂等恢复操作受理，例如因已受理宿主回调尚未结束而返回 BUSY。
        /// Idempotently restores operation acceptance after a recoverable destroy
        /// preflight (for example BUSY because an accepted host callback remains).
        pub fn reopen_host_operation_gate(&self) -> Result<(), ContractError> {
            self.bridge.reopen_operation_gate()
        }
    }

    fn input_view(bytes: &[u8]) -> CitizenSdkBytesView {
        CitizenSdkBytesView {
            data: bytes.as_ptr(),
            len: bytes.len() as u64,
        }
    }

    fn host_id(bytes: [u8; 16]) -> CitizenSdkHostId128 {
        CitizenSdkHostId128 { bytes }
    }

    fn host_wallet_key(wallet_index: u32, generation: VaultGeneration) -> CitizenSdkHostWalletKeyRefV1 {
        CitizenSdkHostWalletKeyRefV1 {
            wallet_index,
            generation: host_id(*generation.as_bytes()),
            ..CitizenSdkHostWalletKeyRefV1::default()
        }
    }

    fn require_host_ok(code: CitizenSdkErrorCode, message: &'static str) -> Result<(), ContractError> {
        if code == CitizenSdkErrorCode::Ok {
            Ok(())
        } else {
            Err(host_error(code, message))
        }
    }

    const VAULT_ENVELOPE_FORMAT_VERSION: u32 = 1;
    const VAULT_INNER_MAGIC: [u8; 4] = *b"CSVE";
    const VAULT_INNER_VERSION: u16 = 1;
    const VAULT_NONCE_BYTES: usize = 12;
    const MAX_WRAPPED_DEK_BYTES: usize = 16 * 1024;
    const MAX_VAULT_CIPHERTEXT_BYTES: usize = 64 * 1024;
    const SECRET_AAD_PREFIX: &[u8] = b"citizensdk\0account-secret\0v1\0";

    impl SecretVault for HostSecretVault {
        fn authorize_add_accounts(
            &self,
            operation: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let callback = vault.0.authorize_add_accounts.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "追加认证回调缺失")
                })?;
                let context = vault.0.context as usize;
                let code = bridge
                    .call_status(|id, token, complete| {
                        // SAFETY: 完整表验证及pending注册表保持context至真实回调终态。 / SAFETY: The complete table verification and the pending registry keep the context to the real callback terminal state.
                        unsafe {
                            callback(
                                context as *mut c_void,
                                id,
                                host_wallet_key(wallet_index, generation),
                                host_id(operation),
                                token,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "账户追加认证失败")
            })
        }

        fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let provider = bridge
                    .vault
                    .ok_or_else(|| ContractError::new(ContractErrorCode::Unsupported, "金库未提供"))?;
                let callback = provider.0.has_any_wallet_key.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "钱包密钥存在性回调缺失")
                })?;
                let context = provider.0.context as usize;
                let (code, value) = bridge
                    .call_bool(|operation, token, complete| {
                        // SAFETY: 同一Host操作跟踪器验证真实操作ID及完整BoolResult，不重造完成路由。 / SAFETY: The same Host operation tracker verifies the real operation ID and the complete BoolResult, and completes the routing without remaking.
                        unsafe {
                            callback(
                                context as *mut c_void,
                                operation,
                                wallet_index,
                                token,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "钱包密钥存在性查询失败")?;
                Ok(value)
            })
        }

        fn availability(&self) -> ContractFuture<'_, VaultAvailability> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let callback = vault.0.availability.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "vault availability missing")
                })?;
                let host_context = vault.0.context as usize;
                let (code, availability) = bridge
                    .call_availability(|operation_id, sdk_context, complete| {
                        // SAFETY：复制的回调/上下文合同。 / SAFETY: copied callback/context contract.
                        unsafe {
                            callback(
                                host_context as *mut c_void,
                                operation_id,
                                sdk_context,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "host vault availability failed")?;
                match availability.ok_or_else(|| {
                    ContractError::new(
                        ContractErrorCode::Integrity,
                        "successful vault availability returned no value",
                    )
                })? {
                    CitizenSdkHostVaultAvailability::Available => Ok(VaultAvailability::Available),
                    CitizenSdkHostVaultAvailability::NoStrongUserAuthentication => {
                        Ok(VaultAvailability::NoStrongUserAuthentication)
                    }
                    CitizenSdkHostVaultAvailability::Unsupported => Ok(VaultAvailability::Unsupported),
                    CitizenSdkHostVaultAvailability::Unavailable => Ok(VaultAvailability::Unavailable),
                }
            })
        }

        // 密钥初始化只供新钱包调用；封装复用既有钥，不能把追加操作误认成创建所有者。 / Key initialization is only for new wallet calls; encapsulation reuses existing keys, and additional operations cannot be mistaken for creating the owner.
        fn ensure_wallet_key(
            &self,
            provisioning_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let ensure = vault.0.ensure_wallet_kek.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "vault KEK ensure missing")
                })?;
                let host_context = vault.0.context as usize;
                let code = bridge
                    .call_status(|operation_id, sdk_context, complete| {
                        // SAFETY：复制的回调/上下文合同。 / SAFETY: copied callback/context contract.
                        unsafe {
                            ensure(
                                host_context as *mut c_void,
                                operation_id,
                                host_wallet_key(wallet_index, generation),
                                host_id(provisioning_operation_id),
                                sdk_context,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "host vault failed to ensure wallet KEK")
            })
        }

        fn seal(
            &self,
            provisioning_operation_id: [u8; 16],
            secret_ref: SecretRef,
            secret: SecretBuffer,
        ) -> ContractFuture<'_, EncryptedSecretEnvelope> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let aad = secret_aad(secret_ref);
                let aad_digest: [u8; 32] = Sha256::digest(&aad).into();
                let mut dek = Zeroizing::new(vec![0_u8; CITIZENSDK_HOST_DEK_BYTES as usize]);
                getrandom::fill(dek.as_mut_slice()).map_err(|_| {
                    ContractError::new(
                        ContractErrorCode::Unavailable,
                        "operating system randomness is unavailable for vault DEK",
                    )
                })?;
                let mut nonce = [0_u8; VAULT_NONCE_BYTES];
                getrandom::fill(&mut nonce).map_err(|_| {
                    ContractError::new(
                        ContractErrorCode::Unavailable,
                        "operating system randomness is unavailable for vault nonce",
                    )
                })?;
                let cipher = Aes256Gcm::new_from_slice(dek.as_ref()).map_err(|_| {
                    ContractError::new(ContractErrorCode::Internal, "AES-256 key width is invalid")
                })?;
                let ciphertext = secret.with_secret(|bytes| {
                    if bytes.len() != 32 {
                        return Err(ContractError::new(
                            ContractErrorCode::InvalidArgument,
                            "account child mini-secret must be exactly 32 bytes",
                        ));
                    }
                    cipher
                        .encrypt(
                            Nonce::from_slice(&nonce),
                            Payload {
                                msg: bytes,
                                aad: &aad,
                            },
                        )
                        .map_err(|_| {
                            ContractError::new(
                                ContractErrorCode::Internal,
                                "AES-GCM secret encryption failed",
                            )
                        })
                })?;

                // 封装前用本次既有DEK校验完整AES-GCM结果；不调用硬件解封、不缓存授权。 / Before packaging, use the existing DEK to check the complete AES-GCM results; do not call hardware to unblock and do not cache authorization.
                let verified = Zeroizing::new(
                    cipher
                        .decrypt(
                            Nonce::from_slice(&nonce),
                            Payload {
                                msg: &ciphertext,
                                aad: &aad,
                            },
                        )
                        .map_err(|_| {
                            ContractError::new(ContractErrorCode::Integrity, "账户加密结果校验失败")
                        })?,
                );
                if !secret.with_secret(|bytes| bytes == verified.as_slice()) {
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "账户加密回读不一致",
                    ));
                }
                drop(verified);
                let wrap = vault.0.wrap_dek.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "vault DEK wrap missing")
                })?;
                let host_context = vault.0.context as usize;
                let (code, wrapped_dek) = bridge
                    .call_wrap_dek(dek, |operation_id, plaintext_dek, sdk_context, complete| {
                        // SAFETY：复制的回调/上下文合同。 DEK视图 由待处理的注册表支持，直到完成。
                        // SAFETY: copied callback/context contract. The DEK view
                        // is backed by the pending registry through completion.
                        unsafe {
                            wrap(
                                host_context as *mut c_void,
                                operation_id,
                                host_wallet_key(secret_ref.wallet_index(), secret_ref.generation()),
                                host_id(provisioning_operation_id),
                                plaintext_dek,
                                sdk_context,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "host vault failed to wrap DEK")?;
                let wrapped_dek = wrapped_dek.ok_or_else(|| {
                    ContractError::new(
                        ContractErrorCode::Integrity,
                        "successful vault wrap returned no wrapped DEK",
                    )
                })?;
                let inner = encode_vault_inner(&nonce, &wrapped_dek, &ciphertext)?;
                EncryptedSecretEnvelope::try_new(
                    VAULT_ENVELOPE_FORMAT_VERSION,
                    Hash32Bytes::from_bytes(aad_digest),
                    inner,
                )
            })
        }

        fn open(
            &self,
            secret_ref: SecretRef,
            envelope: EncryptedSecretEnvelope,
        ) -> ContractFuture<'_, SecretBuffer> {
            let bridge = Arc::clone(&self.bridge);
            let authorizing = self.authorizing.clone();
            Box::pin(async move {
                if envelope.format_version() != VAULT_ENVELOPE_FORMAT_VERSION {
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "secret envelope format version is unsupported",
                    ));
                }
                let aad = secret_aad(secret_ref);
                let aad_digest: [u8; 32] = Sha256::digest(&aad).into();
                if envelope.associated_data_digest().as_bytes() != &aad_digest {
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "secret envelope AAD identity does not match SecretRef",
                    ));
                }
                let DecodedVaultInner {
                    nonce,
                    wrapped_dek,
                    ciphertext,
                } = decode_vault_inner(envelope.ciphertext())?;
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let unwrap = vault.0.unwrap_dek.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "vault DEK unwrap missing")
                })?;
                let host_context = vault.0.context as usize;
                let (code, dek) = bridge
                    .call_unwrap_dek(|operation_id, output, sdk_context, complete| {
                        crate::transaction::diagnostic::point("vault_host_dispatch",
                            format_args!("host_operation_id={operation_id}"),
                        );
                        // 操作号已保留但尚未派发；拒绝会走原 settle_production_dispatch 回收 pending/DEK。 / The operation number has been kept but not yet distributed; if you refuse, you will go to the original settle_production_dispatch to recover pending/DEK.
                        if let Some(authorizing) = authorizing.as_ref() {
                            let status = authorizing(operation_id);
                            if status != CitizenSdkErrorCode::Ok as i32 {
                                return status;
                            }
                        }
                        // SAFETY：复制的回调/上下文合同。 `output`是 由待定注册处拥有，直到完成。
                        // SAFETY: copied callback/context contract. `output` is
                        // owned by the pending registry until completion.
                        unsafe {
                            unwrap(
                                host_context as *mut c_void,
                                operation_id,
                                host_wallet_key(secret_ref.wallet_index(), secret_ref.generation()),
                                input_view(&wrapped_dek),
                                output,
                                sdk_context,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "host vault failed to unwrap DEK")?;
                if dek.len() != CITIZENSDK_HOST_DEK_BYTES as usize {
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "host vault returned a non-32-byte DEK",
                    ));
                }
                let cipher = Aes256Gcm::new_from_slice(dek.as_ref()).map_err(|_| {
                    ContractError::new(
                        ContractErrorCode::Integrity,
                        "unwrapped DEK width is invalid",
                    )
                })?;
                let mut plaintext = cipher
                    .decrypt(
                        Nonce::from_slice(&nonce),
                        Payload {
                            msg: &ciphertext,
                            aad: &aad,
                        },
                    )
                    .map_err(|_| {
                        ContractError::new(
                            ContractErrorCode::Integrity,
                            "secret envelope AES-GCM authentication failed",
                        )
                    })?;
                if plaintext.len() != 32 {
                    plaintext.zeroize();
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "decrypted child mini-secret has the wrong length",
                    ));
                }
                SecretBuffer::try_new(plaintext)
            })
        }

        fn has_wallet_key(
            &self,
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, bool> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let callback = vault.0.has_wallet_kek.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "vault KEK query missing")
                })?;
                let host_context = vault.0.context as usize;
                let (code, value) = bridge
                    .call_bool(|operation_id, sdk_context, complete| {
                        // SAFETY：复制的回调/上下文合同。 / SAFETY: copied callback/context contract.
                        unsafe {
                            callback(
                                host_context as *mut c_void,
                                operation_id,
                                host_wallet_key(wallet_index, generation),
                                sdk_context,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "host vault KEK query failed")?;
                Ok(value)
            })
        }

        fn delete_wallet_key(
            &self,
            cleanup_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            let bridge = Arc::clone(&self.bridge);
            Box::pin(async move {
                let vault = bridge.vault.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
                })?;
                let callback = vault.0.retire_wallet_kek.ok_or_else(|| {
                    ContractError::new(ContractErrorCode::Internal, "vault KEK retire missing")
                })?;
                let host_context = vault.0.context as usize;
                let code = bridge
                    .call_status(|operation_id, sdk_context, complete| {
                        // 安全要求：遵循已复制的 callback/context 合同。宿主返回成功表示该代际退役已经持久化。
                        // SAFETY: copied callback/context contract. Host success
                        // means generation retirement is already durable.
                        unsafe {
                            callback(
                                host_context as *mut c_void,
                                operation_id,
                                host_wallet_key(wallet_index, generation),
                                host_id(cleanup_operation_id),
                                sdk_context,
                                complete,
                            )
                        }
                    })
                    .await?;
                require_host_ok(code, "host vault KEK retirement failed")
            })
        }
    }

    fn secret_aad(secret_ref: SecretRef) -> Vec<u8> {
        let mut aad = Vec::with_capacity(SECRET_AAD_PREFIX.len() + 4 + 16 + 16 + 32 + 1);
        aad.extend_from_slice(SECRET_AAD_PREFIX);
        aad.extend_from_slice(&secret_ref.wallet_index().to_le_bytes());
        aad.extend_from_slice(secret_ref.generation().as_bytes());
        aad.extend_from_slice(secret_ref.owner().as_bytes());
        aad.extend_from_slice(secret_ref.account_id().as_bytes());
        aad.push(match secret_ref.kind() {
            SecretKind::AccountMiniSecret => 1,
        });
        aad
    }

    fn encode_vault_inner(
        nonce: &[u8; VAULT_NONCE_BYTES],
        wrapped_dek: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, ContractError> {
        if wrapped_dek.is_empty()
            || wrapped_dek.len() > MAX_WRAPPED_DEK_BYTES
            || ciphertext.is_empty()
            || ciphertext.len() > MAX_VAULT_CIPHERTEXT_BYTES
        {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault envelope component length is invalid",
            ));
        }
        let wrapped_len = u32::try_from(wrapped_dek.len()).map_err(|_| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "wrapped DEK length cannot be represented",
            )
        })?;
        let ciphertext_len = u32::try_from(ciphertext.len()).map_err(|_| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "vault ciphertext length cannot be represented",
            )
        })?;
        let mut encoded =
            Vec::with_capacity(4 + 2 + 2 + 12 + 4 + 4 + wrapped_dek.len() + ciphertext.len());
        encoded.extend_from_slice(&VAULT_INNER_MAGIC);
        encoded.extend_from_slice(&VAULT_INNER_VERSION.to_le_bytes());
        encoded.extend_from_slice(&0_u16.to_le_bytes());
        encoded.extend_from_slice(nonce);
        encoded.extend_from_slice(&wrapped_len.to_le_bytes());
        encoded.extend_from_slice(&ciphertext_len.to_le_bytes());
        encoded.extend_from_slice(wrapped_dek);
        encoded.extend_from_slice(ciphertext);
        Ok(encoded)
    }

    struct DecodedVaultInner {
        nonce: [u8; 12],
        wrapped_dek: Vec<u8>,
        ciphertext: Vec<u8>,
    }

    fn decode_vault_inner(encoded: &[u8]) -> Result<DecodedVaultInner, ContractError> {
        const HEADER: usize = 28;
        if encoded.len() < HEADER || encoded[..4] != VAULT_INNER_MAGIC {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault envelope header is malformed",
            ));
        }
        if u16::from_le_bytes([encoded[4], encoded[5]]) != VAULT_INNER_VERSION
            || u16::from_le_bytes([encoded[6], encoded[7]]) != 0
        {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault envelope version or reserved field is invalid",
            ));
        }
        let nonce: [u8; 12] = encoded[8..20].try_into().map_err(|_| {
            ContractError::new(ContractErrorCode::Integrity, "vault nonce is truncated")
        })?;
        let wrapped_len = u32::from_le_bytes(encoded[20..24].try_into().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "wrapped DEK length is truncated",
            )
        })?) as usize;
        let ciphertext_len = u32::from_le_bytes(encoded[24..28].try_into().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "ciphertext length is truncated",
            )
        })?) as usize;
        if wrapped_len == 0
            || wrapped_len > MAX_WRAPPED_DEK_BYTES
            || ciphertext_len == 0
            || ciphertext_len > MAX_VAULT_CIPHERTEXT_BYTES
        {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault envelope component length exceeds its limit",
            ));
        }
        let wrapped_end = HEADER.checked_add(wrapped_len).ok_or_else(|| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "wrapped DEK offset overflowed",
            )
        })?;
        let ciphertext_end = wrapped_end.checked_add(ciphertext_len).ok_or_else(|| {
            ContractError::new(ContractErrorCode::Integrity, "ciphertext offset overflowed")
        })?;
        if ciphertext_end != encoded.len() {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault envelope is truncated or has trailing bytes",
            ));
        }
        Ok(DecodedVaultInner {
            nonce,
            wrapped_dek: encoded[HEADER..wrapped_end].to_vec(),
            ciphertext: encoded[wrapped_end..ciphertext_end].to_vec(),
        })
    }

    #[cfg(test)]
    mod production_tests {
        //! 验证真实宿主桥接的金库代际、回调结果和秘密所有权边界。 / Verify the intergenerational, callback results and secret ownership boundaries of the real host bridge.

        use {crate::chain::AccountId32, crate::error::ContractError, crate::error::ContractErrorCode, crate::wallet::vault::EncryptedSecretEnvelope, crate::wallet::vault::Hash32Bytes, crate::wallet::vault::SecretBuffer, crate::wallet::vault::SecretOwner, crate::wallet::vault::SecretRef, crate::wallet::vault::VaultGeneration};
        use std::future::Future;
        use std::sync::atomic::AtomicU8;
        use std::sync::atomic::Ordering;
        use std::task::Context;
        use std::task::Poll;

        use futures_executor::block_on;
        use futures_util::task::noop_waker_ref;

        use super::*;

        fn test_secret_ref(wallet: u32, generation: u8, owner: u8, account: u8) -> SecretRef {
            SecretRef::account_mini_secret(
                wallet,
                VaultGeneration::from_bytes([generation; 16]),
                SecretOwner::from_bytes([owner; 16]),
                AccountId32::from_bytes([account; 32]),
            )
        }

        fn test_bridge(vault: Option<CitizenSdkHostSecretVaultV1>) -> Arc<Host> {
            Arc::new(Host {
                owner_id: next_global_id(&NEXT_HOST_OWNER_ID, "test owner exhausted").unwrap(),
                operation_gate: Mutex::new(HostOperationGate { accepting: true }),
                vault: vault.map(SendSecretVault),
            })
        }

        fn assert_host_operation_unclaimed(
            operation_id: u64,
            expected_kind: PendingKind,
            receiver: &mut oneshot::Receiver<Result<HostCompletion, ContractError>>,
        ) {
            let registry = host_operations()
                .lock()
                .unwrap_or_else(|_| panic!("host operation registry is poisoned"));
            assert_eq!(
                registry.pending.get(&operation_id).map(|entry| entry.kind),
                Some(expected_kind)
            );
            assert!(!registry.completing.contains_key(&operation_id));
            drop(registry);
            assert!(matches!(receiver.try_recv(), Ok(None)));
        }

        fn assert_terminal_integrity(receiver: oneshot::Receiver<Result<HostCompletion, ContractError>>) {
            let error = block_on(receiver)
                .unwrap_or_else(|_| panic!("host completion receiver was cancelled"))
                .err()
                .unwrap_or_else(|| panic!("null completion must terminate with an error"));
            assert_eq!(error.code(), ContractErrorCode::Integrity);
        }

        unsafe fn borrowed_bytes(view: CitizenSdkBytesView) -> Vec<u8> {
            let len = usize::try_from(view.len)
                .unwrap_or_else(|_| panic!("test host input length exceeds usize"));
            if len == 0 {
                return Vec::new();
            }
            assert!(!view.data.is_null());
            // SAFETY：每个生产回调合同都保留其借用的输入 可读，直到此回调返回；假副本立即。
            // SAFETY: every production callback contract keeps its borrowed input
            // readable until this callback returns; the fake copies immediately.
            unsafe { std::slice::from_raw_parts(view.data, len) }.to_vec()
        }

        unsafe fn complete_status_ok(
            operation_id: u64,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostStatusCompletionV1,
        ) {
            let result = CitizenSdkHostStatusResultV1 {
                host_operation_id: operation_id,
                ..CitizenSdkHostStatusResultV1::default()
            };
            // SAFETY：此同步调用的结果仍然可读。 / SAFETY: the result remains readable for this synchronous call.
            unsafe {
                completion.unwrap_or_else(|| panic!("status completion is missing"))(sdk_context, &result)
            };
        }

        #[derive(Default)]
        struct FakeVault {
            key_owner: Mutex<Option<(u32, [u8; 16], [u8; 16])>>,
            retired: Mutex<bool>,
            ensure_calls: Mutex<usize>,
            seen_plaintext_deks: Mutex<Vec<Vec<u8>>>,
            unwrap_mode: AtomicU8,
            unwrap_operations: Mutex<Vec<u64>>,
        }

        unsafe fn fake_vault<'a>(context: *mut c_void) -> &'a FakeVault {
            assert!(!context.is_null());
            // SAFETY：每次测试都让盒装假货在所有完成中保持活力。 / SAFETY: each test keeps the boxed fake alive through all completions.
            unsafe { &*(context.cast::<FakeVault>()) }
        }

        unsafe extern "C" fn fake_vault_availability(
            _host_context: *mut c_void,
            operation_id: u64,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostVaultAvailabilityCompletionV1,
        ) -> i32 {
            let result = CitizenSdkHostVaultAvailabilityResultV1 {
                host_operation_id: operation_id,
                availability: CitizenSdkHostVaultAvailability::Available as u32,
                ..CitizenSdkHostVaultAvailabilityResultV1::default()
            };
            // SAFETY：此同步调用的结果仍然可读。 / SAFETY: the result remains readable for this synchronous call.
            unsafe {
                completion.unwrap_or_else(|| panic!("availability completion is missing"))(
                    sdk_context,
                    &result,
                )
            };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_vault_ensure(
            host_context: *mut c_void,
            operation_id: u64,
            wallet_key: CitizenSdkHostWalletKeyRefV1,
            provisioning: CitizenSdkHostId128,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostStatusCompletionV1,
        ) -> i32 {
            // SAFETY: 合成金库由测试持有，持久创建归属和退休规则与平台一致。 / SAFETY: The synthetic vault is held by the test, and the persistent creation of attribution and retirement rules are consistent with the platform.
            let fake = unsafe { fake_vault(host_context) };
            *fake.ensure_calls.lock().unwrap() += 1;
            let identity = (
                wallet_key.wallet_index,
                wallet_key.generation.bytes,
                provisioning.bytes,
            );
            let mut owner = fake.key_owner.lock().unwrap();
            if *fake.retired.lock().unwrap() || owner.as_ref().is_some_and(|old| *old != identity) {
                return CitizenSdkErrorCode::KeyInvalidated.as_i32();
            }
            *owner = Some(identity);
            drop(owner);
            // SAFETY: 同步完成后不保留任何输入借用。 / SAFETY: No input borrowing will be retained after the synchronization is completed.
            unsafe { complete_status_ok(operation_id, sdk_context, completion) };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_vault_has(
            host_context: *mut c_void,
            operation_id: u64,
            wallet_key: CitizenSdkHostWalletKeyRefV1,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostBoolCompletionV1,
        ) -> i32 {
            // SAFETY: 测试持有合成金库，存在性必须反映创建和退休后的实际状态。 / SAFETY: Test holding synthetic vaults, the existence must reflect the actual state after creation and retirement.
            let fake = unsafe { fake_vault(host_context) };
            let present = !*fake.retired.lock().unwrap()
                && fake.key_owner.lock().unwrap().as_ref().is_some_and(|key| {
                    key.0 == wallet_key.wallet_index && key.1 == wallet_key.generation.bytes
                });
            let result = CitizenSdkHostBoolResultV1 {
                host_operation_id: operation_id,
                value: u8::from(present),
                ..CitizenSdkHostBoolResultV1::default()
            };
            // SAFETY：此同步调用的结果仍然可读。 / SAFETY: the result remains readable for this synchronous call.
            unsafe {
                completion.unwrap_or_else(|| panic!("bool completion is missing"))(sdk_context, &result)
            };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_vault_wrap(
            host_context: *mut c_void,
            operation_id: u64,
            wallet_key: CitizenSdkHostWalletKeyRefV1,
            _provisioning_operation_id: CitizenSdkHostId128,
            plaintext_dek: CitizenSdkBytesView,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostBytesCompletionV1,
        ) -> i32 {
            // SAFETY: 合成提供者只允许使用既有活动钥，封装不会隐式创建。 / SAFETY: The synthetic provider only allows the use of existing active keys, and the encapsulation will not be created implicitly.
            let fake = unsafe { fake_vault(host_context) };
            if *fake.retired.lock().unwrap()
                || !fake.key_owner.lock().unwrap().as_ref().is_some_and(|key| {
                    key.0 == wallet_key.wallet_index && key.1 == wallet_key.generation.bytes
                })
            {
                return CitizenSdkErrorCode::KeyInvalidated.as_i32();
            }
            // SAFETY：SDK为回调持续时间借出此确切视图。 / SAFETY: the SDK lends this exact view for the callback duration.
            let dek = unsafe { borrowed_bytes(plaintext_dek) };
            assert_eq!(dek.len(), CITIZENSDK_HOST_DEK_BYTES as usize);
            unsafe { fake_vault(host_context) }
                .seen_plaintext_deks
                .lock()
                .unwrap_or_else(|_| panic!("fake vault DEK log is poisoned"))
                .push(dek.clone());
            let wrapped: Vec<u8> = dek.into_iter().map(|byte| byte ^ 0xa5).collect();
            let result = CitizenSdkHostBytesResultV1 {
                host_operation_id: operation_id,
                kind: CitizenSdkHostBytesKind::WrappedDek as u32,
                bytes: input_view(&wrapped),
                ..CitizenSdkHostBytesResultV1::default()
            };
            // SAFETY：适配器同步复制借用的包装字节。 / SAFETY: the adapter copies the borrowed wrapped bytes synchronously.
            unsafe {
                completion.unwrap_or_else(|| panic!("wrapped DEK completion is missing"))(
                    sdk_context,
                    &result,
                )
            };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_vault_unwrap(
            host_context: *mut c_void,
            operation_id: u64,
            _wallet_key: CitizenSdkHostWalletKeyRefV1,
            wrapped_dek: CitizenSdkBytesView,
            plaintext_dek_out: CitizenSdkMutableBytesView,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostStatusCompletionV1,
        ) -> i32 {
            unsafe { fake_vault(host_context) }
                .unwrap_operations
                .lock()
                .unwrap_or_else(|_| panic!("测试操作记录锁损坏"))
                .push(operation_id);
            assert_eq!(plaintext_dek_out.len, CITIZENSDK_HOST_DEK_BYTES);
            assert!(!plaintext_dek_out.data.is_null());
            // SAFETY：此回调的两个视图都有效，SDK拥有 在完成返回之前，输出仍然是独家借出的。
            // SAFETY: both views are valid for this callback, and the SDK-owned
            // output remains exclusively lent until completion returns.
            let wrapped = unsafe { borrowed_bytes(wrapped_dek) };
            let mut dek: Vec<u8> = wrapped.into_iter().map(|byte| byte ^ 0xa5).collect();
            let mode = unsafe { fake_vault(host_context) }
                .unwrap_mode
                .load(Ordering::SeqCst);
            if mode == 2 {
                // 确定性地生产一个不同的完整的DEK。 一个常数 理论上，替换有与随机相等的机会 生产DEK，并将使这次安全测试成为可能性。
                // Deterministically produce a different complete DEK. A constant
                // replacement has a theoretical chance of equalling the random
                // production DEK and would make this security test probabilistic.
                dek[0] ^= 0xff;
            } else if mode == 1 {
                let final_index = dek.len() - 1;
                // 故意污染此模式漏写的字节。SDK 缓冲区初始化为零，真实 DEK 的末字节也可能为零；没有此哨兵时，仅写 31 字节也可能偶然认证成功。安全要求：回调合同提供一个可写的 32 字节缓冲区，`final_index` 是此 32 字节 DEK 的最后一个索引。
                // Poison the byte this mode intentionally omits. The SDK buffer is
                // zero-initialized, and an actual DEK may also end in zero; without
                // this sentinel a 31-byte host write could accidentally authenticate.
                // SAFETY: the callback contract provides one writable 32-byte
                // buffer, and `final_index` is the last index of the 32-byte DEK.
                unsafe {
                    plaintext_dek_out
                        .data
                        .add(final_index)
                        .write(dek[final_index] ^ 0xff)
                };
            }
            let copied = if mode == 1 { dek.len() - 1 } else { dek.len() };
            // SAFETY：输出正好是32字节，并由此生成的包装DEK 假的正是32字节。 模式1故意留下一个字节 与预期的DEK不等，因此AES-GCM必须拒绝不完整 结果。
            // SAFETY: output is exactly 32 bytes, and wrapped DEKs produced by this
            // fake are exactly 32 bytes. Mode 1 intentionally leaves one byte
            // unequal to the expected DEK so AES-GCM must reject the incomplete
            // result.
            unsafe { std::ptr::copy_nonoverlapping(dek.as_ptr(), plaintext_dek_out.data, copied) };
            dek.zeroize();
            // SAFETY：完成终止可变输出借用。 / SAFETY: completion terminates the mutable output borrow.
            unsafe { complete_status_ok(operation_id, sdk_context, completion) };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_vault_authorize_add_accounts(
            host_context: *mut c_void,
            operation_id: u64,
            _key: CitizenSdkHostWalletKeyRefV1,
            _provisioning: CitizenSdkHostId128,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostStatusCompletionV1,
        ) -> i32 {
            let fake = unsafe { fake_vault(host_context) };
            if *fake.retired.lock().unwrap() || fake.key_owner.lock().unwrap().is_none() {
                return CitizenSdkErrorCode::KeyInvalidated.as_i32();
            }
            // 合成认证仅回报状态，绝不能调用创建或解封来制造成功。 / Synthetic authentication only returns the state, and must not be created or unblocked to make it successful.
            unsafe { complete_status_ok(operation_id, sdk_context, completion) };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_vault_retire(
            host_context: *mut c_void,
            operation_id: u64,
            _wallet_key: CitizenSdkHostWalletKeyRefV1,
            _cleanup_operation_id: CitizenSdkHostId128,
            sdk_context: *mut c_void,
            completion: CitizenSdkHostStatusCompletionV1,
        ) -> i32 {
            // SAFETY: 退休只改变本测试拥有的合成金库。 / SAFETY: Retirement only changes the synthetic vault owned by this test.
            *unsafe { fake_vault(host_context) }.retired.lock().unwrap() = true;
            // SAFETY：假货在持久无操作后同步完成。 / SAFETY: the fake completes synchronously after its durable no-op.
            unsafe { complete_status_ok(operation_id, sdk_context, completion) };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        unsafe extern "C" fn fake_wallet_key_presence(
            context: *mut c_void,
            operation: u64,
            wallet: u32,
            token: *mut c_void,
            complete: CitizenSdkHostBoolCompletionV1,
        ) -> i32 {
            let state = unsafe { fake_vault(context) };
            let present = state
                .key_owner
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|key| key.0 == wallet)
                && !*state.retired.lock().unwrap();
            let result = CitizenSdkHostBoolResultV1 {
                host_operation_id: operation,
                value: u8::from(present),
                ..CitizenSdkHostBoolResultV1::default()
            };
            unsafe { complete.unwrap()(token, &result) };
            CitizenSdkErrorCode::Ok.as_i32()
        }

        fn vault_harness() -> (Box<FakeVault>, HostSecretVault, Arc<Host>) {
            let mut fake = Box::<FakeVault>::default();
            let context = (&mut *fake as *mut FakeVault).cast::<c_void>();
            let vtable = CitizenSdkHostSecretVaultV1 {
                context,
                availability: Some(fake_vault_availability),
                ensure_wallet_kek: Some(fake_vault_ensure),
                has_wallet_kek: Some(fake_vault_has),
                wrap_dek: Some(fake_vault_wrap),
                unwrap_dek: Some(fake_vault_unwrap),
                retire_wallet_kek: Some(fake_vault_retire),
                authorize_add_accounts: Some(fake_vault_authorize_add_accounts),
                has_any_wallet_key: Some(fake_wallet_key_presence),
                ..CitizenSdkHostSecretVaultV1::default()
            };
            let bridge = test_bridge(Some(vtable));
            let vault = HostSecretVault {
                bridge: Arc::clone(&bridge),
                authorizing: None,
            };
            (fake, vault, bridge)
        }

        #[test]
        fn add_authorization_never_initializes_or_unwraps_a_key() {
            let (fake, vault, _bridge) = vault_harness();
            let generation = VaultGeneration::from_bytes([81; 16]);
            assert!(block_on(vault.authorize_add_accounts([82; 16], 0, generation)).is_err());
            block_on(vault.ensure_wallet_key([83; 16], 0, generation)).unwrap();
            block_on(vault.authorize_add_accounts([82; 16], 0, generation)).unwrap();
            assert_eq!(*fake.ensure_calls.lock().unwrap(), 1);
            assert!(fake.unwrap_operations.lock().unwrap().is_empty());
            assert!(fake.seen_plaintext_deks.lock().unwrap().is_empty());
            *fake.retired.lock().unwrap() = true;
            assert!(block_on(vault.authorize_add_accounts([84; 16], 0, generation)).is_err());
        }

        #[test]
        fn wrapping_reuses_initialized_key_without_rebinding_and_retirement_stays_final() {
            let (fake, vault, bridge) = vault_harness();
            let secret_ref = test_secret_ref(1, 2, 3, 4);
            let seal = || {
                block_on(vault.seal(
                    [8; 16],
                    secret_ref,
                    SecretBuffer::try_new(vec![6; 32]).unwrap(),
                ))
            };
            assert_eq!(
                seal().unwrap_err().code(),
                ContractErrorCode::KeyInvalidated
            );
            assert_eq!(*fake.ensure_calls.lock().unwrap(), 0);
            assert!(
                !block_on(vault.has_wallet_key(secret_ref.wallet_index(), secret_ref.generation()))
                    .unwrap()
            );
            block_on(vault.ensure_wallet_key([5; 16], secret_ref.wallet_index(), secret_ref.generation()))
                .unwrap();
            assert!(seal().is_ok(), "另一追加操作应复用原钥");
            assert!(
                block_on(vault.has_wallet_key(secret_ref.wallet_index(), secret_ref.generation())).unwrap()
            );
            assert_eq!(*fake.ensure_calls.lock().unwrap(), 1);
            assert_eq!(
                block_on(vault.ensure_wallet_key(
                    [8; 16],
                    secret_ref.wallet_index(),
                    secret_ref.generation()
                ))
                .unwrap_err()
                .code(),
                ContractErrorCode::KeyInvalidated,
                "另一操作不能抢占创建归属"
            );
            block_on(vault.delete_wallet_key([9; 16], secret_ref.wallet_index(), secret_ref.generation()))
                .unwrap();
            assert!(
                !block_on(vault.has_wallet_key(secret_ref.wallet_index(), secret_ref.generation()))
                    .unwrap()
            );
            assert_eq!(
                seal().unwrap_err().code(),
                ContractErrorCode::KeyInvalidated
            );
            assert_eq!(
                block_on(vault.ensure_wallet_key(
                    [5; 16],
                    secret_ref.wallet_index(),
                    secret_ref.generation()
                ))
                .unwrap_err()
                .code(),
                ContractErrorCode::KeyInvalidated
            );
            assert_eq!(bridge.pending_count().unwrap(), 0);
        }

        fn rebuild_envelope(
            original: &EncryptedSecretEnvelope,
            digest: [u8; 32],
            ciphertext: Vec<u8>,
        ) -> EncryptedSecretEnvelope {
            EncryptedSecretEnvelope::try_new(
                original.format_version(),
                Hash32Bytes::from_bytes(digest),
                ciphertext,
            )
            .unwrap_or_else(|error| panic!("test envelope rebuild failed: {error}"))
        }

        #[test]
        fn private_view_authorizing_uses_actual_operation_id_and_rejection_drains_without_unwrap() {
            let (fake, ordinary, bridge) = vault_harness();
            let secret_ref = test_secret_ref(7, 8, 9, 10);
            block_on(ordinary.ensure_wallet_key(
                [11; 16],
                secret_ref.wallet_index(),
                secret_ref.generation(),
            ))
            .unwrap();
            // 复用既有公开测试材料，只记录非秘密 operation_id，不打印密钥或密文。 / Reuse the existing public test materials, only record the non-secret operation_id, and do not print the key or ciric text.
            let envelope = block_on(ordinary.seal(
                [11; 16],
                secret_ref,
                SecretBuffer::try_new(vec![0x37; 32]).unwrap_or_else(|_| panic!("公开测试材料")),
            ))
            .unwrap_or_else(|_| panic!("fixture seal"));
            for code in [
                CitizenSdkErrorCode::Cancelled as i32,
                CitizenSdkErrorCode::Integrity as i32,
                -1,
            ] {
                let notified = Arc::new(Mutex::new(Vec::new()));
                let recorded = Arc::clone(&notified);
                let view_vault = HostSecretVault {
                    bridge: Arc::clone(&bridge),
                    authorizing: Some(Arc::new(move |id| {
                        recorded
                            .lock()
                            .unwrap_or_else(|_| panic!("测试通知记录锁损坏"))
                            .push(id);
                        code
                    })),
                };
                assert!(block_on(view_vault.open(secret_ref, envelope.clone())).is_err());
                assert_eq!(
                    notified
                        .lock()
                        .unwrap_or_else(|_| panic!("测试通知记录锁损坏"))
                        .len(),
                    1
                );
                assert!(fake
                    .unwrap_operations
                    .lock()
                    .unwrap_or_else(|_| panic!("测试操作记录锁损坏"))
                    .is_empty());
                assert_eq!(
                    bridge.pending_count().unwrap_or_else(|_| panic!("pending")),
                    0
                );
            }
            let notified = Arc::new(Mutex::new(Vec::new()));
            let recorded = Arc::clone(&notified);
            let view_vault = HostSecretVault {
                bridge: Arc::clone(&bridge),
                authorizing: Some(Arc::new(move |id| {
                    recorded
                        .lock()
                        .unwrap_or_else(|_| panic!("测试通知记录锁损坏"))
                        .push(id);
                    0
                })),
            };
            drop(
                block_on(view_vault.open(secret_ref, envelope.clone()))
                    .unwrap_or_else(|_| panic!("view open")),
            );
            let notifications = notified
                .lock()
                .unwrap_or_else(|_| panic!("测试通知记录锁损坏"))
                .clone();
            assert_eq!(
                notifications,
                *fake
                    .unwrap_operations
                    .lock()
                    .unwrap_or_else(|_| panic!("测试操作记录锁损坏"))
            );
            assert_ne!(notifications[0], 0);
            drop(block_on(ordinary.open(secret_ref, envelope)).unwrap_or_else(|_| panic!("ordinary open")));
            assert_eq!(
                notified
                    .lock()
                    .unwrap_or_else(|_| panic!("测试通知记录锁损坏"))
                    .len(),
                1,
                "同 Host 普通认证不应误带查看归属"
            );
            assert_eq!(
                bridge.pending_count().unwrap_or_else(|_| panic!("pending")),
                0
            );
        }

        #[test]
        fn rust_aes_gcm_round_trip_binds_every_secret_ref_field_and_hides_the_secret() {
            let (fake, vault, bridge) = vault_harness();
            let expected = test_secret_ref(7, 8, 9, 10);
            block_on(vault.ensure_wallet_key([11; 16], expected.wallet_index(), expected.generation()))
                .unwrap();
            let plaintext = vec![0x37; 32];
            let envelope = block_on(
                vault.seal(
                    [11; 16],
                    expected,
                    SecretBuffer::try_new(plaintext.clone())
                        .unwrap_or_else(|error| panic!("secret fixture failed: {error}")),
                ),
            )
            .unwrap_or_else(|error| panic!("vault seal failed: {error}"));
            let second = block_on(
                vault.seal(
                    [12; 16],
                    expected,
                    SecretBuffer::try_new(plaintext.clone())
                        .unwrap_or_else(|error| panic!("second secret fixture failed: {error}")),
                ),
            )
            .unwrap_or_else(|error| panic!("second vault seal failed: {error}"));

            let opened = block_on(vault.open(expected, envelope.clone()))
                .unwrap_or_else(|error| panic!("vault open failed: {error}"));
            opened.with_secret(|bytes| assert_eq!(bytes, plaintext));

            let seen = fake
                .seen_plaintext_deks
                .lock()
                .unwrap_or_else(|_| panic!("fake vault DEK log is poisoned"));
            assert_eq!(seen.len(), 2);
            assert!(seen.iter().all(|dek| dek.len() == 32 && dek != &plaintext));
            assert_ne!(
                seen[0], seen[1],
                "each envelope requires a fresh random DEK"
            );
            drop(seen);
            assert_ne!(envelope.ciphertext(), second.ciphertext());

            for crossed in [
                test_secret_ref(6, 8, 9, 10),
                test_secret_ref(7, 7, 9, 10),
                test_secret_ref(7, 8, 8, 10),
                test_secret_ref(7, 8, 9, 11),
            ] {
                assert_eq!(
                    block_on(vault.open(crossed, envelope.clone()))
                        .err()
                        .unwrap_or_else(|| panic!("crossed SecretRef must fail"))
                        .code(),
                    ContractErrorCode::Integrity
                );
            }

            // SecretKind 的 v1 只有一个可构造值。验证显式类型标签属于 AAD，未来或宿主伪造的 kind 标签不得复用密文。
            // SecretKind has one constructible v1 value.  Prove its explicit tag
            // is part of AAD; a future/host-forged kind tag cannot reuse ciphertext.
            let mut different_kind_aad = secret_aad(expected);
            *different_kind_aad
                .last_mut()
                .unwrap_or_else(|| panic!("AAD kind tag is missing")) = 2;
            let different_kind_digest: [u8; 32] = Sha256::digest(&different_kind_aad).into();
            let different_kind = rebuild_envelope(
                &envelope,
                different_kind_digest,
                envelope.ciphertext().to_vec(),
            );
            assert_eq!(
                block_on(vault.open(expected, different_kind))
                    .err()
                    .unwrap_or_else(|| panic!("different kind digest must fail"))
                    .code(),
                ContractErrorCode::Integrity
            );
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                0
            );
        }

        #[test]
        fn vault_envelope_rejects_truncation_tampering_and_incomplete_unwrap() {
            let (fake, vault, _) = vault_harness();
            let secret_ref = test_secret_ref(1, 2, 3, 4);
            block_on(vault.ensure_wallet_key([5; 16], secret_ref.wallet_index(), secret_ref.generation()))
                .unwrap();
            let envelope = block_on(
                vault.seal(
                    [5; 16],
                    secret_ref,
                    SecretBuffer::try_new(vec![6; 32])
                        .unwrap_or_else(|error| panic!("secret fixture failed: {error}")),
                ),
            )
            .unwrap_or_else(|error| panic!("vault seal failed: {error}"));
            let digest = *envelope.associated_data_digest().as_bytes();

            let mut truncated = envelope.ciphertext().to_vec();
            let _ = truncated.pop();
            assert!(
                block_on(vault.open(secret_ref, rebuild_envelope(&envelope, digest, truncated))).is_err()
            );

            let mut nonce_tamper = envelope.ciphertext().to_vec();
            nonce_tamper[8] ^= 1;
            assert_eq!(
                block_on(vault.open(
                    secret_ref,
                    rebuild_envelope(&envelope, digest, nonce_tamper)
                ))
                .err()
                .unwrap_or_else(|| panic!("nonce tamper must fail"))
                .code(),
                ContractErrorCode::Integrity
            );

            let wrapped_len = u32::from_le_bytes(
                envelope.ciphertext()[20..24]
                    .try_into()
                    .unwrap_or_else(|_| panic!("wrapped length fixture is malformed")),
            ) as usize;
            let mut wrapped_tamper = envelope.ciphertext().to_vec();
            wrapped_tamper[28] ^= 1;
            assert!(block_on(vault.open(
                secret_ref,
                rebuild_envelope(&envelope, digest, wrapped_tamper)
            ))
            .is_err());

            let mut ciphertext_tamper = envelope.ciphertext().to_vec();
            ciphertext_tamper[28 + wrapped_len] ^= 1;
            assert!(block_on(vault.open(
                secret_ref,
                rebuild_envelope(&envelope, digest, ciphertext_tamper)
            ))
            .is_err());

            let mut bad_wrapped_length = envelope.ciphertext().to_vec();
            bad_wrapped_length[20..24].copy_from_slice(&0_u32.to_le_bytes());
            assert!(block_on(vault.open(
                secret_ref,
                rebuild_envelope(&envelope, digest, bad_wrapped_length)
            ))
            .is_err());

            fake.unwrap_mode.store(1, Ordering::SeqCst);
            assert_eq!(
                block_on(vault.open(secret_ref, envelope.clone()))
                    .err()
                    .unwrap_or_else(|| panic!("incomplete unwrap must fail authentication"))
                    .code(),
                ContractErrorCode::Integrity
            );
            fake.unwrap_mode.store(2, Ordering::SeqCst);
            assert!(block_on(vault.open(secret_ref, envelope)).is_err());

            let mut short_output = [0_u8; 31];
            assert_eq!(
                validate_mutable_dek_view(CitizenSdkMutableBytesView {
                    data: short_output.as_mut_ptr(),
                    len: short_output.len() as u64,
                })
                .err()
                .unwrap_or_else(|| panic!("non-32-byte output must fail"))
                .code(),
                CitizenSdkErrorCode::InvalidArgument
            );
        }

        #[test]
        fn wrong_completion_kind_and_duplicate_never_settle_another_operation() {
            let bridge = test_bridge(None);
            let (bool_id, bool_receiver) = reserve_host_operation(bridge.owner_id, PendingKind::Bool, None)
                .unwrap_or_else(|error| panic!("bool reserve failed: {error}"));
            let status = CitizenSdkHostStatusResultV1 {
                host_operation_id: bool_id,
                ..CitizenSdkHostStatusResultV1::default()
            };
            unsafe { production_status_completion(operation_token(bool_id), &status) };
            unsafe { production_status_completion(operation_token(bool_id), &status) };
            let error = block_on(bool_receiver)
                .unwrap_or_else(|_| panic!("bool receiver was cancelled"))
                .err()
                .unwrap_or_else(|| panic!("wrong completion kind must fail"));
            assert_eq!(error.code(), ContractErrorCode::Integrity);
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                0
            );
        }

        #[test]
        fn every_non_null_completion_rejects_crossed_real_identities_before_claim() {
            let bridge = test_bridge(None);
            let (status_id, mut status_receiver) = bridge
                .reserve_operation(PendingKind::Status, None)
                .unwrap_or_else(|error| panic!("status reserve failed: {error}"));
            let (bool_id, mut bool_receiver) = bridge
                .reserve_operation(PendingKind::Bool, None)
                .unwrap_or_else(|error| panic!("bool reserve failed: {error}"));
            let (availability_id, mut availability_receiver) = bridge
                .reserve_operation(PendingKind::VaultAvailability, None)
                .unwrap_or_else(|error| panic!("availability reserve failed: {error}"));
            let (wrapped_id, mut wrapped_receiver) = bridge
                .reserve_operation(
                    PendingKind::WrappedDek,
                    Some(Zeroizing::new(vec![
                        0x11;
                        CITIZENSDK_HOST_DEK_BYTES as usize
                    ])),
                )
                .unwrap_or_else(|error| panic!("wrapped DEK reserve failed: {error}"));
            let (unwrapped_id, mut unwrapped_receiver) = bridge
                .reserve_operation(
                    PendingKind::UnwrappedDek,
                    Some(Zeroizing::new(vec![
                        0x22;
                        CITIZENSDK_HOST_DEK_BYTES as usize
                    ])),
                )
                .unwrap_or_else(|error| panic!("unwrapped DEK reserve failed: {error}"));

            // 每个结果都故意携带另一个实时操作的ID。 足够的 回调接收自己的真实令牌，因此五种操作中没有一个 可能会从待定到完成或结算其接收者。
            // Every result deliberately carries another live operation's ID. The
            // callback receives its own real token, so none of the five operations
            // may move from pending to completing or settle its receiver.
            let status_result = CitizenSdkHostStatusResultV1 {
                host_operation_id: bool_id,
                ..CitizenSdkHostStatusResultV1::default()
            };
            unsafe { production_status_completion(operation_token(status_id), &status_result) };
            assert_host_operation_unclaimed(status_id, PendingKind::Status, &mut status_receiver);

            let bool_result = CitizenSdkHostBoolResultV1 {
                host_operation_id: availability_id,
                ..CitizenSdkHostBoolResultV1::default()
            };
            unsafe { production_bool_completion(operation_token(bool_id), &bool_result) };
            assert_host_operation_unclaimed(bool_id, PendingKind::Bool, &mut bool_receiver);

            let availability_result = CitizenSdkHostVaultAvailabilityResultV1 {
                host_operation_id: wrapped_id,
                ..CitizenSdkHostVaultAvailabilityResultV1::default()
            };
            unsafe {
                production_vault_availability_completion(
                    operation_token(availability_id),
                    &availability_result,
                )
            };
            assert_host_operation_unclaimed(
                availability_id,
                PendingKind::VaultAvailability,
                &mut availability_receiver,
            );

            let wrapped_result = CitizenSdkHostBytesResultV1 {
                host_operation_id: unwrapped_id,
                kind: CitizenSdkHostBytesKind::WrappedDek as u32,
                ..CitizenSdkHostBytesResultV1::default()
            };
            unsafe { production_wrapped_dek_completion(operation_token(wrapped_id), &wrapped_result) };
            assert_host_operation_unclaimed(wrapped_id, PendingKind::WrappedDek, &mut wrapped_receiver);

            let unwrapped_result = CitizenSdkHostStatusResultV1 {
                host_operation_id: status_id,
                ..CitizenSdkHostStatusResultV1::default()
            };
            unsafe { production_status_completion(operation_token(unwrapped_id), &unwrapped_result) };
            assert_host_operation_unclaimed(
                unwrapped_id,
                PendingKind::UnwrappedDek,
                &mut unwrapped_receiver,
            );
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("crossed completion scan failed: {error}")),
                5
            );

            // 空结果没有结果ID交叉检查和故意 保持由其真实令牌选择的操作的终端。
            // Null results have no result ID to cross-check and intentionally
            // remain terminal for the operation selected by their real token.
            unsafe {
                production_status_completion(operation_token(status_id), std::ptr::null());
                production_bool_completion(operation_token(bool_id), std::ptr::null());
                production_vault_availability_completion(
                    operation_token(availability_id),
                    std::ptr::null(),
                );
                production_wrapped_dek_completion(operation_token(wrapped_id), std::ptr::null());
                production_status_completion(operation_token(unwrapped_id), std::ptr::null());
            }
            assert_terminal_integrity(status_receiver);
            assert_terminal_integrity(bool_receiver);
            assert_terminal_integrity(availability_receiver);
            assert_terminal_integrity(wrapped_receiver);
            assert_terminal_integrity(unwrapped_receiver);
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("post-null completion scan failed: {error}")),
                0
            );
        }

        #[test]
        fn mismatched_result_id_is_ignored_but_null_first_completion_is_terminal() {
            let bridge = test_bridge(None);
            let (status_id, mut status_receiver) = bridge
                .reserve_operation(PendingKind::Status, None)
                .unwrap_or_else(|error| panic!("status reserve failed: {error}"));
            let wrong_id = CitizenSdkHostStatusResultV1 {
                host_operation_id: 0,
                ..CitizenSdkHostStatusResultV1::default()
            };
            unsafe { production_status_completion(operation_token(status_id), &wrong_id) };
            assert_host_operation_unclaimed(status_id, PendingKind::Status, &mut status_receiver);

            unsafe { production_status_completion(operation_token(status_id), std::ptr::null()) };
            assert_terminal_integrity(status_receiver);

            // 稍后的非空完成无法修复空终止的操作。 / A later non-null completion cannot repair the null-terminated op.
            let corrected = CitizenSdkHostStatusResultV1 {
                host_operation_id: status_id,
                ..CitizenSdkHostStatusResultV1::default()
            };
            unsafe { production_status_completion(operation_token(status_id), &corrected) };

            let (bool_id, bool_receiver) = bridge
                .reserve_operation(PendingKind::Bool, None)
                .unwrap_or_else(|error| panic!("bool reserve failed: {error}"));
            unsafe { production_bool_completion(operation_token(bool_id), std::ptr::null()) };
            let error = block_on(bool_receiver)
                .unwrap_or_else(|_| panic!("bool receiver was cancelled"))
                .err()
                .unwrap_or_else(|| panic!("null first completion must fail"));
            assert_eq!(error.code(), ContractErrorCode::Integrity);
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                0
            );
        }

        #[test]
        fn unknown_synchronous_status_rejects_without_leaking_pending_state() {
            let bridge = test_bridge(None);
            let error = block_on(bridge.call_status(|_, _, _| i32::MAX))
                .err()
                .unwrap_or_else(|| panic!("unknown host status must fail"));
            assert_eq!(error.code(), ContractErrorCode::Internal);
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|count| panic!("pending count failed: {count}")),
                0
            );
        }

        #[test]
        fn operation_gate_linearizes_close_reserve_scan_and_reopen() {
            use std::{sync::Barrier, thread};

            let bridge = test_bridge(None);
            bridge
                .close_operation_gate()
                .unwrap_or_else(|error| panic!("initial gate close failed: {error}"));
            bridge
                .close_operation_gate()
                .unwrap_or_else(|error| panic!("idempotent gate close failed: {error}"));
            assert_eq!(
                bridge
                    .reserve_operation(PendingKind::Status, None)
                    .err()
                    .unwrap_or_else(|| panic!("closed gate must reject"))
                    .code(),
                ContractErrorCode::InvalidState
            );
            bridge
                .reopen_operation_gate()
                .unwrap_or_else(|error| panic!("gate reopen failed: {error}"));
            bridge
                .reopen_operation_gate()
                .unwrap_or_else(|error| panic!("idempotent gate reopen failed: {error}"));

            for _ in 0..32 {
                bridge
                    .reopen_operation_gate()
                    .unwrap_or_else(|error| panic!("loop gate reopen failed: {error}"));
                let barrier = Arc::new(Barrier::new(2));
                let reserve_bridge = Arc::clone(&bridge);
                let reserve_barrier = Arc::clone(&barrier);
                let reserve = thread::spawn(move || {
                    reserve_barrier.wait();
                    reserve_bridge.reserve_operation(PendingKind::Status, None)
                });
                barrier.wait();
                bridge
                    .close_operation_gate()
                    .unwrap_or_else(|error| panic!("racing gate close failed: {error}"));
                let reserved = reserve
                    .join()
                    .unwrap_or_else(|_| panic!("reserve thread panicked"));
                match reserved {
                    Ok((operation_id, receiver)) => {
                        // 若 reserve 先完成线性化，close 返回时条目必已可见，因此扫描不能漏掉它。
                        // If reserve linearized first, the entry is already visible
                        // when close returns and therefore cannot be missed by scan.
                        assert_eq!(
                            bridge.pending_count().unwrap_or_else(|error| {
                                panic!("post-close pending scan failed: {error}")
                            }),
                            1
                        );
                        drop(receiver);
                        let result = CitizenSdkHostStatusResultV1 {
                            host_operation_id: operation_id,
                            ..CitizenSdkHostStatusResultV1::default()
                        };
                        unsafe { production_status_completion(operation_token(operation_id), &result) };
                    }
                    Err(error) => {
                        // 若 close 先完成线性化，reserve 会被拒绝，且不存在隐藏的 pending 条目。
                        // If close linearized first, the reserve is rejected and no
                        // hidden pending entry exists.
                        assert_eq!(error.code(), ContractErrorCode::InvalidState);
                        assert_eq!(
                            bridge
                                .pending_count()
                                .unwrap_or_else(|count| { panic!("closed pending scan failed: {count}") }),
                            0
                        );
                    }
                }
            }
            bridge
                .reopen_operation_gate()
                .unwrap_or_else(|error| panic!("final gate reopen failed: {error}"));
        }

        #[test]
        fn claimed_completion_remains_outstanding_until_sdk_completion_finishes() {
            use std::{sync::mpsc, thread};

            let bridge = test_bridge(None);
            let (operation_id, receiver) = bridge
                .reserve_operation(PendingKind::Status, None)
                .unwrap_or_else(|error| panic!("status reserve failed: {error}"));
            bridge
                .close_operation_gate()
                .unwrap_or_else(|error| panic!("host gate close failed: {error}"));

            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let completion = thread::spawn(move || {
                complete_host_operation(operation_id, PendingKind::Status, move |_, _| {
                    entered_tx
                        .send(())
                        .unwrap_or_else(|error| panic!("completion entry signal failed: {error}"));
                    release_rx
                        .recv()
                        .unwrap_or_else(|error| panic!("completion release signal failed: {error}"));
                    Ok(HostCompletion::Status(CitizenSdkErrorCode::Ok))
                });
            });
            entered_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap_or_else(|error| panic!("completion was not claimed: {error}"));

            // 这是关闭后销毁使用的确切未完成的扫描 主机操作门。 待定条目已被宣告，但是 完成路径仍然验证/复制主机内存，并且必须保持 在BUSY中销毁，而不是允许释放实例拥有的状态。
            // This is the exact outstanding scan used by destroy after closing the
            // host-operation gate. The pending entry has already been claimed, but
            // the completion path still validates/copies host memory and must keep
            // destroy in BUSY rather than allowing instance-owned state to be freed.
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("completion scan failed: {error}")),
                1
            );

            release_tx
                .send(())
                .unwrap_or_else(|error| panic!("completion release failed: {error}"));
            completion
                .join()
                .unwrap_or_else(|_| panic!("completion thread panicked"));
            assert!(matches!(
                block_on(receiver).unwrap_or_else(|_| panic!("completion receiver was cancelled")),
                Ok(HostCompletion::Status(CitizenSdkErrorCode::Ok))
            ));
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("post-completion scan failed: {error}")),
                0
            );
            bridge
                .reopen_operation_gate()
                .unwrap_or_else(|error| panic!("host gate reopen failed: {error}"));
        }

        #[test]
        fn cancelled_future_keeps_pending_state_until_safe_late_completion() {
            let bridge = test_bridge(None);
            let deferred = Arc::new(Mutex::new(None));
            let captured = Arc::clone(&deferred);
            let mut future = Box::pin(
                bridge.call_status(move |operation_id, sdk_context, completion| {
                    *captured
                        .lock()
                        .unwrap_or_else(|_| panic!("deferred completion is poisoned")) =
                        Some((operation_id, sdk_context as usize, completion));
                    CitizenSdkErrorCode::Ok.as_i32()
                }),
            );
            let mut context = Context::from_waker(noop_waker_ref());
            assert!(matches!(future.as_mut().poll(&mut context), Poll::Pending));
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                1
            );
            drop(future);

            let (operation_id, sdk_context, completion) = deferred
                .lock()
                .unwrap_or_else(|_| panic!("deferred completion is poisoned"))
                .take()
                .unwrap_or_else(|| panic!("dispatch did not capture completion"));
            let result = CitizenSdkHostStatusResultV1 {
                host_operation_id: operation_id,
                ..CitizenSdkHostStatusResultV1::default()
            };
            unsafe {
                completion.unwrap_or_else(|| panic!("deferred completion is missing"))(
                    sdk_context as *mut c_void,
                    &result,
                )
            };
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                0
            );
            // 重复延迟完成是一个安全的无操作，并且永远不会取消引用 实例指针（sdk_context只是整数操作令牌）。
            // Duplicate late completion is a safe no-op and never dereferences an
            // instance pointer (sdk_context is only the integer operation token).
            unsafe {
                completion.unwrap_or_else(|| panic!("deferred completion is missing"))(
                    sdk_context as *mut c_void,
                    &result,
                )
            };
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                0
            );
        }

        #[test]
        fn cancelled_wrap_future_keeps_rust_owned_dek_valid_only_until_completion() {
            let bridge = test_bridge(None);
            let expected_dek = vec![0x93; CITIZENSDK_HOST_DEK_BYTES as usize];
            let deferred = Arc::new(Mutex::new(None));
            let captured = Arc::clone(&deferred);
            let mut future = Box::pin(bridge.call_wrap_dek(
                Zeroizing::new(expected_dek.clone()),
                move |operation_id, plaintext_dek, sdk_context, completion| {
                    *captured
                        .lock()
                        .unwrap_or_else(|_| panic!("deferred wrap is poisoned")) = Some((
                        operation_id,
                        plaintext_dek.data as usize,
                        plaintext_dek.len,
                        sdk_context as usize,
                        completion,
                    ));
                    CitizenSdkErrorCode::Ok.as_i32()
                },
            ));
            let mut context = Context::from_waker(noop_waker_ref());
            assert!(matches!(future.as_mut().poll(&mut context), Poll::Pending));
            drop(future);

            let (operation_id, dek_pointer, dek_len, sdk_context, completion) = deferred
                .lock()
                .unwrap_or_else(|_| panic!("deferred wrap is poisoned"))
                .take()
                .unwrap_or_else(|| panic!("wrap dispatch did not run"));
            assert_eq!(dek_len, CITIZENSDK_HOST_DEK_BYTES);
            // SAFETY：取消仅丢弃接收器；待注册 拥有这个归零缓冲区，直到下面的第一个完成。
            // SAFETY: cancellation drops only the receiver; the pending registry
            // owns this zeroizing buffer until the first completion below.
            assert_eq!(
                unsafe {
                    std::slice::from_raw_parts(
                        dek_pointer as *const u8,
                        usize::try_from(dek_len).unwrap_or_else(|_| panic!("DEK length exceeds usize")),
                    )
                },
                expected_dek
            );
            let wrapped = vec![0x39; 32];
            let result = CitizenSdkHostBytesResultV1 {
                host_operation_id: operation_id,
                kind: CitizenSdkHostBytesKind::WrappedDek as u32,
                bytes: input_view(&wrapped),
                ..CitizenSdkHostBytesResultV1::default()
            };
            unsafe {
                completion.unwrap_or_else(|| panic!("wrap completion is missing"))(
                    sdk_context as *mut c_void,
                    &result,
                )
            };
            assert_eq!(
                bridge
                    .pending_count()
                    .unwrap_or_else(|error| panic!("pending count failed: {error}")),
                0
            );
            // 完成之后故意不再读取此指针：其所有者已在该线性化点将内存清零并释放。
            // The pointer is deliberately never read after completion: its owner
            // has zeroized and released the allocation at that linearization point.
        }

        #[test]
        fn vault_table_requires_each_physical_callback_before_use() {
            let (fake, vault, _) = vault_harness();
            let config = vault.bridge.vault.unwrap().0;
            validate_secret_vault_v1(&config).unwrap();
            let missing: [fn(&mut CitizenSdkHostSecretVaultV1); 8] = [
                |v| v.availability = None,
                |v| v.ensure_wallet_kek = None,
                |v| v.has_wallet_kek = None,
                |v| v.wrap_dek = None,
                |v| v.unwrap_dek = None,
                |v| v.retire_wallet_kek = None,
                |v| v.authorize_add_accounts = None,
                |v| v.has_any_wallet_key = None,
            ];
            for remove in missing {
                let mut value = config;
                remove(&mut value);
                assert!(validate_secret_vault_v1(&value).is_err());
            }
            let mut value = config;
            value.struct_size -= 1;
            assert!(validate_secret_vault_v1(&value).is_err());
            value = config;
            value.abi_version += 1;
            assert!(validate_secret_vault_v1(&value).is_err());
            assert_eq!(*fake.ensure_calls.lock().unwrap(), 0);
            assert!(fake.unwrap_operations.lock().unwrap().is_empty());
            assert!(fake.seen_plaintext_deks.lock().unwrap().is_empty());
        }

        #[test]
        fn physical_key_presence_uses_the_same_vault_and_tracks_retirement() {
            let (fake, vault, _) = vault_harness();
            assert!(!block_on(vault.has_any_wallet_key(7)).unwrap());
            let generation = VaultGeneration::from_bytes([71; 16]);
            block_on(vault.ensure_wallet_key([72; 16], 7, generation)).unwrap();
            assert!(block_on(vault.has_any_wallet_key(7)).unwrap());
            assert!(!block_on(vault.has_any_wallet_key(8)).unwrap());
            block_on(vault.delete_wallet_key([73; 16], 7, generation)).unwrap();
            assert!(!block_on(vault.has_any_wallet_key(7)).unwrap());
            assert_eq!(*fake.ensure_calls.lock().unwrap(), 1);
            assert!(fake.unwrap_operations.lock().unwrap().is_empty());
        }

        use crate::abi::value::{CITIZENSDK_HOST_DEK_BYTES, CitizenSdkMutableBytesView, CitizenSdkHostVaultAvailability, CitizenSdkHostBytesKind, CitizenSdkHostId128, CitizenSdkHostWalletKeyRefV1, CitizenSdkHostStatusResultV1, CitizenSdkHostBoolResultV1, CitizenSdkHostVaultAvailabilityResultV1, CitizenSdkHostBytesResultV1, CitizenSdkHostStatusCompletionV1, CitizenSdkHostBoolCompletionV1, CitizenSdkHostVaultAvailabilityCompletionV1, CitizenSdkHostBytesCompletionV1, CitizenSdkHostSecretVaultV1, validate_secret_vault_v1, validate_mutable_dek_view};
    }
}

#[allow(unsafe_code)]
pub mod abi {
    //! 提供账户和钱包C接口，同步接收敏感输入并管理受控私钥查看资源。 / Provide account and wallet C interface, receive sensitive input synchronously and manage controlled private key to view resources.

    use std::collections::HashMap;
    use std::panic::catch_unwind;
    use std::panic::AssertUnwindSafe;
    use std::ptr;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::MutexGuard;
    use std::sync::OnceLock;

    use crate::chain::AccountId32;
    use crate::chain::FinalizedAccountBalance;
    use crate::capability::Modules;
    use crate::wallet::vault::SecretBuffer;
    use crate::wallet::model::WalletAccount;
    use crate::wallet::model::WalletOrigin;
    use crate::wallet::model::WalletProfile;
    use crate::wallet::model::WalletRecord;
    use crate::wallet::model::WalletSignMode;
    #[cfg(feature = "chain")]
    use crate::chain::account::BestFeeSnapshot;
    use crate::error::EngineError;
    use crate::wallet::PreparedWalletCreation;
    use crate::wallet::input::WalletWordCount;
    use zeroize::Zeroizing;

    use crate::abi::{account_id_from_pointer, account_id_to_abi, ensure_copy_destination, module_unsupported, utf8};
    use crate::abi::accept_and_write;
    use crate::abi::block_to_abi;
    use crate::abi::copy_to_host;
    use crate::abi::copy_view;
    use crate::abi::error::FfiError;
    use crate::abi::error::FfiResult;
    use crate::abi::ffi_status;

    use crate::abi::ownership;
    use crate::abi::ownership::DefaultAccountChangePayload;
    use crate::abi::ownership::ResultPayload;
    use crate::abi::read_versioned;
    use crate::abi::require_output;
    use crate::abi::value::*;
    use crate::abi::validate_output_versioned;
    use crate::abi::wrong_result;
    use crate::runtime::Runtime;

    #[no_mangle]
    /// 读取连续、已验证的 finalized 区块范围。 / Read the continuous and verified finalized block range.
    /// # # 安全要求 / Safety
    /// out_request_id 可写。 / out_request_id can be written.
    pub unsafe extern "C" fn citizensdk_get_finalized_block_range(
        handle: CitizenSdkHandle, start: u64, end: u64, out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(feature = "chain")]
        { ffi_status(|| {
            crate::chain::validated_finalized_block_range_len(start, end)?;
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let blocks = runtime.drive(runtime.engine().finalized_block_range(start, end))??;
                Ok(ResultPayload::BlockRange(blocks))
            })
        }) }
        #[cfg(not(feature = "chain"))]
        { let _ = (handle, start, end, out_request_id);
          ffi_status(|| Err(module_unsupported("chain"))) }
    }

    #[no_mangle]
    /// 只复制本次范围的数量及指定块；out_block 为 NULL 时只读数量。 / Only copy the number of this range and the specified block; when out_block is NULL, the read-only quantity.
    /// # # 安全要求 / Safety
    /// out_count 必须可写，非 NULL 的 out_block 必须是受支持的可写 ABI 值。 / out_count must be writable, and non-NULL out_block must be a supported writable ABI value.
    pub unsafe extern "C" fn citizensdk_result_get_block_range(
        result: CitizenSdkResultHandle, index: u32, out_count: *mut u32,
        out_block: *mut CitizenSdkBlockRef,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_count, "block range count")?;
            let (count, block) = ownership::with_result(result, |owned| {
                let ResultPayload::BlockRange(blocks) = &owned.payload else {
                    return Err(wrong_result("block range"));
                };
                let count = checked_count(blocks.len(), "block range")?;
                let block = if out_block.is_null() { None } else {
                    let value = blocks.get(index as usize).ok_or_else(|| FfiError::invalid("block range index"))?;
                    Some(block_to_abi((*value).into()))
                };
                Ok((count, block))
            })?;
            if let Some(block) = block {
                validate_output_versioned(out_block, "block range item")?;
                ptr::write(out_block, block);
            }
            ptr::write(out_count, count);
            Ok(())
        })
    }

    #[no_mangle]
    /// 同步处理公开链协议字节；调用方不传入节点或宿主回调。 / Synchronously process the public chain protocol bytes; the caller does not pass the node or host callback.
    /// # # 安全要求 / Safety
    /// 输入在本调用期间可读；out_required 及提供的输出缓冲区可写。 / The input is readable during this call; out_required and the output buffer provided can be written.
    pub unsafe extern "C" fn citizensdk_chain_codec(
        metadata: CitizenSdkBytesView,
        request: CitizenSdkBytesView,
        output: *mut u8,
        capacity: u64,
        out_required: *mut u64,
    ) -> i32 {
        #[cfg(feature = "chain")]
        { ffi_status(|| {
            let metadata = copy_view(metadata, "runtime metadata", 8 * 1024 * 1024)?;
            let request = copy_view(request, "chain codec request", 1024 * 1024)?;
            let value = crate::chain::codec::chain_codec(&metadata, &request)?;
            copy_to_host(value, output, capacity, out_required)
        }) }
        #[cfg(not(feature = "chain"))]
        { let _ = (metadata, request, output, capacity, out_required);
          ffi_status(|| Err(module_unsupported("chain"))) }
    }

    const MAX_WALLET_SECRET_INPUT_BYTES: usize = 1024;
    const MAX_NAME_INPUT_BYTES: usize = 1024;
    // 传入批次与热账户可选序号独立；保留现有C接口批次数量边界。 / The input batch is independent of the optional serial number of the hot account; the existing C interface batch quantity boundary is retained.
    const MAX_ACCOUNT_BATCH: usize = 1990;
    const MAX_WALLET_CATALOG_ACCOUNTS: usize =
        crate::wallet::model::MAX_WALLET_ACCOUNTS + crate::wallet::model::MAX_COLD_WALLET_ACCOUNTS;

    /// 钱包写入沿同一请求调度器执行；额外预留失效事件，不复制请求/取消状态机。 / Wallet writing is executed along the same request dispatcher; additional invalidation events are reserved, and the request/cancellation status machine is not copied.
    /// 即使清理在持久提交后失败也必须通知回读，不能把“返回错误”等同“目录未改变”。 / Request a reread even if cleanup fails after a persistent commit; an error return does not imply an unchanged directory.
    unsafe fn accept_wallet_change_and_write<F>(
        runtime: Arc<Runtime>,
        out_request_id: *mut CitizenSdkRequestId,
        cancellable: bool,
        operation: F,
    ) -> FfiResult<()>
    where
        F: FnOnce(
                &Arc<Runtime>,
                CitizenSdkRequestId,
                Option<crate::abi::requests::RequestCancellation>,
            ) -> FfiResult<ResultPayload>
            + Send
            + 'static,
    {
        require_output(out_request_id, "out_request_id")?;
        let notification = runtime.reserve_wallet_changed()?;
        let request_id = crate::abi::requests::accept(
            runtime,
            cancellable,
            move |runtime, request_id, cancellation| {
                let outcome = operation(runtime, request_id, cancellation);
                // 槽已预留，正常发送不会QueueFull；dispatcher损坏由既有生命周期处理。 / The slot has been reserved, and the normal transmission will not QueueFull; dispatcher damage is handled by the existing lifecycle.
                // 通知错误不得把已经提交的业务结果改写成“未提交”，诱导宿主重复操作。 / Notification errors shall not rewrite the submitted business results to "not submitted" to induce the host to repeat the operation.
                let _ = runtime.publish_wallet_changed(notification);
                outcome
            },
        )?;
        ptr::write(out_request_id, request_id);
        Ok(())
    }

    /// 取消必须排空已受理的金库回调；Core在认证后、保存边界重新检查，不能丢弃借用。 / Cancellation must drain accepted vault callbacks; Core rechecks after authentication and at the save boundary, without abandoning a borrow.
    /// 已经完成持久提交时保留成功结果，避免误报取消导致重复添加。 / Keep the successful result when the persistent submission has been completed to avoid repeated additions caused by false alarm cancellation.
    async fn add_accounts_or_cancellation<F, T>(
        operation: F,
        cancellation: Option<crate::abi::requests::RequestCancellation>,
        cancelled: Arc<AtomicBool>,
    ) -> Result<T, EngineError>
    where
        F: std::future::Future<Output = Result<T, EngineError>>,
    {
        use futures_util::FutureExt;
        let Some(cancellation) = cancellation else {
            return operation.await;
        };
        let operation = operation.fuse();
        let cancellation = cancellation.fuse();
        futures_util::pin_mut!(operation, cancellation);
        futures_util::select_biased! {
            _ = cancellation => { cancelled.store(true, Ordering::Release); operation.await },
            result = operation => result,
        }
    }

    struct PrivateKeyViewSlot {
        view_id: u64,
        request_id: CitizenSdkRequestId,
        runtime: Arc<Runtime>,
        core: Arc<crate::engine::InternalPrivateKeyView>,
        callbacks: CitizenSdkPrivateKeyReceiverV1,
    }

    static NEXT_PRIVATE_KEY_VIEW: AtomicU64 = AtomicU64::new(1);
    static PRIVATE_KEY_VIEWS: OnceLock<Mutex<HashMap<u64, Arc<PrivateKeyViewSlot>>>> = OnceLock::new();

    fn private_key_views() -> &'static Mutex<HashMap<u64, Arc<PrivateKeyViewSlot>>> {
        PRIVATE_KEY_VIEWS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn private_key_view_slot(
        handle: CitizenSdkHandle,
        view_id: u64,
    ) -> FfiResult<Arc<PrivateKeyViewSlot>> {
        crate::abi::ownership::get_instance(handle)?;
        private_key_views()
            .lock()
            .map_err(|_| FfiError::internal("安全查看注册表已损坏"))?
            .get(&view_id)
            .filter(|slot| slot.runtime.handle() == handle)
            .cloned()
            .ok_or_else(|| {
                FfiError::new(
                    CitizenSdkErrorCode::NotFound,
                    "查看不属于此 SDK 实例或已结束",
                )
            })
    }

    fn private_key_view_error(code: CitizenSdkErrorCode) -> EngineError {
        if code == CitizenSdkErrorCode::Cancelled {
            EngineError::Cancelled
        } else {
            crate::wallet::host::host_error(code, "SDK 内部安全查看阶段失败").into()
        }
    }

    /// 所有回调都在注册表和 Core 通知锁之外执行；通知本身算在生命周期排空中。 / Execute every callback outside registry and Core notification locks; notification itself counts toward lifecycle draining.
    fn pump_private_key_view(slot: &Arc<PrivateKeyViewSlot>) -> FfiResult<()> {
        while let Some(notification) = slot.core.take_notification()? {
            let code = notification.map_or_else(
                |error| FfiError::from(error).code,
                |_| CitizenSdkErrorCode::Ok,
            );
            let settled = slot
                .callbacks
                .settled
                .ok_or_else(|| FfiError::internal("安全查看 settled 回调缺失"))?;
            // SAFETY: open 已验证函数存在；Core notifying 租约阻止反调 finish 提前释放 context。 / SAFETY: open verified function exists; Core notifying lease prevents reverse finish to release context in advance.
            unsafe { settled(slot.callbacks.context, slot.view_id, code as i32) };
            slot.core.finish_notification()?;
        }
        if let Some(outcome) = slot.core.take_completion()? {
            private_key_views()
                .lock()
                .map_err(|_| FfiError::internal("安全查看注册表已损坏"))?
                .remove(&slot.view_id);
            slot.runtime.complete_request(
                slot.request_id,
                outcome
                    .map(|()| ResultPayload::Empty)
                    .map_err(FfiError::from),
            );
        }
        Ok(())
    }

    fn enqueue_private_key_view(slot: &Arc<PrivateKeyViewSlot>) -> FfiResult<()> {
        let display = slot
            .callbacks
            .receive
            .ok_or_else(|| FfiError::internal("安全查看 display 回调缺失"))?;
        let job = Arc::clone(slot);
        crate::abi::requests::execute_private_view(move || {
            // 捕获整个阶段的 Rust panic，不打印秘密或 panic payload；授权 future 不做取消竞速。 / Capture the whole stage of Rust panic, do not print secret or panic payload; authorize future do not cancel the race.
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                job.runtime
                    .drive(job.core.run_work(|bytes| {
                        // SAFETY: Core 已复核账户/代际/公钥/取消状态，bytes 仅在本次同步调用内有效。 / SAFETY: Core has reviewed the account/generational/public key/cancellation status, and bytes is only valid in this synchronization call.
                        let code = unsafe {
                            display(
                                job.callbacks.context,
                                job.view_id,
                                CitizenSdkBytesView {
                                    data: bytes.as_ptr(),
                                    len: bytes.len() as u64,
                                },
                            )
                        };
                        match crate::abi::value::decode_host_error_code(code) {
                            Ok(CitizenSdkErrorCode::Ok) => Ok(()),
                            Ok(code) => Err(private_key_view_error(code)),
                            Err(_) => Err(private_key_view_error(CitizenSdkErrorCode::Internal)),
                        }
                    }))
                    .map_err(|error| private_key_view_error(error.code))?
            }))
            .unwrap_or_else(|_| Err(private_key_view_error(CitizenSdkErrorCode::Panic)));
            if let Err(error) = outcome {
                let _ = job.core.fail(error);
            }
            // working 仍为真时先发阶段通知，settled 内 finish 也不能提前结束此作业。 / When working is still true, the advance stage notification is issued, and the finish in the settled cannot end this homework in advance.
            let _ = pump_private_key_view(&job);
            let _ = job.core.release_work();
            if matches!(job.core.reserve_work(), Ok(true)) {
                if let Err(error) = enqueue_private_key_view(&job) {
                    let _ = job.core.fail(private_key_view_error(error.code));
                    let _ = job.core.release_work();
                }
            }
            let _ = pump_private_key_view(&job);
        })
    }

    /// # # 安全要求 / Safety
    /// 接收表和输出必须有效，context必须存续到唯一最终request；receive不得反调Core，settled可调用finish。 / The receiving table and output must be valid, and the context must survive to the only final request; receive must not reverse Core, and settled can call finish.
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_private_key_open(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        view: *const CitizenSdkPrivateKeyReceiverV1,
        out_view_id: *mut u64,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        ffi_status(|| {
            if !cfg!(feature = "wallet") {
                return Err(module_unsupported("wallet"));
            }
            require_output(out_view_id, "view id")?;
            require_output(out_request_id, "request id")?;
            if account_id.is_null() {
                return Err(FfiError::invalid("account_id is null"));
            }
            let callbacks = read_versioned(view, "private-key receiver")?;
            if callbacks.context.is_null()
                || callbacks.receive.is_none()
                || callbacks.settled.is_none()
                || callbacks.authorizing.is_none()
            {
                return Err(FfiError::invalid(
                    "私钥交付必须提供非空接收上下文和完整回调",
                ));
            }
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let view_id = NEXT_PRIVATE_KEY_VIEW
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                    value.checked_add(1).filter(|next| *next != 0)
                })
                .map_err(|_| FfiError::internal("安全查看编号已耗尽"))?;
            let private_key_view_vault =
                runtime.private_key_view_vault(Arc::new(move |operation_id| {
                    let status = callbacks.authorize(view_id, operation_id);
                    if status != CitizenSdkErrorCode::Ok as i32 {
                        // 在实际 unwrap 派发前保留查看的精确取消语义；普通金库仍独立映射认证取消10。 / Preserve the exact reveal-cancellation semantics until unwrap is actually dispatched; ordinary vault operations still independently map authentication cancellation to 10.
                        if let Ok(slot) = private_key_view_slot(handle, view_id) {
                            let code = crate::abi::value::decode_host_error_code(status)
                                .unwrap_or(CitizenSdkErrorCode::Internal);
                            let _ = slot.core.fail(private_key_view_error(code));
                        }
                    }
                    status
                }));
            let core = runtime.engine().internal_private_key_view(
                AccountId32::from_bytes(ptr::read(account_id).bytes),
                private_key_view_vault,
            )?;
            let (request_id, _) = runtime.begin_request(false)?;
            let slot = Arc::new(PrivateKeyViewSlot {
                view_id,
                request_id,
                runtime,
                core,
                callbacks,
            });
            let accepted = (|| {
                private_key_views()
                    .lock()
                    .map_err(|_| FfiError::internal("安全查看注册表已损坏"))?
                    .insert(view_id, Arc::clone(&slot));
                if !slot.core.reserve_work()? {
                    return Err(FfiError::internal("安全查看准备未登记"));
                }
                enqueue_private_key_view(&slot)
            })();
            if let Err(error) = accepted {
                if let Ok(mut registry) = private_key_views().lock() {
                    registry.remove(&view_id);
                }
                slot.runtime.reject_request(request_id);
                return Err(error);
            }
            // 已接受阶段可以先于此处完成；原生必须按 context/view_id 处理早到通知。 / The accepted stage can be completed before here; the native must process the early arrival notification according to context/view_id.
            ptr::write(out_view_id, view_id);
            ptr::write(out_request_id, request_id);
            Ok(())
        })
    }

    /// # # 安全要求 / Safety
    /// 宿主明确确认后调用；成功只代表登记，不表示设备授权或秘密交付已完成。 / Call after explicit host confirmation; success indicates registration only, not completed device authorization or secret delivery.
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_private_key_reveal(
        handle: CitizenSdkHandle,
        view_id: u64,
    ) -> i32 {
        ffi_status(|| {
            if !cfg!(feature = "wallet") {
                return Err(module_unsupported("wallet"));
            }
            let slot = private_key_view_slot(handle, view_id)?;
            slot.core.confirm()?;
            if slot.core.reserve_work()? {
                if let Err(error) = enqueue_private_key_view(&slot) {
                    slot.core.fail(private_key_view_error(error.code))?;
                    slot.core.release_work()?;
                    pump_private_key_view(&slot)?;
                    return Err(error);
                }
            }
            Ok(())
        })
    }

    /// # # 安全要求 / Safety
    /// 撤销只能阻止显示，不能释放仍在授权中的宿主上下文或代替 finish。 / Undo can only prevent the display, but cannot release the host context that is still under authorization or replace finish.
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_private_key_cancel(
        handle: CitizenSdkHandle,
        view_id: u64,
    ) -> i32 {
        ffi_status(|| {
            if !cfg!(feature = "wallet") {
                return Err(module_unsupported("wallet"));
            }
            let slot = private_key_view_slot(handle, view_id)?;
            slot.core.cancel()?;
            pump_private_key_view(&slot)
        })
    }

    /// # # 安全要求 / Safety
    /// SDK接收副本已清零后调用；宿主负责清屏，context仍须保有至真实request终态。 / The SDK receives the call after it is cleared; the host is responsible for clearing the screen, and the context must still be kept to the real request end state.
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_private_key_finish(
        handle: CitizenSdkHandle,
        view_id: u64,
    ) -> i32 {
        ffi_status(|| {
            if !cfg!(feature = "wallet") {
                return Err(module_unsupported("wallet"));
            }
            let slot = private_key_view_slot(handle, view_id)?;
            slot.core.finish()?;
            pump_private_key_view(&slot)
        })
    }

    struct PreparedWalletEntry {
        owner: CitizenSdkHandle,
        prepared: PreparedWalletCreation,
    }

    enum PreparedWalletSlot {
        Available(PreparedWalletEntry),
        Claimed { owner: CitizenSdkHandle },
    }

    struct PreparedWalletClaim {
        handle: CitizenSdkPreparedWalletHandle,
        owner: CitizenSdkHandle,
        prepared: Option<PreparedWalletCreation>,
        consumed: bool,
    }

    impl PreparedWalletClaim {
        fn consume(mut self) -> FfiResult<PreparedWalletCreation> {
            let mut registry = lock_prepared_wallets()?;
            match registry.remove(&self.handle) {
                Some(PreparedWalletSlot::Claimed { owner }) if owner == self.owner => {}
                Some(slot) => {
                    registry.insert(self.handle, slot);
                    return Err(FfiError::internal(
                        "prepared wallet claim changed before request execution",
                    ));
                }
                None => {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared wallet was released before request execution",
                    ));
                }
            }
            self.consumed = true;
            self.prepared
                .take()
                .ok_or_else(|| FfiError::internal("prepared wallet claim is empty"))
        }
    }

    impl Drop for PreparedWalletClaim {
        fn drop(&mut self) {
            if self.consumed {
                return;
            }
            let Some(prepared) = self.prepared.take() else {
                return;
            };
            let mut registry = prepared_wallets()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if matches!(
                registry.get(&self.handle),
                Some(PreparedWalletSlot::Claimed { owner }) if *owner == self.owner
            ) {
                registry.insert(
                    self.handle,
                    PreparedWalletSlot::Available(PreparedWalletEntry {
                        owner: self.owner,
                        prepared,
                    }),
                );
            }
            // 若拆卸已移除标记，在此丢弃 `prepared` 会清零恢复词，而不是复活已失效句柄。
            // If teardown already removed the marker, dropping `prepared` here
            // zeroizes the recovery phrase instead of resurrecting a dead handle.
        }
    }

    static NEXT_PREPARED_WALLET: AtomicU64 = AtomicU64::new(1);
    static PREPARED_WALLETS: OnceLock<
        Mutex<HashMap<CitizenSdkPreparedWalletHandle, PreparedWalletSlot>>,
    > = OnceLock::new();

    fn prepared_wallets() -> &'static Mutex<HashMap<CitizenSdkPreparedWalletHandle, PreparedWalletSlot>>
    {
        PREPARED_WALLETS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn lock_prepared_wallets(
    ) -> FfiResult<MutexGuard<'static, HashMap<CitizenSdkPreparedWalletHandle, PreparedWalletSlot>>> {
        prepared_wallets()
            .lock()
            .map_err(|_| FfiError::internal("prepared wallet registry is poisoned"))
    }

    fn next_prepared_wallet_handle() -> FfiResult<CitizenSdkPreparedWalletHandle> {
        NEXT_PREPARED_WALLET
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                value.checked_add(1).filter(|next| *next != 0)
            })
            .map_err(|_| FfiError::internal("prepared wallet handle space is exhausted"))
    }

    fn insert_prepared_wallet(
        owner: CitizenSdkHandle,
        prepared: PreparedWalletCreation,
    ) -> FfiResult<CitizenSdkPreparedWalletHandle> {
        let handle = next_prepared_wallet_handle()?;
        let replaced = lock_prepared_wallets()?.insert(
            handle,
            PreparedWalletSlot::Available(PreparedWalletEntry { owner, prepared }),
        );
        if replaced.is_some() {
            return Err(FfiError::internal(
                "monotonic prepared wallet handle collided with an existing slot",
            ));
        }
        Ok(handle)
    }

    fn claim_prepared_wallet(
        handle: CitizenSdkPreparedWalletHandle,
        owner: CitizenSdkHandle,
    ) -> FfiResult<PreparedWalletClaim> {
        if handle == 0 {
            return Err(FfiError::new(
                CitizenSdkErrorCode::InvalidHandle,
                "prepared wallet handle 0 is invalid",
            ));
        }
        let mut registry = lock_prepared_wallets()?;
        let slot = registry.remove(&handle).ok_or_else(|| {
            FfiError::new(
                CitizenSdkErrorCode::InvalidHandle,
                "prepared wallet is unknown or already consumed",
            )
        })?;
        match slot {
            PreparedWalletSlot::Available(entry) if entry.owner == owner => {
                registry.insert(handle, PreparedWalletSlot::Claimed { owner });
                Ok(PreparedWalletClaim {
                    handle,
                    owner,
                    prepared: Some(entry.prepared),
                    consumed: false,
                })
            }
            PreparedWalletSlot::Available(entry) => {
                registry.insert(handle, PreparedWalletSlot::Available(entry));
                Err(FfiError::new(
                    CitizenSdkErrorCode::InvalidHandle,
                    "prepared wallet belongs to another CitizenSDK instance",
                ))
            }
            PreparedWalletSlot::Claimed { owner: actual } => {
                registry.insert(handle, PreparedWalletSlot::Claimed { owner: actual });
                require_prepared_owner(actual, owner)?;
                Err(FfiError::new(
                    CitizenSdkErrorCode::Busy,
                    "prepared wallet is already being committed",
                ))
            }
        }
    }

    /// `Runtime`使用的拆解钩：所有未提交的恢复短语 这个实例被丢弃并归零。 宣告的条目只能共存 有一个未完成的请求，现有的销毁预飞拒绝了。
    /// Teardown hook used by `Runtime`: all uncommitted recovery phrases for
    /// this instance are dropped and zeroized. A claimed entry can only coexist
    /// with an outstanding request, which the existing destroy preflight rejects.
    pub(crate) fn drop_prepared_for_owner(owner: CitizenSdkHandle) {
        let mut registry = prepared_wallets()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.retain(|_, slot| match slot {
            PreparedWalletSlot::Available(entry) => entry.owner != owner,
            PreparedWalletSlot::Claimed { owner: entry_owner } => *entry_owner != owner,
        });
    }

    #[no_mangle]
    /// 同步复制 SDK 发行包链身份的 genesis_hash，不要求启动或联网。 / Synchronously copy the genesis_hash of the SDK distribution package chain identity, and does not require startup or networking.
    ///
    /// # # 安全要求 / Safety
    /// `out_genesis_hash` 必须可写 32 字节；调用期间不得并发销毁实例。 / `out_genesis_hash` must be able to write 32 bytes; the destruction instance must not be sent at the same time during the call.
    pub unsafe extern "C" fn citizensdk_get_genesis_hash(
        handle: CitizenSdkHandle,
        out_genesis_hash: *mut u8,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (handle, out_genesis_hash);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含 chain 模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                require_output(out_genesis_hash, "out_genesis_hash")?;
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let genesis_hash = runtime.engine().genesis_hash()?;
                ptr::copy_nonoverlapping(genesis_hash.as_bytes().as_ptr(), out_genesis_hash, 32);
                Ok(())
            })
        }
    }

    #[no_mangle]
    /// 批量读取同一 finalized 块的余额，保留输入顺序和重复项。 / Read the balance of the same finalized block in batches, and keep the input order and duplicates.
    ///
    /// 空输入允许 NULL，仍执行 Engine 模块/生命周期门但不读取链或钱包存储。 / Empty input allows NULL, still executing the Engine module/lifecycle gate but not reading the chain or wallet storage.
    /// 与其他有限链读取共用请求排空合同；受理后不支持取消。 / Share the request-draining contract with other bounded chain reads; cancellation is unsupported after acceptance.
    ///
    /// # # 安全要求 / Safety
    /// 非空 `account_ids` 必须可读 `account_count` 项，`out_request_id` 必须可写。 / Non-empty `account_ids` must be readable `account_count`, and `out_request_id` must be writable.
    pub unsafe extern "C" fn citizensdk_get_finalized_account_balances(
        handle: CitizenSdkHandle,
        account_ids: *const CitizenSdkAccountId,
        account_count: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (handle, account_ids, account_count, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含 chain 模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let accounts = if account_count == 0 {
                    Vec::new()
                } else {
                    copy_account_ids(account_ids, account_count)?
                };
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    // 非空查询独立刷新真实链就绪，不要求宿主先订阅或刷新能力。 / The non-empty query is ready to refresh the real chain independently, and does not require the host to subscribe or refresh the ability first.
                    // 空查询保持零 provider/仓储访问，仍由 Engine 校验模块与生命周期。 / The empty query maintains zero provider/warehouse access, and is still verified by the Engine module and lifecycle.
                    if !accounts.is_empty() {
                        runtime.refresh_chain_readiness()?;
                    }
                    let balances =
                        runtime.drive(runtime.engine().finalized_account_balances(accounts))??;
                    Ok(ResultPayload::AccountBalances(balances))
                })
            })
        }
    }

    #[no_mangle]
    /// 读取一个最终的CitizenChain账户余额。 / Reads one finalized CitizenChain account balance.
    ///
    /// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
    /// # Safety
    /// `account_id` and `out_request_id` must be readable/writable respectively.
    pub unsafe extern "C" fn citizensdk_get_finalized_account_balance(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (handle, account_id, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_provider_capabilities()?;
                    let balance =
                        runtime.drive(runtime.engine().finalized_account_balance(account_id))??;
                    Ok(ResultPayload::AccountBalance(balance))
                })
            })
        }
    }

    #[no_mangle]
    /// 读取准确 best 块的 Runtime nonce；这不是交易池租约。 / Reads the exact-best Runtime nonce; this is not a transaction-pool lease.
    ///
    /// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
    /// # Safety
    /// `account_id` and `out_request_id` must be readable/writable respectively.
    pub unsafe extern "C" fn citizensdk_get_account_nonce(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (handle, account_id, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_provider_capabilities()?;
                    let nonce = runtime.drive(runtime.engine().account_next_index(account_id))??;
                    Ok(ResultPayload::AccountNonce(nonce))
                })
            })
        }
    }

    #[no_mangle]
    /// 阅读一个精确的最佳费用政策和存在存款快照。 / Reads one exact-best fee policy and existential deposit snapshot.
    ///
    /// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
    /// # Safety
    /// `out_request_id` must be writable for one request identifier.
    pub unsafe extern "C" fn citizensdk_get_best_fee_snapshot(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_provider_capabilities()?;
                    let snapshot = runtime.drive(runtime.engine().best_fee_snapshot())??;
                    Ok(ResultPayload::FeeSnapshot(snapshot))
                })
            })
        }
    }

    #[no_mangle]
    /// 无UI校验：原因/位置与核心派生复用同一解析器，不从文案反推错误类型。 / No UI check: the reason/position and core derivation reuse the same parser, do not reverse the error type from the copy.
    /// 超长输入不复制；其余输入同步复制进可清零缓冲，调用结束释放。 / Ultra-long input is not copied; the rest of the input can be copied synchronously to zero buffering, and the call is released at the end.
    ///
    /// # # 安全要求 / Safety
    /// 非空input须在声明长度内可读；out_validation须带有效ABI前缀且可写。 / Non-empty input must be readable within the declared length; out_validation must have a valid ABI prefix and be wrable.
    pub unsafe extern "C" fn citizensdk_validate_wallet_input(
        input_kind: u32,
        input: CitizenSdkBytesView,
        word_count: u32,
        out_validation: *mut CitizenSdkWalletInputValidationV1,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (input_kind, input, word_count, out_validation);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含钱包模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                use crate::wallet::input::WalletInputReason;
                use crate::wallet::input::WalletInputValidation;
                validate_output_versioned(out_validation, "wallet input validation")?;
                let selected = match input_kind {
                    1 if word_count == 0 => None,
                    2 => Some(wallet_word_count(word_count)?),
                    _ => return Err(FfiError::invalid("钱包输入类型或词数参数无效")),
                };
                if input.len != 0 && input.data.is_null() {
                    return Err(FfiError::invalid("非空钱包输入的指针不能为空"));
                }
                let validation = if input.len > MAX_WALLET_SECRET_INPUT_BYTES as u64 {
                    WalletInputValidation::new(WalletInputReason::InputTooLong)
                } else {
                    let bytes = Zeroizing::new(copy_view(
                        input,
                        "wallet input",
                        MAX_WALLET_SECRET_INPUT_BYTES,
                    )?);
                    match (std::str::from_utf8(&bytes), selected) {
                        (Ok(text), Some(count)) => crate::wallet::input::wallet_mnemonic_validation(text, count),
                        (Ok(text), None) => crate::wallet::input::wallet_password_validation(text),
                        (Err(_), Some(_)) => {
                            WalletInputValidation::new(WalletInputReason::MnemonicFormat)
                        }
                        (Err(_), None) => WalletInputValidation::new(WalletInputReason::PasswordFormat),
                    }
                };
                ptr::write(
                    out_validation,
                    CitizenSdkWalletInputValidationV1 {
                        reason: validation.reason as u32,
                        position: validation.position.map_or(u32::MAX, |index| index as u32),
                        ..CitizenSdkWalletInputValidationV1::default()
                    },
                );
                Ok(())
            })
        }
    }

    #[no_mangle]
    /// 同步查询本地官方词表，最多六词，以 LF 分隔且无尾随 LF/NUL。 / Synchronously query the local official word list, up to six words, separated by LF and without tailing LF/NUL.
    /// 容量不足时不部分写入；查询所需长度不要求提供输出缓冲区。 / When the capacity is insufficient, it is not partially written; the length required for the query does not require an output buffer.
    ///
    /// # # 安全要求 / Safety
    /// `prefix` 必须可读；`out_required` 必须可写；非空输出缓冲按容量可写。 / `prefix` must be readable; `out_required` must be wrable; non-empty output buffers can be written by capacity.
    pub unsafe extern "C" fn citizensdk_wallet_word_suggestions(
        prefix: CitizenSdkBytesView,
        buffer: *mut u8,
        capacity: u64,
        out_required: *mut u64,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (prefix, buffer, capacity, out_required);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                require_output(out_required, "out_required")?;
                ptr::write(out_required, 0);
                let prefix = secret_utf8(prefix, "wallet word prefix", MAX_WALLET_SECRET_INPUT_BYTES)?;
                let words = crate::wallet::input::wallet_word_suggestions(&prefix)?;
                copy_to_host(words.join("\n"), buffer, capacity, out_required)
            })
        }
    }

    /// 仅本地公开目录使用此接纳入口；所有者、结果预留和关闭门仍归Runtime。 / Only the local public directory uses this reception entrance; the owner, result reservation and closed door still belong to Runtime.
    unsafe fn accept_catalog_and_write<F>(
        runtime: Arc<Runtime>,
        out: *mut CitizenSdkRequestId,
        operation: F,
    ) -> FfiResult<()>
    where
        F: FnOnce(
                &Arc<Runtime>,
                CitizenSdkRequestId,
                Option<crate::abi::requests::RequestCancellation>,
            ) -> FfiResult<ResultPayload>
            + Send
            + 'static,
    {
        require_output(out, "out_request_id")?;
        let request = crate::abi::requests::accept_catalog(runtime, operation)?;
        ptr::write(out, request);
        Ok(())
    }

    #[no_mangle]
    /// 加载当前公开钱包资料，不导出任何秘密。 / Loads the current public wallet profile without exporting any secret.
    ///
    /// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
    /// # Safety
    /// `out_request_id` must be writable for one request identifier.
    pub unsafe extern "C" fn citizensdk_get_wallet_profile(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_catalog_and_write(runtime, out_request_id, move |runtime, _, _| {
                    crate::abi::requests::mark_request_point(
                        crate::abi::requests::RequestPoint::LocalRead,
                    );
                    let profile = runtime.drive_local(runtime.engine().wallet_profile())??;
                    crate::abi::requests::mark_request_point(
                        crate::abi::requests::RequestPoint::ResultReady,
                    );
                    Ok(ResultPayload::WalletProfile(profile))
                })
            })
        }
    }

    #[no_mangle]
    /// 按全局顺序加载稳定且不含秘密的冷热账户目录。 / Loads the stable, secret-free hot/cold account catalog in its global order.
    ///
    /// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
    /// # Safety
    /// `out_request_id` must be writable for one request identifier.
    pub unsafe extern "C" fn citizensdk_get_wallet_state(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_catalog_and_write(runtime, out_request_id, move |runtime, _, _| {
                    crate::abi::requests::mark_request_point(
                        crate::abi::requests::RequestPoint::LocalRead,
                    );
                    let state = runtime.drive_local(runtime.engine().wallet_state())??;
                    crate::abi::requests::mark_request_point(
                        crate::abi::requests::RequestPoint::ResultReady,
                    );
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 从精确的AccountId32导入一个仅限公开的冷帐户。 / Imports a public-only cold account from an exact AccountId32.
    ///
    /// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
    /// # Safety
    /// Inputs are borrowed only for this call and `out_request_id` is writable.
    pub unsafe extern "C" fn citizensdk_import_cold_account_id(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        name: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, account_id, name, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                let name = utf8(name, "cold account name", MAX_NAME_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    runtime.drive_local(
                        runtime
                            .engine()
                            .import_cold_wallet_account(account_id, name),
                    )??;
                    let state = runtime.drive_local(runtime.engine().wallet_state())??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 从一个规范的CitizenChain CC58地址导入一个仅限公开的冷账户。 / Imports a public-only cold account from one canonical CitizenChain CC58 address.
    ///
    /// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
    /// # Safety
    /// Inputs are borrowed only for this call and `out_request_id` is writable.
    pub unsafe extern "C" fn citizensdk_import_cold_account_cc58(
        handle: CitizenSdkHandle,
        cc58_address: CitizenSdkBytesView,
        name: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, cc58_address, name, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let cc58_address = utf8(cc58_address, "cold account CC58", 64)?;
                let name = utf8(name, "cold account name", MAX_NAME_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    runtime
                        .drive_local(runtime.engine().import_cold_wallet_cc58(cc58_address, name))??;
                    let state = runtime.drive_local(runtime.engine().wallet_state())??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 重新排序完整的帐户目录，而不更改其第一个/默认项目。 / Reorders the complete account catalog without changing its first/default item.
    ///
    /// # 安全 `account_ids`包含`account_count`可读条目，输出是可写的。
    /// # Safety
    /// `account_ids` contains `account_count` readable entries and the output is writable.
    pub unsafe extern "C" fn citizensdk_reorder_wallet_accounts_without_default_change(
        handle: CitizenSdkHandle,
        expected_revision: u64,
        account_ids: *const CitizenSdkAccountId,
        account_count: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (
                handle,
                expected_revision,
                account_ids,
                account_count,
                out_request_id,
            );
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_ids = copy_wallet_catalog_account_ids(account_ids, account_count)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime.drive_local(
                        runtime
                            .engine()
                            .reorder_wallet_accounts_without_default_change(
                                expected_revision,
                                account_ids,
                            ),
                    )??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 同修订切换付款钱包；不改默认账户、不签名、不重排。 / Switch the payment wallet with the revision; do not change the default account, do not sign, do not rearrange.
    ///
    /// # # 安全要求 / Safety
    /// out_request_id必须可写；返回接纳结果后由正常请求回调交付同次提交快照。 / out_request_id must be writable; after returning the admission result, deliver the snapshot of the same submission through the normal request callback.
    pub unsafe extern "C" fn citizensdk_set_active_wallet(
        handle: CitizenSdkHandle,
        expected_revision: u64,
        wallet_index: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, expected_revision, wallet_index, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime.drive_local(
                        runtime
                            .engine()
                            .set_active_wallet(expected_revision, wallet_index),
                    )??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    /// 只接受同实例真实成功快照；原记录在接纳前复制，后续释放不悬垂。 / Only real and successful snapshots of the same instance are accepted; the original record is copied before acceptance, and the subsequent release will not hang.
    fn inspected_record(
        owner: CitizenSdkHandle,
        result: CitizenSdkResultHandle,
        wallet_index: u32,
    ) -> FfiResult<(u64, WalletRecord)> {
        let owned = ownership::get(result)?;
        if owned.owner != owner || owned.code != CitizenSdkErrorCode::Ok {
            return Err(FfiError::invalid("检查资源不属于当前实例的成功快照"));
        }
        let ResultPayload::WalletState(state) = owned.payload else {
            return Err(wrong_result("wallet state"));
        };
        let record = state
            .diagnostic(wallet_index)
            .ok_or_else(|| FfiError::new(CitizenSdkErrorCode::NotFound, "检查快照中没有该异常钱包"))?;
        Ok((state.revision(), record.clone()))
    }

    #[no_mangle]
    /// 从真实快照核本机控制权；没有独立签名或清理实现。 / Check the control of the machine from the real snapshot; there is no independent signature or cleanup implementation.
    /// # # 安全要求 / Safety
    /// out_request_id必须可写，inspection须是仍未释放的同实例结果。 / Out_request_id must be writable, and inspection must be the result of the same instance that has not been released.
    pub unsafe extern "C" fn citizensdk_repair_hot_wallet(
        handle: CitizenSdkHandle,
        inspection: CitizenSdkResultHandle,
        wallet_index: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, inspection, wallet_index, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let (revision, record) = inspected_record(handle, inspection, wallet_index)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state =
                        runtime.drive_local(runtime.engine().repair_hot_wallet(revision, record))??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 异常改名仅委托既有Core同修订操作，不信任宿主回传记录字段。 / Abnormal renaming only entrusts the existing Core and revision operations, and does not trust the host to return the record field.
    /// # # 安全要求 / Safety
    /// name同步可读，out_request_id可写；inspection须在接纳期间有效。 / Name can be read synchronously, and out_request_id can be written; inspection must be valid during the acceptance period.
    pub unsafe extern "C" fn citizensdk_rename_diagnostic_wallet(
        handle: CitizenSdkHandle,
        inspection: CitizenSdkResultHandle,
        wallet_index: u32,
        name: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, inspection, wallet_index, name, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let (revision, record) = inspected_record(handle, inspection, wallet_index)?;
                let name = utf8(name, "wallet name", MAX_NAME_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime.drive_local(
                        runtime
                            .engine()
                            .rename_diagnostic_wallet(revision, record, name),
                    )??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 异常删除沿原精确cleanup；接纳后独立拥有原记录，释放快照不取消请求。 / Abnormal deletion follows the original precise cleanup; after acceptance, the original record is independently owned, and the snapshot is released without canceling the request.
    /// # # 安全要求 / Safety
    /// out_request_id可写，inspection在接纳期间有效。 / Out_request_id can be written, and inspection is valid during the acceptance period.
    pub unsafe extern "C" fn citizensdk_delete_diagnostic_wallet(
        handle: CitizenSdkHandle,
        inspection: CitizenSdkResultHandle,
        wallet_index: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, inspection, wallet_index, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let (revision, record) = inspected_record(handle, inspection, wallet_index)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime
                        .drive_local(runtime.engine().delete_diagnostic_wallet(revision, record))??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 独立钱包级改名，名称借用仅限接纳期间；Core负责唯一校验及原子提交。 / The name is changed at the independent wallet level, and the name borrowing is limited to the acceptance period; Core is responsible for unique verification and atomic submission.
    ///
    /// # # 安全要求 / Safety
    /// name指向可读UTF8字节，out_request_id必须可写。 / Name points to readable UTF8 bytes, and out_request_id must be writable.
    pub unsafe extern "C" fn citizensdk_rename_wallet(
        handle: CitizenSdkHandle,
        expected_revision: u64,
        wallet_index: u32,
        name: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (
                handle,
                expected_revision,
                wallet_index,
                name,
                out_request_id,
            );
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let name = utf8(name, "wallet name", MAX_NAME_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime.drive_local(runtime.engine().rename_wallet(
                        expected_revision,
                        wallet_index,
                        name,
                    ))??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 通过一次公共操作重命名热或冷帐户。 / Renames either a hot or cold account through one public operation.
    ///
    /// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
    /// # Safety
    /// Inputs are borrowed only for this call and `out_request_id` is writable.
    pub unsafe extern "C" fn citizensdk_rename_account(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        name: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, account_id, name, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                let name = utf8(name, "wallet account name", MAX_NAME_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime
                        .drive_local(runtime.engine().rename_wallet_account_any(account_id, name))??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 删除热或冷帐户，同时保留每种模式的安全规则。 / Deletes either a hot or cold account while preserving each mode's safety rules.
    ///
    /// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
    /// # Safety
    /// `account_id` and `out_request_id` must be readable/writable respectively.
    pub unsafe extern "C" fn citizensdk_delete_account(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, account_id, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime
                        .drive_local(runtime.engine().delete_wallet_account_any(account_id))??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 创建由SDK持有、尚未持久化的助记词会话。 / Create a mnemonic phrase session held by SDK that has not been persisted.
    ///
    /// # # 安全要求 / Safety
    /// 密码只在调用期间借用，请求编号输出指针必须可写。 / The password is only borrowed during the call, and the request number output pointer must be writeable.
    pub unsafe extern "C" fn citizensdk_prepare_wallet_creation(
        handle: CitizenSdkHandle,
        word_count: u32,
        password: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, word_count, password, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let word_count = wallet_word_count(word_count)?;
                let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let prepared = runtime.drive_local(
                        runtime
                            .engine()
                            .prepare_wallet_creation(word_count, password),
                    )??;
                    let prepared_handle = insert_prepared_wallet(runtime.handle(), prepared)?;
                    Ok(ResultPayload::PreparedWallet(prepared_handle))
                })
            })
        }
    }

    #[no_mangle]
    /// 准备句柄存活期间，复制恢复词或查询其所需容量。 / Copies or size-queries the recovery phrase while its prepared handle lives.
    ///
    /// # 安全 输出指针必须满足通常的CitizenSDK复制函数合同。
    /// # Safety
    /// Output pointers must satisfy the usual CitizenSDK copy-function contract.
    pub unsafe extern "C" fn citizensdk_prepared_wallet_copy_mnemonic(
        handle: CitizenSdkHandle,
        prepared_wallet: CitizenSdkPreparedWalletHandle,
        buffer: *mut u8,
        capacity: u64,
        out_required: *mut u64,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, prepared_wallet, buffer, capacity, out_required);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let _runtime = crate::abi::ownership::get_instance(handle)?;
                let registry = lock_prepared_wallets()?;
                let slot = registry.get(&prepared_wallet).ok_or_else(|| {
                    FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared wallet is unknown or already released",
                    )
                })?;
                match slot {
                    PreparedWalletSlot::Available(entry) => {
                        require_prepared_owner(entry.owner, handle)?;
                        entry
                            .prepared
                            .with_mnemonic(|bytes| copy_to_host(bytes, buffer, capacity, out_required))
                    }
                    PreparedWalletSlot::Claimed { owner } => {
                        require_prepared_owner(*owner, handle)?;
                        Err(FfiError::new(
                            CitizenSdkErrorCode::Busy,
                            "prepared wallet is being committed",
                        ))
                    }
                }
            })
        }
    }

    #[no_mangle]
    /// 将未提交的钱包准备资源恰好释放一次，并清零秘密。 / Releases an uncommitted prepared wallet exactly once and zeroizes secrets.
    pub extern "C" fn citizensdk_prepared_wallet_release(
        handle: CitizenSdkHandle,
        prepared_wallet: CitizenSdkPreparedWalletHandle,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, prepared_wallet);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let _runtime = crate::abi::ownership::get_instance(handle)?;
                let mut registry = lock_prepared_wallets()?;
                let slot = registry.remove(&prepared_wallet).ok_or_else(|| {
                    FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared wallet is unknown or already released",
                    )
                })?;
                match slot {
                    PreparedWalletSlot::Available(entry) if entry.owner == handle => Ok(()),
                    PreparedWalletSlot::Available(entry) => {
                        registry.insert(prepared_wallet, PreparedWalletSlot::Available(entry));
                        Err(FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "prepared wallet belongs to another CitizenSDK instance",
                        ))
                    }
                    PreparedWalletSlot::Claimed { owner } => {
                        registry.insert(prepared_wallet, PreparedWalletSlot::Claimed { owner });
                        require_prepared_owner(owner, handle)?;
                        Err(FfiError::new(
                            CitizenSdkErrorCode::Busy,
                            "prepared wallet is being committed",
                        ))
                    }
                }
            })
        }
    }

    fn require_prepared_owner(actual: CitizenSdkHandle, requested: CitizenSdkHandle) -> FfiResult<()> {
        if actual == requested {
            Ok(())
        } else {
            Err(FfiError::new(
                CitizenSdkErrorCode::InvalidHandle,
                "prepared wallet belongs to another CitizenSDK instance",
            ))
        }
    }

    #[no_mangle]
    /// 在用户确认恢复短语备份后，使用准备好的会话。 / Consumes a prepared session after the user confirms recovery-phrase backup.
    ///
    /// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
    /// # Safety
    /// `out_request_id` must be writable for one request identifier.
    pub unsafe extern "C" fn citizensdk_commit_wallet_creation(
        handle: CitizenSdkHandle,
        prepared_wallet: CitizenSdkPreparedWalletHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, prepared_wallet, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let claim = claim_prepared_wallet(prepared_wallet, handle)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    let prepared = claim.consume()?;
                    runtime.refresh_local_wallet_capabilities()?;
                    let profile = runtime.drive_local(
                        runtime
                            .engine()
                            .commit_wallet_creation_after_backup(prepared),
                    )??;
                    Ok(ResultPayload::WalletProfile(Some(profile)))
                })
            })
        }
    }

    #[no_mangle]
    /// 用同一助记词与可选密码导入钱包，一次建立当前签名策略允许的 0、1、2 号账户。 / Import the wallet with the same mnemonic phrase and optional password, and establish accounts 0, 1 and 2 allowed by the current signature policy at a time.
    ///
    /// # # 安全要求 / Safety
    /// 秘密只在调用期间借用，请求编号输出指针必须可写。 / Secrets are only borrowed during the call, and the request number output pointer must be writeable.
    pub unsafe extern "C" fn citizensdk_import_wallet(
        handle: CitizenSdkHandle,
        mnemonic: CitizenSdkBytesView,
        password: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, mnemonic, password, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let mnemonic =
                    secret_buffer(mnemonic, "wallet mnemonic", MAX_WALLET_SECRET_INPUT_BYTES)?;
                let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let profile =
                        runtime.drive_local(runtime.engine().import_wallet(mnemonic, password))??;
                    Ok(ResultPayload::WalletProfile(Some(profile)))
                })
            })
        }
    }

    #[no_mangle]
    /// 为当前钱包派生并保存指定序号的默认签名方式账户。 / Derive and save the default signature account with the specified serial number for the current wallet.
    ///
    /// # 安全 / # Safety
    /// 秘密和序号只在调用期间借用，输出指针必须可写。 / Secrets and serial numbers are only borrowed during the call, and the output pointer must be wrotable.
    pub unsafe extern "C" fn citizensdk_add_wallet_accounts(
        handle: CitizenSdkHandle,
        mnemonic: CitizenSdkBytesView,
        password: CitizenSdkBytesView,
        indices: *const u32,
        index_count: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        citizensdk_add_wallet_accounts_with_algorithm(
            handle,
            mnemonic,
            password,
            indices,
            index_count,
            0,
            out_request_id,
        )
    }

    #[no_mangle]
    /// 按指定签名方式添加账户；0 为当前构建默认方式，1 为经典，2 为量子。 / Add accounts according to the specified signature method; 0 is the current construction default method, 1 is classic, and 2 is quantum.
    ///
    /// # 安全 / # Safety
    /// 输入只在调用期间借用，输出请求指针必须可写。 / The input is only borrowed during the call, and the output request pointer must be writeable.
    pub unsafe extern "C" fn citizensdk_add_wallet_accounts_with_algorithm(
        handle: CitizenSdkHandle,
        mnemonic: CitizenSdkBytesView,
        password: CitizenSdkBytesView,
        indices: *const u32,
        index_count: u32,
        algorithm: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (
                handle,
                mnemonic,
                password,
                indices,
                index_count,
                algorithm,
                out_request_id,
            );
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let algorithm = mldsa::AccountAlgorithm::from_option(algorithm)
                    .map_err(|message| FfiError::new(CitizenSdkErrorCode::Unsupported, message))?;
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let mnemonic =
                    secret_buffer(mnemonic, "wallet mnemonic", MAX_WALLET_SECRET_INPUT_BYTES)?;
                let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
                let indices = copy_indices(indices, index_count)?;
                accept_wallet_change_and_write(
                    runtime,
                    out_request_id,
                    true,
                    move |runtime, request_id, cancellation| {
                        runtime.refresh_local_wallet_capabilities()?;
                        let cancelled = runtime.request_cancellation_flag(request_id)?;
                        let profile = runtime.drive_local(add_accounts_or_cancellation(
                            runtime.engine().add_wallet_accounts_with_algorithm(
                                mnemonic,
                                password,
                                indices,
                                Arc::clone(&cancelled),
                                algorithm,
                            ),
                            cancellation,
                            cancelled,
                        ))??;
                        Ok(ResultPayload::WalletProfile(Some(profile)))
                    },
                )
            })
        }
    }

    #[no_mangle]
    /// 在同一钱包操作门内计算下一个编号并追加；返回本次提交的公开profile。 / Calculate the next number in the same wallet operation door and add it; return to the public profile submitted this time.
    ///
    /// # # 安全要求 / Safety
    /// 秘密输入在调用期间可读；out_request_id必须可写。 / Secret input is readable during the call; out_request_id must be writable.
    pub unsafe extern "C" fn citizensdk_add_next_wallet_account(
        handle: CitizenSdkHandle,
        mnemonic: CitizenSdkBytesView,
        password: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        citizensdk_add_next_wallet_account_with_algorithm(handle, mnemonic, password, 0, out_request_id)
    }

    #[no_mangle]
    /// 按指定签名方式添加账户；0 为当前构建默认方式，1 为经典，2 为量子。 / Add accounts according to the specified signature method; 0 is the current construction default method, 1 is classic, and 2 is quantum.
    ///
    /// # 安全 / # Safety
    /// 输入只在调用期间借用，输出请求指针必须可写。 / The input is only borrowed during the call, and the output request pointer must be writeable.
    pub unsafe extern "C" fn citizensdk_add_next_wallet_account_with_algorithm(
        handle: CitizenSdkHandle,
        mnemonic: CitizenSdkBytesView,
        password: CitizenSdkBytesView,
        algorithm: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, mnemonic, password, algorithm, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let algorithm = mldsa::AccountAlgorithm::from_option(algorithm)
                    .map_err(|message| FfiError::new(CitizenSdkErrorCode::Unsupported, message))?;
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let mnemonic =
                    secret_buffer(mnemonic, "wallet mnemonic", MAX_WALLET_SECRET_INPUT_BYTES)?;
                let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
                accept_wallet_change_and_write(
                    runtime,
                    out_request_id,
                    true,
                    move |runtime, request_id, cancellation| {
                        runtime.refresh_local_wallet_capabilities()?;
                        let cancelled = runtime.request_cancellation_flag(request_id)?;
                        let profile = runtime.drive_local(add_accounts_or_cancellation(
                            runtime.engine().add_next_wallet_account_with_algorithm(
                                mnemonic,
                                password,
                                Arc::clone(&cancelled),
                                algorithm,
                            ),
                            cancellation,
                            cancelled,
                        ))??;
                        Ok(ResultPayload::WalletProfile(Some(profile)))
                    },
                )
            })
        }
    }

    #[no_mangle]
    /// 选择活跃的公共钱包帐户。 / Selects the active public wallet account.
    ///
    /// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
    /// # Safety
    /// `account_id` and `out_request_id` must be readable/writable respectively.
    pub unsafe extern "C" fn citizensdk_set_active_wallet_account(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, account_id, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            wallet_profile_mutation(handle, account_id, out_request_id, |engine, account_id| {
                engine.set_active_wallet_account(account_id)
            })
        }
    }

    #[no_mangle]
    /// 重命名一个公开钱包账户；名称是无尾随 NUL 终止符的 UTF-8 字节。 / Renames one public wallet account; the name is UTF-8 without a trailing NUL.
    ///
    /// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
    /// # Safety
    /// Inputs are borrowed only for this call and `out_request_id` is writable.
    pub unsafe extern "C" fn citizensdk_rename_wallet_account(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        name: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, account_id, name, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                let name = utf8(name, "wallet account name", MAX_NAME_INPUT_BYTES)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let profile = runtime
                        .drive_local(runtime.engine().rename_wallet_account(account_id, name))??;
                    Ok(ResultPayload::WalletProfile(Some(profile)))
                })
            })
        }
    }

    #[no_mangle]
    /// 根据引擎的锚帐户规则删除一个钱包帐户。 / Deletes one wallet account under the Engine's anchor-account rules.
    ///
    /// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
    /// # Safety
    /// `account_id` and `out_request_id` must be readable/writable respectively.
    pub unsafe extern "C" fn citizensdk_delete_wallet_account(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, account_id, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    runtime.drive_local(runtime.engine().delete_wallet_account(account_id))??;
                    Ok(ResultPayload::Empty)
                })
            })
        }
    }

    #[no_mangle]
    /// 退役整个钱包代际及其全部秘密槽位。 / Retires the entire wallet generation and all of its secret slots.
    ///
    /// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
    /// # Safety
    /// `out_request_id` must be writable for one request identifier.
    pub unsafe extern "C" fn citizensdk_delete_wallet(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime.drive_local(runtime.engine().delete_wallet())??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 账户0真实签名并验签后删除同代际钱包；不替换紧急擦除的delete入口。 / Delete the wallet of the same generation after the account 0 real signature and signature verification; do not replace the delete entrance of emergency erasure.
    ///
    /// # # 安全要求 / Safety
    /// out_request_id须可写；请求和真实授权均按既有SDK所有权规则排空。 / out_request_id must be writable; drain the request and actual authorization according to existing SDK ownership rules.
    pub unsafe extern "C" fn citizensdk_sign_and_delete_wallet(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet")))
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let state = runtime.drive_local(runtime.engine().sign_and_delete_wallet())??;
                    Ok(ResultPayload::WalletState(Box::new(state)))
                })
            })
        }
    }

    #[no_mangle]
    /// 完成因钱包操作中断而留下的持久清理计划。 / Completes durable cleanup plans left by an interrupted wallet operation.
    ///
    /// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
    /// # Safety
    /// `out_request_id` must be writable for one request identifier.
    pub unsafe extern "C" fn citizensdk_reconcile_wallet_cleanup(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "wallet"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "wallet")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    runtime.drive_local(runtime.engine().reconcile_wallet_cleanup())??;
                    Ok(ResultPayload::Empty)
                })
            })
        }
    }

    #[no_mangle]
    /// 启动 SDK 拥有的默认账户变更。原默认账户通过同一个热签或外部签名核心授权完整顺序；调用方不能选择签名者或动作。
    /// Starts the SDK-owned default-account mutation. The original default account authorizes the
    /// full order through the same hot/external signing core; callers cannot choose its signer/action.
    ///
    /// # 安全 帐户数组仅用于此调用，请求输出必须是可写的。
    /// # Safety
    /// The account array is borrowed only for this call and the request output must be writable.
    pub unsafe extern "C" fn citizensdk_begin_default_account_change(
        handle: CitizenSdkHandle,
        expected_revision: u64,
        account_ids: *const CitizenSdkAccountId,
        account_count: u32,
        ttl_seconds: u64,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(all(feature = "wallet", feature = "signing")))]
        {
            let _ = (
                handle,
                expected_revision,
                account_ids,
                account_count,
                ttl_seconds,
                out_request_id,
            );
            ffi_status(|| Err(module_unsupported("wallet signing")))
        }
        #[cfg(all(feature = "wallet", feature = "signing"))]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_ids = copy_wallet_catalog_account_ids(account_ids, account_count)?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let authorization = runtime.drive_local(
                        runtime.engine().prepare_default_wallet_account_change(
                            expected_revision,
                            account_ids,
                            ttl_seconds,
                        ),
                    )??;
                    let current = authorization.current_default_account_id();
                    let payload_hash = authorization.signing_intent()?.payload_hash()?;
                    let mode = runtime
                        .drive_local(runtime.engine().wallet_account_sign_mode(current))??
                        .ok_or_else(|| {
                            FfiError::new(
                                CitizenSdkErrorCode::Conflict,
                                "原默认账户在授权路由前已经消失",
                            )
                        })?;
                    match mode {
                        WalletSignMode::Hot => {
                            let state = runtime.drive_local(
                                runtime
                                    .engine()
                                    .authorize_hot_default_wallet_account_change(authorization),
                            )??;
                            Ok(ResultPayload::DefaultAccountChange(
                                DefaultAccountChangePayload::Completed {
                                    current_default_account_id: current,
                                    payload_hash,
                                    committed_revision: state.revision(),
                                },
                            ))
                        }
                        WalletSignMode::Cold => {
                            #[cfg(not(feature = "qr"))]
                            {
                                let _ = authorization;
                                Err(module_unsupported("qr external signer transport"))
                            }
                            #[cfg(feature = "qr")]
                            {
                                if !runtime.has_modules(Modules::QR) {
                                    return Err(FfiError::new(
                                        CitizenSdkErrorCode::Unsupported,
                                        "冷默认账户需要 QR external signer transport",
                                    ));
                                }
                                let pending = crate::abi::qr::create_default_account_qr_session(
                                    handle,
                                    authorization,
                                )?;
                                Ok(ResultPayload::DefaultAccountChange(
                                    DefaultAccountChangePayload::ExternalPending(pending),
                                ))
                            }
                        }
                    }
                })
            })
        }
    }

    #[no_mangle]
    /// 验证冷默认帐户响应，并执行确切的修订/帐户设置 CAS。 / Verifies a cold default-account response and performs the exact revision/account-set CAS.
    ///
    /// # 安全 文本视图仅用于此呼叫；`out_request_id`必须是可写的。
    /// # Safety
    /// Text views are borrowed only for this call; `out_request_id` must be writable.
    pub unsafe extern "C" fn citizensdk_consume_default_account_change(
        handle: CitizenSdkHandle,
        session_id: CitizenSdkBytesView,
        response: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(all(feature = "wallet", feature = "signing", feature = "qr")))]
        {
            let _ = (handle, session_id, response, out_request_id);
            ffi_status(|| Err(module_unsupported("wallet QR signing")))
        }
        #[cfg(all(feature = "wallet", feature = "signing", feature = "qr"))]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                if !runtime.has_modules(Modules::QR) {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Unsupported,
                        "实例没有 QR external signer transport",
                    ));
                }
                let session_id = utf8(session_id, "default change session_id", 128)?;
                let response = utf8(
                    response,
                    "default change response",
                    crate::qr::MAX_QR_JSON_BYTES,
                )?;
                accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                    let (authorization, signature) =
                        crate::abi::qr::consume_default_account_qr_session(
                            handle,
                            &session_id,
                            &response,
                        )?;
                    let current = authorization.current_default_account_id();
                    let payload_hash = authorization.signing_intent()?.payload_hash()?;
                    let state = runtime.drive_local(
                        runtime
                            .engine()
                            .commit_default_wallet_account_change(&authorization, signature),
                    )??;
                    Ok(ResultPayload::DefaultAccountChange(
                        DefaultAccountChangePayload::Completed {
                            current_default_account_id: current,
                            payload_hash,
                            committed_revision: state.revision(),
                        },
                    ))
                })
            })
        }
    }

    #[no_mangle]
    /// 复制一个键入的最终平衡结果。 / Copies one typed finalized-balance result.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_account_balance(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkAccountBalanceInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "account balance info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::AccountBalance(balance) = owned.payload else {
                return Err(wrong_result("account balance"));
            };
            ptr::write(out_info, account_balance_to_abi(balance));
            Ok(())
        })
    }

    #[no_mangle]
    /// 读取完整批量余额结果的项数，空批量合法返回零。 / Read the number of items of the complete batch balance results, and the empty batch legally returns zero.
    ///
    /// # # 安全要求 / Safety
    /// `out_count` 必须可写；结果句柄必须存活到调用返回。 / `out_count` must be writable; the result handle must survive until the call returns.
    pub unsafe extern "C" fn citizensdk_result_get_account_balance_count(
        result: CitizenSdkResultHandle,
        out_count: *mut u32,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_count, "out_count")?;
            let count = ownership::account_balance_count(result)?;
            ptr::write(out_count, count);
            Ok(())
        })
    }

    #[no_mangle]
    /// 按输入索引复制批量余额中的一项；失败不修改输出结构。 / Copy one of the batch balances according to the input index; failure does not modify the output structure.
    ///
    /// # # 安全要求 / Safety
    /// `out_info` 必须包含受支持的 ABI 前缀且可写；结果句柄必须保持存活。 / `out_info` must contain supported ABI prefixes and be writable; the result handle must remain alive.
    pub unsafe extern "C" fn citizensdk_result_get_account_balance_at(
        result: CitizenSdkResultHandle,
        index: u32,
        out_info: *mut CitizenSdkAccountBalanceInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "account balance info")?;
            let balance = ownership::account_balance_at(result, index)?;
            ptr::write(out_info, account_balance_to_abi(balance));
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制一个精确的最佳运行时nonce结果。 / Copies one exact-best Runtime nonce result.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_account_nonce(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkAccountNonceInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "account nonce info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::AccountNonce(nonce) = owned.payload else {
                return Err(wrong_result("account nonce"));
            };
            ptr::write(
                out_info,
                CitizenSdkAccountNonceInfo {
                    best_block: block_to_abi(nonce.best_block()),
                    account_id: account_id_to_abi(nonce.account_id()),
                    nonce: nonce.value(),
                    ..CitizenSdkAccountNonceInfo::default()
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制一个精确的最佳费用政策结果。 / Copies one exact-best fee-policy result.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_fee_snapshot(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkFeeSnapshotInfo,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (result, out_info);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                validate_output_versioned(out_info, "fee snapshot info")?;
                let owned = ownership::get(result)?;
                let ResultPayload::FeeSnapshot(snapshot) = owned.payload else {
                    return Err(wrong_result("fee snapshot"));
                };
                ptr::write(out_info, fee_snapshot_to_abi(snapshot));
                Ok(())
            })
        }
    }

    #[no_mangle]
    /// 将 Core 的精确 Perbill 四舍五入应用到保留费用快照中。 / Applies the Core's exact Perbill rounding to a retained fee snapshot.
    ///
    /// # 安全 两个输出指针都必须为一个`citizensdk_u128_t`写。
    /// # Safety
    /// Both output pointers must be writable for one `citizensdk_u128_t`.
    pub unsafe extern "C" fn citizensdk_result_estimate_fee(
        result: CitizenSdkResultHandle,
        amount_fen: CitizenSdkU128,
        out_estimated_fee_fen: *mut CitizenSdkU128,
        out_minimum_self_pay_fen: *mut CitizenSdkU128,
    ) -> i32 {
        #[cfg(not(feature = "chain"))]
        {
            let _ = (
                result,
                amount_fen,
                out_estimated_fee_fen,
                out_minimum_self_pay_fen,
            );
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "chain")]
        {
            ffi_status(|| {
                require_output(out_estimated_fee_fen, "out_estimated_fee_fen")?;
                require_output(out_minimum_self_pay_fen, "out_minimum_self_pay_fen")?;
                let owned = ownership::get(result)?;
                let ResultPayload::FeeSnapshot(snapshot) = owned.payload else {
                    return Err(wrong_result("fee snapshot"));
                };
                let estimated = snapshot.estimate_fee_fen(u128_from_abi(amount_fen))?;
                let minimum_self_pay = snapshot.minimum_self_pay_fen()?;
                ptr::write(out_estimated_fee_fen, u128_to_abi(estimated));
                ptr::write(out_minimum_self_pay_fen, u128_to_abi(minimum_self_pay));
                Ok(())
            })
        }
    }

    #[no_mangle]
    /// 复制不含秘密的钱包资料描述符；`present=0` 是合法值。 / Copies the secret-free wallet profile descriptor; `present=0` is valid.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_wallet_profile(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkWalletProfileInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "wallet profile info")?;
            let owned = ownership::get(result)?;
            let profile = match &owned.payload {
                ResultPayload::WalletProfile(profile) => profile.as_ref(),
                ResultPayload::WalletState(state) => state.profile(),
                _ => return Err(wrong_result("wallet profile or wallet state")),
            };
            ptr::write(out_info, wallet_profile_to_abi(profile)?);
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制一个统一钱包状态结果的固定部分。 / Copies the fixed portion of one unified wallet-state result.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_wallet_state(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkWalletStateInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "wallet state info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::WalletState(state) = &owned.payload else {
                return Err(wrong_result("wallet state"));
            };
            ptr::write(
                out_info,
                CitizenSdkWalletStateInfo {
                    revision: state.revision(),
                    account_count: checked_count(
                        state.ordered_account_ids().len(),
                        "wallet state account",
                    )?,
                    has_default_account: u32::from(state.default_account_id().is_some()),
                    default_account_id: state
                        .default_account_id()
                        .map(account_id_to_abi)
                        .unwrap_or_default(),
                    removed_account_count: checked_count(
                        state.removed_accounts().len(),
                        "removed wallet account",
                    )?,
                    ..CitizenSdkWalletStateInfo::default()
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 读取本次删除提交移除的账户，不回读目录。 / Read the accounts removed by this deletion commit without rereading the directory.
    /// # # 安全要求 / Safety
    /// out_account 必须可写；索引无效不修改输出。 / out_account must be writable; the index is invalid and the output will not be modified.
    pub unsafe extern "C" fn citizensdk_wallet_state_get_removed_account(
        result: CitizenSdkResultHandle,
        index: u32,
        out_account: *mut CitizenSdkAccountId,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_account, "removed wallet account")?;
            let id = ownership::with_result(result, |owned| {
                let ResultPayload::WalletState(state) = &owned.payload else {
                    return Err(wrong_result("wallet state"));
                };
                if owned.code != CitizenSdkErrorCode::Ok {
                    return Err(wrong_result("successful wallet state"));
                }
                state
                    .removed_accounts()
                    .get(index as usize)
                    .copied()
                    .ok_or_else(|| FfiError::invalid("removed wallet account index"))
            })?;
            ptr::write(out_account, account_id_to_abi(id));
            Ok(())
        })
    }

    #[no_mangle]
    /// 保留同实例成功钱包快照，仍沿原result_release及销毁计数归还。 / Keep the snapshot of the successful wallet of the same instance, and still return it according to the original result_release and destruction count.
    /// # # 安全要求 / Safety
    /// out_retained_result可写；错误不修改输出，输入结果在同步调用期间有效。 / Out_retained_result can be written; the error does not modify the output, and the input result is valid during the synchronous call.
    pub unsafe extern "C" fn citizensdk_wallet_state_retain(
        handle: CitizenSdkHandle,
        result: CitizenSdkResultHandle,
        out_retained_result: *mut CitizenSdkResultHandle,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_retained_result, "retained wallet state")?;
            let retained = crate::abi::ownership::get_instance(handle)?.retain_wallet_state(result)?;
            ptr::write(out_retained_result, retained);
            Ok(())
        })
    }

    /// 投影只取成功WalletState，不用错误结果或另一类型伪造空目录。 / The projection only takes the successful WalletState, without the wrong result or another type of fake empty directory.
    fn diagnostic_state(result: CitizenSdkResultHandle) -> FfiResult<Box<crate::wallet::WalletStateSnapshot>> {
        let owned = ownership::get(result)?;
        if owned.code != CitizenSdkErrorCode::Ok {
            return Err(wrong_result("successful wallet state"));
        }
        match owned.payload {
            ResultPayload::WalletState(state) => Ok(state),
            _ => Err(wrong_result("wallet state")),
        }
    }

    #[no_mangle]
    /// 读取同次诊断数量，不查询数据库或把诊断计为可签名账户。 / Read the number of the same diagnosis, do not query the database or count the diagnosis as a signable account.
    /// # # 安全要求 / Safety
    /// out_count可写，错误不修改输出。 / Out_count can be written, and the output will not be modified for errors.
    pub unsafe extern "C" fn citizensdk_wallet_state_get_diagnostic_count(
        result: CitizenSdkResultHandle,
        out_count: *mut u32,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_count, "diagnostic count")?;
            let state = diagnostic_state(result)?;
            let count = checked_count(state.diagnostics().len(), "wallet diagnostic")?;
            ptr::write(out_count, count);
            Ok(())
        })
    }

    #[no_mangle]
    /// 只提供原异常行需要的非秘密事实，缺地址与空地址分开表示。 / Only provide the non-secret facts required by the original abnormal line, and the missing address is displayed separately from the empty address.
    /// # # 安全要求 / Safety
    /// out_info须预置完整size/version并可写；错误不部分写入。 / Out_info must be preset to complete size/version and can be written; errors are not partially written.
    pub unsafe extern "C" fn citizensdk_wallet_state_get_diagnostic_at(
        result: CitizenSdkResultHandle,
        index: u32,
        out_info: *mut CitizenSdkWalletDiagnosticInfoV1,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "wallet diagnostic info")?;
            let state = diagnostic_state(result)?;
            let record = state
                .diagnostics()
                .get(index as usize)
                .ok_or_else(|| FfiError::invalid("异常记录索引越界"))?;
            let reason = record
                .diagnostic_reason()
                .ok_or_else(|| FfiError::internal("正常记录不能进入诊断"))?;
            // 这里只容纳记录自身无法证明精确目标的情况；没有平台查询或被吞掉的宿主错误。 / It only accommodates the situation that the record itself cannot prove the exact target; there is no platform query or swallowed host error.
            let cleanup = record.cleanup_targets().ok();
            ptr::write(
                out_info,
                CitizenSdkWalletDiagnosticInfoV1 {
                    wallet_index: record.wallet_index(),
                    diagnostic_reason: reason as u32,
                    has_cc58_address: u32::from(record.cc58_address().is_some()),
                    sign_mode: match record.known_sign_mode() {
                        Some(WalletSignMode::Hot) => 1,
                        Some(WalletSignMode::Cold) => 2,
                        None => 0,
                    },
                    account_id: account_id_to_abi(record.account_id()),
                    wallet_name_len: record.wallet_name().len() as u64,
                    cc58_address_len: record.cc58_address().map_or(0, str::len) as u64,
                    cleanup_account_count: cleanup.as_ref().map_or(0, |(ids, _)| ids.len() as u32),
                    delete_wallet_wide_key: cleanup.as_ref().map_or(0, |(_, wide)| u32::from(*wide)),
                    ..CitizenSdkWalletDiagnosticInfoV1::default()
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 关联目标共用实际cleanup的精确引用校验，不把异常地址别名或猜测加入集合。 / The associated target shares the exact reference check of the actual cleanup, and does not add the abnormal address alias or guess to the collection.
    /// # # 安全要求 / Safety
    /// out_account_id可写；没有可信目标、越界、错类型和已释放结果均不改输出。 / Out_account_id can be written; no trusted target, cross-boundary, wrong type and released result will not change the output.
    pub unsafe extern "C" fn citizensdk_wallet_state_get_diagnostic_cleanup_account(
        result: CitizenSdkResultHandle,
        index: u32,
        account_index: u32,
        out_account_id: *mut CitizenSdkAccountId,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_account_id, "diagnostic cleanup account")?;
            let state = diagnostic_state(result)?;
            let record = state
                .diagnostics()
                .get(index as usize)
                .ok_or_else(|| FfiError::invalid("异常记录索引越界"))?;
            let (ids, _) = record.cleanup_targets()?;
            let id = ids
                .get(account_index as usize)
                .ok_or_else(|| FfiError::invalid("清理账户索引越界"))?;
            ptr::write(out_account_id, account_id_to_abi(*id));
            Ok(())
        })
    }

    #[no_mangle]
    /// 文本仅来自同一原记录；先校验所有输出，短缓冲不写长度或部分内容。 / The text only comes from the same original record; check all the output first, and the short buffer does not write the length or part of the content.
    /// # # 安全要求 / Safety
    /// buffer/capacity遵守长度查询合同，out_required必须可写。 / Buffer/capacity complies with the length query contract, and out_required must be writable.
    pub unsafe extern "C" fn citizensdk_wallet_state_copy_diagnostic_text(
        result: CitizenSdkResultHandle,
        index: u32,
        field: u32,
        buffer: *mut u8,
        capacity: u64,
        out_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_required, "diagnostic text required")?;
            let state = diagnostic_state(result)?;
            let record = state
                .diagnostics()
                .get(index as usize)
                .ok_or_else(|| FfiError::invalid("异常记录索引越界"))?;
            let bytes = match field {
                1 => record.wallet_name().as_bytes(),
                2 => record.cc58_address().unwrap_or("").as_bytes(),
                _ => return Err(FfiError::invalid("未知诊断文本字段")),
            };
            ensure_copy_destination(bytes, buffer, capacity, "diagnostic text")?;
            copy_to_host(bytes, buffer, capacity, out_required)
        })
    }

    #[no_mangle]
    /// 读取同一快照的付款选择；没有选择时输出present=0/index=0，不伪造账户标识。 / Read the payment selection of the same snapshot; output present=0/index=0 when there is no selection, and do not forge the account identification.
    ///
    /// # # 安全要求 / Safety
    /// 两个输出均可写，错误时不修改任何一个输出。 / Both outputs can be written, and no output is modified in case of error.
    pub unsafe extern "C" fn citizensdk_wallet_state_get_active_wallet(
        result: CitizenSdkResultHandle,
        out_present: *mut u8,
        out_wallet_index: *mut u32,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_present, "active wallet present")?;
            require_output(out_wallet_index, "active wallet index")?;
            let owned = ownership::get(result)?;
            let ResultPayload::WalletState(state) = &owned.payload else {
                return Err(wrong_result("wallet state"));
            };
            let selection = state.active_wallet_index();
            ptr::write(out_present, u8::from(selection.is_some()));
            ptr::write(out_wallet_index, selection.unwrap_or_default());
            Ok(())
        })
    }

    #[no_mangle]
    /// 从profile/state结果读取独立热钱包名；无热profile返回零长，不改ABI固定结构。 / Read the independent hot wallet name from the profile/state result; no hot profile returns zero length, and the ABI fixed structure is not changed.
    ///
    /// # # 安全要求 / Safety
    /// buffer/capacity遵守长度查询合同，out_required可写；输出不足时不写任何输出。 / Buffer/capacity complies with the length query contract, out_required can be written; no output is written when the output is insufficient.
    pub unsafe extern "C" fn citizensdk_wallet_profile_copy_name(
        result: CitizenSdkResultHandle,
        buffer: *mut u8,
        capacity: u64,
        out_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_required, "wallet name required")?;
            let owned = ownership::get(result)?;
            let profile = match &owned.payload {
                ResultPayload::WalletProfile(profile) => profile.as_ref(),
                ResultPayload::WalletState(state) => state.profile(),
                _ => return Err(wrong_result("wallet profile or wallet state")),
            };
            let bytes = profile.map_or(&[][..], |profile| profile.wallet_name().as_bytes());
            ensure_copy_destination(bytes, buffer, capacity, "wallet name")?;
            copy_to_host(bytes, buffer, capacity, out_required)
        })
    }

    #[no_mangle]
    /// 从同一钱包快照取得初始化和清理事实，不另读数据库、不依赖热金库。 / Obtain initialization and cleanup facts from the same wallet snapshot, without another database read or dependence on the hot vault.
    ///
    /// # # 安全要求 / Safety
    /// 两个输出指针均须可写；任一参数/结果类型错误不写任何输出。 / Both output pointers must be writable; any parameter/result type error does not write any output.
    pub unsafe extern "C" fn citizensdk_wallet_state_get_initialization(
        result: CitizenSdkResultHandle,
        out_initialization_state: *mut u32,
        out_cleanup_pending: *mut u8,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_initialization_state, "initialization state")?;
            require_output(out_cleanup_pending, "cleanup pending")?;
            let owned = ownership::get(result)?;
            let ResultPayload::WalletState(state) = &owned.payload else {
                return Err(wrong_result("wallet state"));
            };
            ptr::write(
                out_initialization_state,
                state.initialization_state() as u32,
            );
            ptr::write(out_cleanup_pending, u8::from(state.cleanup_pending()));
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制 SDK 默认账户变更结果。完成结果暴露已提交的 revision；待处理结果只暴露绑定的外部会话与请求。
    /// Copies an SDK default-account mutation result. Completed results expose the committed revision;
    /// pending results expose only the bound external session and request.
    ///
    /// # 安全 `out_info`是版本化/可写的，两个可变缓冲区对都遵循复制合同。
    /// # Safety
    /// `out_info` is versioned/writable and both variable buffer pairs follow the copy contract.
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "C" fn citizensdk_result_get_default_account_change(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkDefaultAccountChangeInfo,
        session_id_buffer: *mut u8,
        session_id_capacity: u64,
        out_session_id_required: *mut u64,
        transport_request_buffer: *mut u8,
        transport_request_capacity: u64,
        out_transport_request_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "default account change info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::DefaultAccountChange(outcome) = &owned.payload else {
                return Err(wrong_result("default account change"));
            };
            let (info, session_id, transport_request) = match outcome {
                DefaultAccountChangePayload::Completed {
                    current_default_account_id,
                    payload_hash,
                    committed_revision,
                } => (
                    CitizenSdkDefaultAccountChangeInfo {
                        status: CitizenSdkSigningOutcomeStatus::Completed as u32,
                        transport: CitizenSdkExternalSignerTransport::None as u32,
                        current_default_account_id: account_id_to_abi(*current_default_account_id),
                        payload_hash: payload_hash.into_bytes(),
                        committed_revision: *committed_revision,
                        ..CitizenSdkDefaultAccountChangeInfo::default()
                    },
                    &[][..],
                    &[][..],
                ),
                DefaultAccountChangePayload::ExternalPending(pending) => (
                    CitizenSdkDefaultAccountChangeInfo {
                        status: CitizenSdkSigningOutcomeStatus::ExternalPending as u32,
                        transport: CitizenSdkExternalSignerTransport::QrV1 as u32,
                        current_default_account_id: account_id_to_abi(pending.account_id),
                        payload_hash: pending.payload_hash.into_bytes(),
                        expires_at: pending.expires_at,
                        session_id_len: pending.session_id.len() as u64,
                        transport_request_len: pending.transport_request.len() as u64,
                        ..CitizenSdkDefaultAccountChangeInfo::default()
                    },
                    pending.session_id.as_bytes(),
                    pending.transport_request.as_bytes(),
                ),
            };
            copy_pair(
                session_id,
                session_id_buffer,
                session_id_capacity,
                out_session_id_required,
                transport_request,
                transport_request_buffer,
                transport_request_capacity,
                out_transport_request_required,
            )?;
            ptr::write(out_info, info);
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制全球订购的热/冷帐户，并对其标签进行大小查询/拷贝。 / Copies one globally ordered hot/cold account and size-queries/copies its labels.
    ///
    /// # 安全 每个输出指针都遵循记录在案的CitizenSDK复制合同。
    /// # Safety
    /// Every output pointer follows the documented CitizenSDK copy contract.
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "C" fn citizensdk_result_get_wallet_state_account(
        result: CitizenSdkResultHandle,
        index: u32,
        out_info: *mut CitizenSdkWalletStateAccountInfo,
        cc58_buffer: *mut u8,
        cc58_capacity: u64,
        out_cc58_required: *mut u64,
        name_buffer: *mut u8,
        name_capacity: u64,
        out_name_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "wallet state account info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::WalletState(state) = &owned.payload else {
                return Err(wrong_result("wallet state"));
            };
            let account_id = state
                .ordered_account_ids()
                .get(index as usize)
                .copied()
                .ok_or_else(|| FfiError::invalid("wallet state account index is out of range"))?;

            let (sign_mode, wallet_index, account_index, created_at_millis, cc58, name) =
                if let Some(account) = state
                    .profile()
                    .and_then(|profile| profile.account_by_id(account_id))
                {
                    (
                        WalletSignMode::Hot,
                        crate::wallet::model::CITIZEN_WALLET_INDEX,
                        Some(account.index()),
                        account.created_at_millis(),
                        account.cc58_address(),
                        account.name(),
                    )
                } else if let Some(account) = state.cold_account_by_id(account_id) {
                    (
                        WalletSignMode::Cold,
                        account.wallet_index(),
                        None,
                        account.created_at_millis(),
                        account.cc58_address(),
                        account.name(),
                    )
                } else {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Integrity,
                        "wallet order references an unknown account",
                    ));
                };

            copy_pair(
                cc58.as_bytes(),
                cc58_buffer,
                cc58_capacity,
                out_cc58_required,
                name.as_bytes(),
                name_buffer,
                name_capacity,
                out_name_required,
            )?;
            ptr::write(
                out_info,
                CitizenSdkWalletStateAccountInfo {
                    sign_mode: match sign_mode {
                        WalletSignMode::Hot => CitizenSdkWalletSignMode::Hot,
                        WalletSignMode::Cold => CitizenSdkWalletSignMode::Cold,
                    } as u32,
                    wallet_index,
                    has_account_index: u32::from(account_index.is_some()),
                    account_index: account_index.unwrap_or_default(),
                    is_default: u32::from(index == 0),
                    account_id: account_id_to_abi(account_id),
                    created_at_millis,
                    cc58_address_len: cc58.len() as u64,
                    name_len: name.len() as u64,
                    ..CitizenSdkWalletStateAccountInfo::default()
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 从个人资料或相同的统一钱包状态返回热账户计数。 / Returns hot-account count from a profile or the same unified wallet state.
    ///
    /// # 安全 `out_count`必须是一个`u32`的可写的。
    /// # Safety
    /// `out_count` must be writable for one `u32`.
    pub unsafe extern "C" fn citizensdk_result_get_wallet_account_count(
        result: CitizenSdkResultHandle,
        out_count: *mut u32,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_count, "out_count")?;
            let owned = ownership::get(result)?;
            let (accounts, _) = wallet_accounts(&owned.payload)?;
            let count = u32::try_from(accounts.len())
                .map_err(|_| FfiError::internal("wallet account result is too large"))?;
            ptr::write(out_count, count);
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制一个钱包帐户，并大小-查询/复制其两个UTF-8标签。 / Copies one wallet account and size-queries/copies its two UTF-8 labels.
    ///
    /// # 安全 每个输出指针都遵循记录在案的CitizenSDK复制合同。
    /// # Safety
    /// Every output pointer follows the documented CitizenSDK copy contract.
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "C" fn citizensdk_result_get_wallet_account(
        result: CitizenSdkResultHandle,
        index: u32,
        out_info: *mut CitizenSdkWalletAccountInfo,
        cc58_buffer: *mut u8,
        cc58_capacity: u64,
        out_cc58_required: *mut u64,
        name_buffer: *mut u8,
        name_capacity: u64,
        out_name_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "wallet account info")?;
            let owned = ownership::get(result)?;
            let (accounts, active) = wallet_accounts(&owned.payload)?;
            let account = accounts
                .get(index as usize)
                .ok_or_else(|| FfiError::invalid("wallet account index is out of range"))?;
            copy_pair(
                account.cc58_address().as_bytes(),
                cc58_buffer,
                cc58_capacity,
                out_cc58_required,
                account.name().as_bytes(),
                name_buffer,
                name_capacity,
                out_name_required,
            )?;
            ptr::write(
                out_info,
                CitizenSdkWalletAccountInfo {
                    index: account.index(),
                    is_active: u32::from(active == Some(account.account_id())),
                    account_id: account_id_to_abi(account.account_id()),
                    created_at_millis: account.created_at_millis(),
                    cc58_address_len: account.cc58_address().len() as u64,
                    name_len: account.name().len() as u64,
                    ..CitizenSdkWalletAccountInfo::default()
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 从其完成结果中复制独立拥有的准备好的句柄。 / Copies the independently-owned prepared handle from its completion result.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_prepared_wallet(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkPreparedWalletInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "prepared wallet info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::PreparedWallet(prepared_wallet) = owned.payload else {
                return Err(wrong_result("prepared wallet"));
            };
            ptr::write(
                out_info,
                CitizenSdkPreparedWalletInfo {
                    prepared_wallet,
                    ..CitizenSdkPreparedWalletInfo::default()
                },
            );
            Ok(())
        })
    }

    unsafe fn wallet_profile_mutation<F>(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        out_request_id: *mut CitizenSdkRequestId,
        operation: F,
    ) -> i32
    where
        F: for<'a> FnOnce(
                &'a crate::engine::CitizenEngine,
                AccountId32,
            ) -> crate::engine::EngineFuture<'a, WalletProfile>
            + Send
            + 'static,
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let profile =
                    runtime.drive_local(operation(runtime.engine().as_ref(), account_id))??;
                Ok(ResultPayload::WalletProfile(Some(profile)))
            })
        })
    }

    fn account_balance_to_abi(balance: FinalizedAccountBalance) -> CitizenSdkAccountBalanceInfo {
        CitizenSdkAccountBalanceInfo {
            block: block_to_abi(balance.block().into()),
            account_id: account_id_to_abi(balance.account_id()),
            free_fen: u128_to_abi(balance.free_fen()),
            reserved_fen: u128_to_abi(balance.reserved_fen()),
            total_fen: u128_to_abi(balance.total_fen()),
            ..CitizenSdkAccountBalanceInfo::default()
        }
    }

    const fn u128_from_abi(value: CitizenSdkU128) -> u128 {
        (value.low as u128) | ((value.high as u128) << 64)
    }

    const fn u128_to_abi(value: u128) -> CitizenSdkU128 {
        CitizenSdkU128 {
            low: value as u64,
            high: (value >> 64) as u64,
        }
    }

    fn wallet_word_count(value: u32) -> FfiResult<WalletWordCount> {
        match value {
            value if value == CitizenSdkWalletWordCount::Words12 as u32 => Ok(WalletWordCount::Words12),
            value if value == CitizenSdkWalletWordCount::Words18 as u32 => Ok(WalletWordCount::Words18),
            value if value == CitizenSdkWalletWordCount::Words24 as u32 => Ok(WalletWordCount::Words24),
            _ => Err(FfiError::invalid("wallet word count must be 12, 18 or 24")),
        }
    }

    unsafe fn secret_buffer(
        view: CitizenSdkBytesView,
        name: &str,
        maximum: usize,
    ) -> FfiResult<SecretBuffer> {
        SecretBuffer::try_new(copy_view(view, name, maximum)?).map_err(Into::into)
    }

    unsafe fn secret_utf8(
        view: CitizenSdkBytesView,
        name: &str,
        maximum: usize,
    ) -> FfiResult<Zeroizing<String>> {
        let bytes = Zeroizing::new(copy_view(view, name, maximum)?);
        let text = std::str::from_utf8(bytes.as_slice())
            .map_err(|_| FfiError::invalid(format!("{name} is not UTF-8")))?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    unsafe fn copy_indices(pointer: *const u32, count: u32) -> FfiResult<Vec<u32>> {
        let count =
            usize::try_from(count).map_err(|_| FfiError::invalid("index count is too large"))?;
        if count == 0 || count > MAX_ACCOUNT_BATCH || pointer.is_null() {
            return Err(FfiError::invalid(
                "wallet index list must contain between 1 and 1990 items",
            ));
        }
        Ok(std::slice::from_raw_parts(pointer, count).to_vec())
    }

    unsafe fn copy_account_ids(
        pointer: *const CitizenSdkAccountId,
        count: u32,
    ) -> FfiResult<Vec<AccountId32>> {
        let count =
            usize::try_from(count).map_err(|_| FfiError::invalid("account count is too large"))?;
        if count == 0 || count > MAX_ACCOUNT_BATCH || pointer.is_null() {
            return Err(FfiError::invalid(
                "account list must contain between 1 and 1990 items",
            ));
        }
        Ok(std::slice::from_raw_parts(pointer, count)
            .iter()
            .map(|account| AccountId32::from_bytes(account.bytes))
            .collect())
    }

    unsafe fn copy_wallet_catalog_account_ids(
        pointer: *const CitizenSdkAccountId,
        count: u32,
    ) -> FfiResult<Vec<AccountId32>> {
        let count =
            usize::try_from(count).map_err(|_| FfiError::invalid("account count is too large"))?;
        if count == 0 || count > MAX_WALLET_CATALOG_ACCOUNTS || pointer.is_null() {
            return Err(FfiError::invalid(
                "wallet catalog count exceeds its structural boundary",
            ));
        }
        Ok(std::slice::from_raw_parts(pointer, count)
            .iter()
            .map(|account| AccountId32::from_bytes(account.bytes))
            .collect())
    }

    #[cfg(feature = "chain")]
    fn fee_snapshot_to_abi(snapshot: BestFeeSnapshot) -> CitizenSdkFeeSnapshotInfo {
        CitizenSdkFeeSnapshotInfo {
            best_block: block_to_abi(snapshot.block()),
            fee_rate_parts: snapshot.policy().fee_rate_parts(),
            minimum_fee_fen: u128_to_abi(snapshot.policy().minimum_fee_fen()),
            existential_deposit_fen: u128_to_abi(snapshot.existential_deposit_fen()),
            FLAT_FEE: u128_to_abi(snapshot.FLAT_FEE()),
            ..CitizenSdkFeeSnapshotInfo::default()
        }
    }

    fn wallet_profile_to_abi(
        profile: Option<&WalletProfile>,
    ) -> FfiResult<CitizenSdkWalletProfileInfo> {
        let Some(profile) = profile else {
            return Ok(CitizenSdkWalletProfileInfo::default());
        };
        Ok(CitizenSdkWalletProfileInfo {
            present: 1,
            origin: match profile.origin() {
                WalletOrigin::Created => CitizenSdkWalletOrigin::Created,
                WalletOrigin::Imported => CitizenSdkWalletOrigin::Imported,
            } as u32,
            wallet_index: profile.wallet_index(),
            account_count: checked_count(profile.accounts().len(), "wallet account")?,
            created_at_millis: profile.created_at_millis(),
            master_account_id: account_id_to_abi(profile.master_account_id()),
            active_account_id: account_id_to_abi(profile.active_account_id()),
            ..CitizenSdkWalletProfileInfo::default()
        })
    }

    fn wallet_accounts(payload: &ResultPayload) -> FfiResult<(&[WalletAccount], Option<AccountId32>)> {
        match payload {
            ResultPayload::WalletProfile(Some(profile)) => {
                Ok((profile.accounts(), Some(profile.active_account_id())))
            }
            ResultPayload::WalletProfile(None) => Ok((&[], None)),
            // 描述、名称和账户必须能从同一WalletState读取，不要求平台另造热账户投影。 / The description, name and account must be read from the same WalletState, and the platform does not require another hot account projection.
            ResultPayload::WalletState(state) => match state.profile() {
                Some(profile) => Ok((profile.accounts(), Some(profile.active_account_id()))),
                None => Ok((&[], None)),
            },
            _ => Err(wrong_result("wallet profile or wallet state")),
        }
    }

    fn checked_count(value: usize, name: &str) -> FfiResult<u32> {
        u32::try_from(value).map_err(|_| FfiError::internal(format!("{name} count exceeds u32")))
    }

    // 这反映了一个公共双缓冲副本ABI。 保持所有指针/容量/ 所需长度字段可见，使写入前飞行规则 可以在边界上进行审查。
    // This mirrors one public two-buffer copy ABI. Keeping all pointer/capacity/
    // required-length fields visible makes the preflight-before-write rule
    // reviewable at the boundary.
    #[allow(clippy::too_many_arguments)]
    unsafe fn copy_pair(
        first: &[u8],
        first_buffer: *mut u8,
        first_capacity: u64,
        first_required: *mut u64,
        second: &[u8],
        second_buffer: *mut u8,
        second_capacity: u64,
        second_required: *mut u64,
    ) -> FfiResult<()> {
        require_output(first_required, "first_required")?;
        require_output(second_required, "second_required")?;
        ensure_copy_destination(first, first_buffer, first_capacity, "first")?;
        ensure_copy_destination(second, second_buffer, second_capacity, "second")?;
        ptr::write(first_required, first.len() as u64);
        ptr::write(second_required, second.len() as u64);
        if !first.is_empty() && !first_buffer.is_null() {
            ptr::copy_nonoverlapping(first.as_ptr(), first_buffer, first.len());
        }
        if !second.is_empty() && !second_buffer.is_null() {
            ptr::copy_nonoverlapping(second.as_ptr(), second_buffer, second.len());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        //! 验证私有资源表的准确布局及非法输入不接纳。 / Verify the accurate layout of the private resource table and illegal input are not accepted.

        use super::*;

        #[test]
        fn private_table_has_exact_layout_and_rejects_invalid_inputs_without_admission() {
            use std::mem::{offset_of, size_of};
            if size_of::<usize>() == 8 {
                assert_eq!(size_of::<CitizenSdkPrivateKeyReceiverV1>(), 40);
                assert_eq!(offset_of!(CitizenSdkPrivateKeyReceiverV1, struct_size), 0);
                assert_eq!(offset_of!(CitizenSdkPrivateKeyReceiverV1, abi_version), 4);
                assert_eq!(offset_of!(CitizenSdkPrivateKeyReceiverV1, context), 8);
                assert_eq!(offset_of!(CitizenSdkPrivateKeyReceiverV1, receive), 16);
                assert_eq!(offset_of!(CitizenSdkPrivateKeyReceiverV1, settled), 24);
                assert_eq!(offset_of!(CitizenSdkPrivateKeyReceiverV1, authorizing), 32);
            }
            let mut view_id = 91;
            let mut request_id = 92;
            let mut table = CitizenSdkPrivateKeyReceiverV1 {
                struct_size: 8,
                abi_version: crate::abi::value::CITIZENSDK_ABI_VERSION,
                context: ptr::null_mut(),
                receive: None,
                settled: None,
                authorizing: None,
            };
            let account = CitizenSdkAccountId { bytes: [0; 32] };
            let invalid = if cfg!(feature = "wallet") {
                CitizenSdkErrorCode::InvalidArgument
            } else {
                CitizenSdkErrorCode::Unsupported
            } as i32;
            unsafe {
                assert_eq!(
                    citizensdk_private_key_open(0, ptr::null(), ptr::null(), &mut view_id, &mut request_id),
                    invalid
                );
                assert_eq!(
                    citizensdk_private_key_open(0, &account, &table, &mut view_id, &mut request_id),
                    invalid
                );
                table.struct_size = size_of::<CitizenSdkPrivateKeyReceiverV1>() as u32;
                table.abi_version = crate::abi::value::CITIZENSDK_ABI_VERSION + 1;
                assert_eq!(
                    citizensdk_private_key_open(0, &account, &table, &mut view_id, &mut request_id),
                    CitizenSdkErrorCode::Unsupported as i32
                );
                table.abi_version = crate::abi::value::CITIZENSDK_ABI_VERSION;
                assert_eq!(
                    citizensdk_private_key_open(0, &account, &table, &mut view_id, &mut request_id),
                    invalid
                );
                assert_eq!(
                    citizensdk_private_key_open(0, &account, &table, ptr::null_mut(), &mut request_id),
                    invalid
                );
            }
            assert_eq!((view_id, request_id), (91, 92));
            if !cfg!(feature = "wallet") {
                unsafe {
                    assert_eq!(
                        citizensdk_private_key_reveal(0, 0),
                        CitizenSdkErrorCode::Unsupported as i32
                    );
                    assert_eq!(
                        citizensdk_private_key_cancel(0, 0),
                        CitizenSdkErrorCode::Unsupported as i32
                    );
                    assert_eq!(
                        citizensdk_private_key_finish(0, 0),
                        CitizenSdkErrorCode::Unsupported as i32
                    );
                }
            }
        }

        #[cfg(all(
            feature = "chain",
            feature = "wallet",
            feature = "transactions",
            feature = "history"
        ))]
        mod operations {
            // 仅在测试中要求定时器及预期错误成立；生产 ABI 不以 panic 处理业务错误。 / Only the timer and expected errors are required in the test; production ABI does not handle business errors with panic.
            #![allow(clippy::expect_used)]

            use crate::sign::abi::{citizensdk_encode_signing_payload, encode_payload};
            use super::{claim_prepared_wallet, copy_pair, lock_prepared_wallets, next_prepared_wallet_handle, require_prepared_owner, secret_utf8, u128_from_abi, u128_to_abi, wallet_profile_to_abi, wallet_word_count, PreparedWalletSlot};

            #[test]
            fn pure_payload_abi_rejects_duplicate_fields_and_short_output_without_writes() {
                assert_eq!(
                    encode_payload(2, br#"{"op_tag":24}"#, &[]).unwrap(),
                    b"GMB\x18"
                );
                for fields in [
                    br#"{"op_tag":24,"op_tag":25}"#.as_slice(),
                    br#"{"op_tag":24,"title":"not-ui"}"#.as_slice(),
                    br#"{"op_tag":256}"#.as_slice(),
                ] {
                    assert_eq!(
                        encode_payload(2, fields, &[]).unwrap_err().code,
                        CitizenSdkErrorCode::InvalidArgument
                    );
                }
                assert!(encode_payload(5, b"{}", &[255]).is_err());
                assert!(encode_payload(6, br#"{"value":"01"}"#, &[]).is_err());
                assert_eq!(
                    encode_payload(6, br#"{"value":"18446744073709551615"}"#, &[]).unwrap(),
                    [255; 8]
                );
                assert!(encode_payload(6, br#"{"value":"18446744073709551616"}"#, &[]).is_err());
                assert!(encode_payload(2, br#"{"op_tag":24}"#, &[1]).is_err());
                let fields = br#"{"op_tag":24}"#;
                let input = CitizenSdkBytesView {
                    data: fields.as_ptr(),
                    len: fields.len() as u64,
                };
                let empty = CitizenSdkBytesView {
                    data: std::ptr::null(),
                    len: 0,
                };
                let mut required = 0;
                assert_eq!(
                    unsafe {
                        citizensdk_encode_signing_payload(
                            2,
                            input,
                            empty,
                            std::ptr::null_mut(),
                            0,
                            &mut required,
                        )
                    },
                    0
                );
                assert_eq!(required, 4);
                let mut output = [0xa5; 3];
                assert_eq!(
                    unsafe {
                        citizensdk_encode_signing_payload(
                            2,
                            input,
                            empty,
                            output.as_mut_ptr(),
                            3,
                            &mut required,
                        )
                    },
                    CitizenSdkErrorCode::InvalidArgument.as_i32()
                );
                assert_eq!(output, [0xa5; 3]);
            }
            use crate::abi::value::{CitizenSdkBytesView, CitizenSdkDefaultAccountChangeInfo, CitizenSdkErrorCode, CitizenSdkExternalSignerTransport, CitizenSdkSigningOutcomeInfo, CitizenSdkSigningOutcomeStatus, CitizenSdkU128, CitizenSdkWalletSignMode, CitizenSdkWalletStateAccountInfo, CitizenSdkWalletStateInfo, CitizenSdkWalletWordCount};
            use crate::{
                wallet::model::{citizen_cc58_address, ColdWalletAccount, WalletState},
                chain::{AccountId32, Hash32},
                sign::{SigningCompletion, Sr25519Signature},
            };
            use std::sync::Arc;

            #[test]
            #[cfg(feature = "wallet")]
            fn headless_input_validation_checks_abi_and_returns_only_typed_facts() {
                use crate::abi::value::CitizenSdkWalletInputValidationV1;
                use std::mem::{offset_of, size_of};

                assert_eq!(size_of::<CitizenSdkWalletInputValidationV1>(), 16);
                assert_eq!(offset_of!(CitizenSdkWalletInputValidationV1, reason), 8);
                assert_eq!(offset_of!(CitizenSdkWalletInputValidationV1, position), 12);
                let mut out = CitizenSdkWalletInputValidationV1::default();
                let input = |bytes: &[u8]| CitizenSdkBytesView {
                    data: bytes.as_ptr(),
                    len: bytes.len() as u64,
                };
                unsafe {
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(1, input(b""), 0, &mut out),
                        0
                    );
                    assert_eq!((out.reason, out.position), (0, u32::MAX));
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(1, input(b"short"), 0, &mut out),
                        0
                    );
                    assert_eq!((out.reason, out.position), (7, u32::MAX));
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(2, input(&[0xff]), 12, &mut out),
                        0
                    );
                    assert_eq!((out.reason, out.position), (6, u32::MAX));
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(2, input(&[b'a'; 1025]), 12, &mut out),
                        0
                    );
                    assert_eq!((out.reason, out.position), (1, u32::MAX));
                    let previous = out;
                    for (kind, count) in [(0, 0), (3, 0), (1, 12), (2, 15)] {
                        assert_eq!(
                            super::citizensdk_validate_wallet_input(kind, input(b""), count, &mut out),
                            CitizenSdkErrorCode::InvalidArgument.as_i32()
                        );
                        assert_eq!(out, previous);
                    }
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(1, input(b""), 0, std::ptr::null_mut()),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    out.struct_size = 8;
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(1, input(b""), 0, &mut out),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                }
            }

            #[test]
            fn signing_and_default_change_results_preflight_and_project_each_variant_exactly() {
                use crate::abi::ownership::{DefaultAccountChangePayload, ExternalSigningPending, OwnedResult, ResultPayload, SigningOutcomePayload};

                let account = AccountId32::from_bytes([0x31; 32]);
                let payload_hash = Hash32::from_bytes([0x32; 32]);
                let signature = Sr25519Signature::from_bytes([0x33; 64]);
                let completed = crate::abi::ownership::insert(OwnedResult::success(
                    91,
                    ResultPayload::SigningOutcome(SigningOutcomePayload::Completed(
                        SigningCompletion::new(account, payload_hash, signature),
                    )),
                ))
                .unwrap();
                let mut info = CitizenSdkSigningOutcomeInfo::default();
                let mut signature_output = [0_u8; 64];
                let mut signature_required = 0;
                let mut session_required = 99;
                let mut request_required = 99;
                unsafe {
                    assert_eq!(
                        crate::sign::abi::citizensdk_result_get_signing_outcome(
                            completed,
                            &mut info,
                            signature_output.as_mut_ptr(),
                            signature_output.len() as u64,
                            &mut signature_required,
                            std::ptr::null_mut(),
                            0,
                            &mut session_required,
                            std::ptr::null_mut(),
                            0,
                            &mut request_required,
                        ),
                        CitizenSdkErrorCode::Ok.as_i32()
                    );
                }
                assert_eq!(
                    info.status,
                    CitizenSdkSigningOutcomeStatus::Completed as u32
                );
                assert_eq!(
                    info.transport,
                    CitizenSdkExternalSignerTransport::None as u32
                );
                assert_eq!(info.account_id.bytes, account.into_bytes());
                assert_eq!(info.payload_hash, payload_hash.into_bytes());
                assert_eq!(signature_output, [0x33; 64]);
                assert_eq!(
                    (signature_required, session_required, request_required),
                    (64, 0, 0)
                );
                crate::abi::ownership::release(completed).unwrap();

                let pending_payload = ExternalSigningPending {
                    account_id: account,
                    payload_hash,
                    expires_at: 123,
                    session_id: "external-session".to_owned(),
                    transport_request: "QR_V1:opaque".to_owned(),
                };
                let pending = crate::abi::ownership::insert(OwnedResult::success(
                    92,
                    ResultPayload::DefaultAccountChange(DefaultAccountChangePayload::ExternalPending(
                        pending_payload,
                    )),
                ))
                .unwrap();
                let mut default_info = CitizenSdkDefaultAccountChangeInfo::default();
                let mut short_session = [0xa5_u8; 2];
                let mut request = [0xa5_u8; 12];
                let mut required_session = 0;
                let mut required_request = 0;
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_default_account_change(
                            pending,
                            &mut default_info,
                            short_session.as_mut_ptr(),
                            short_session.len() as u64,
                            &mut required_session,
                            request.as_mut_ptr(),
                            request.len() as u64,
                            &mut required_request,
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                }
                assert_eq!(short_session, [0xa5; 2]);
                assert_eq!(request, [0xa5; 12]);
                assert_eq!((required_session, required_request), (0, 0));

                let mut session = vec![0_u8; "external-session".len()];
                let mut request = vec![0_u8; "QR_V1:opaque".len()];
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_default_account_change(
                            pending,
                            &mut default_info,
                            session.as_mut_ptr(),
                            session.len() as u64,
                            &mut required_session,
                            request.as_mut_ptr(),
                            request.len() as u64,
                            &mut required_request,
                        ),
                        CitizenSdkErrorCode::Ok.as_i32()
                    );
                }
                assert_eq!(
                    default_info.status,
                    CitizenSdkSigningOutcomeStatus::ExternalPending as u32
                );
                assert_eq!(
                    default_info.transport,
                    CitizenSdkExternalSignerTransport::QrV1 as u32
                );
                assert_eq!(default_info.expires_at, 123);
                assert_eq!(session, b"external-session");
                assert_eq!(request, b"QR_V1:opaque");
                crate::abi::ownership::release(pending).unwrap();

                let completed_default = crate::abi::ownership::insert(OwnedResult::success(
                    93,
                    ResultPayload::DefaultAccountChange(DefaultAccountChangePayload::Completed {
                        current_default_account_id: account,
                        payload_hash,
                        committed_revision: 77,
                    }),
                ))
                .unwrap();
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_default_account_change(
                            completed_default,
                            &mut default_info,
                            std::ptr::null_mut(),
                            0,
                            &mut required_session,
                            std::ptr::null_mut(),
                            0,
                            &mut required_request,
                        ),
                        CitizenSdkErrorCode::Ok.as_i32()
                    );
                }
                assert_eq!(
                    default_info.status,
                    CitizenSdkSigningOutcomeStatus::Completed as u32
                );
                assert_eq!(default_info.committed_revision, 77);
                crate::abi::ownership::release(completed_default).unwrap();
            }

            fn chain_query_runtime() -> Arc<crate::runtime::Runtime> {
                let assets = crate::chain::assets::network("CN")
                .expect("chain assets");
                let runtime = crate::runtime::Runtime::new(
                    crate::abi::ownership::reserve_instance().expect("handle"),
                    assets.chain_spec,
                    "CitizenSDK-query-test".to_owned(),
                    "2.0.0".to_owned(),
                )
                .expect("真实SQLite链查询实例");
                crate::abi::ownership::insert_instance(Arc::clone(&runtime)).expect("instance registry");
                runtime
            }

            unsafe extern "C" fn chain_query_event(
                context: *mut std::ffi::c_void,
                event: *const crate::abi::value::CitizenSdkEvent,
            ) {
                // 测试持有 channel 到 dispatcher 关闭；只复制公开完成事件，不借用事件指针。 / Test hold the channel to dispatcher to close; only copy the public completion event, do not borrow the event pointer.
                let sender = unsafe {
                    &*context.cast::<std::sync::mpsc::Sender<crate::abi::value::CitizenSdkEvent>>()
                };
                let event = unsafe { *event };
                if event.event_type == crate::abi::value::CitizenSdkEventType::RequestCompleted as u32 {
                    let _ = sender.send(event);
                }
            }

            #[test]
            fn chain_query_inputs_and_static_genesis_are_validated_without_starting_provider() {
                use crate::abi::value::CitizenSdkAccountId;
                let runtime = chain_query_runtime();
                let handle = runtime.handle();
                let mut genesis = [0xa5; 33];
                let mut request = 999;
                let account = CitizenSdkAccountId { bytes: [0x55; 32] };
                unsafe {
                    assert_eq!(
                        super::citizensdk_get_genesis_hash(handle, genesis.as_mut_ptr()),
                        0
                    );
                    assert_eq!(
                        &genesis[..32],
                        crate::chain::assets::network("CN").unwrap().config.identity().clone()
                            .genesis_hash()
                            .as_bytes()
                    );
                    assert_eq!(genesis[32], 0xa5);
                    assert_eq!(
                        super::citizensdk_get_genesis_hash(handle, std::ptr::null_mut()),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(
                        super::citizensdk_get_genesis_hash(0, genesis.as_mut_ptr()),
                        CitizenSdkErrorCode::InvalidHandle.as_i32()
                    );
                    for count in [1991, u32::MAX] {
                        assert_eq!(
                            super::citizensdk_get_finalized_account_balances(
                                handle,
                                &account,
                                count,
                                &mut request
                            ),
                            CitizenSdkErrorCode::InvalidArgument.as_i32()
                        );
                        assert_eq!(request, 999);
                    }
                    assert_eq!(
                        super::citizensdk_get_finalized_account_balances(
                            handle,
                            std::ptr::null(),
                            1,
                            &mut request
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(
                        super::citizensdk_get_finalized_account_balances(
                            handle,
                            std::ptr::null(),
                            0,
                            std::ptr::null_mut()
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(
                        super::citizensdk_get_finalized_account_balances(
                            0,
                            std::ptr::null(),
                            0,
                            &mut request
                        ),
                        CitizenSdkErrorCode::InvalidHandle.as_i32()
                    );
                    assert_eq!(crate::abi::citizensdk_destroy(handle), 0);
                    assert_eq!(
                        super::citizensdk_get_genesis_hash(handle, genesis.as_mut_ptr()),
                        CitizenSdkErrorCode::InvalidHandle.as_i32()
                    );
                    assert_eq!(
                        super::citizensdk_get_finalized_account_balances(
                            handle,
                            std::ptr::null(),
                            0,
                            &mut request
                        ),
                        CitizenSdkErrorCode::InvalidHandle.as_i32()
                    );
                }
            }

            #[test]
            fn empty_batch_is_accepted_but_cannot_bypass_engine_running_gate() {
                let runtime = chain_query_runtime();
                let (sender, receiver) = std::sync::mpsc::channel::<crate::abi::value::CitizenSdkEvent>();
                let mut sender = Box::new(sender);
                runtime
                    .set_event_callback(
                        Some(chain_query_event),
                        (&mut *sender as *mut std::sync::mpsc::Sender<crate::abi::value::CitizenSdkEvent>)
                            .cast(),
                    )
                    .expect("callback");
                let mut request = 0;
                unsafe {
                    assert_eq!(
                        super::citizensdk_get_finalized_account_balances(
                            runtime.handle(),
                            std::ptr::null(),
                            0,
                            &mut request
                        ),
                        0
                    );
                }
                let event = receiver
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .expect("query completion");
                assert_eq!(event.request_id, request);
                let result = crate::abi::ownership::get(event.result).expect("query result");
                assert_eq!(result.code, CitizenSdkErrorCode::NotReady);
                assert!(matches!(
                    result.payload,
                    crate::abi::ownership::ResultPayload::Empty
                ));
                unsafe {
                    assert_eq!(
                        crate::abi::citizensdk_destroy(runtime.handle()),
                        CitizenSdkErrorCode::Busy.as_i32()
                    );
                    assert_eq!(crate::abi::citizensdk_result_release(event.result), 0);
                    assert_eq!(crate::abi::citizensdk_destroy(runtime.handle()), 0);
                }
            }

            #[test]
            fn finite_batch_admission_rejects_cancel_and_close_until_request_and_result_drain() {
                let runtime = chain_query_runtime();
                let (sender, receiver) = std::sync::mpsc::channel::<crate::abi::value::CitizenSdkEvent>();
                let mut sender = Box::new(sender);
                runtime
                    .set_event_callback(
                        Some(chain_query_event),
                        (&mut *sender as *mut std::sync::mpsc::Sender<crate::abi::value::CitizenSdkEvent>)
                            .cast(),
                    )
                    .expect("callback");
                let (entered_tx, entered_rx) = std::sync::mpsc::channel();
                let (release_tx, release_rx) = std::sync::mpsc::channel();
                let mut request = 0;
                // 与公开批量入口共用唯一 finite admission；barrier 让取消/销毁断言不依赖竞速。 / Share a unique finite admission with the public batch entrance; barrier allows the cancellation/destruction of assertions not to rely on racing.
                unsafe {
                    super::accept_and_write(
                        Arc::clone(&runtime),
                        &mut request,
                        move |_, _, cancellation| {
                            assert!(cancellation.is_none());
                            entered_tx.send(()).expect("entered");
                            release_rx
                                .recv_timeout(std::time::Duration::from_secs(2))
                                .expect("release");
                            Ok(crate::abi::ownership::ResultPayload::AccountBalances(
                                Vec::new(),
                            ))
                        },
                    )
                    .expect("finite acceptance");
                }
                entered_rx
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .expect("pending batch");
                unsafe {
                    assert_eq!(
                        crate::abi::citizensdk_cancel_request(runtime.handle(), request),
                        CitizenSdkErrorCode::Unsupported.as_i32()
                    );
                    assert_eq!(
                        crate::abi::citizensdk_destroy(runtime.handle()),
                        CitizenSdkErrorCode::Busy.as_i32()
                    );
                }
                release_tx.send(()).expect("release pending batch");
                let event = receiver
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .expect("batch completion");
                assert_eq!(event.request_id, request);
                let mut count = u32::MAX;
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_count(event.result, &mut count),
                        0
                    );
                    assert_eq!(count, 0);
                    assert_eq!(
                        crate::abi::citizensdk_destroy(runtime.handle()),
                        CitizenSdkErrorCode::Busy.as_i32()
                    );
                    assert_eq!(crate::abi::citizensdk_result_release(event.result), 0);
                    assert_eq!(crate::abi::citizensdk_destroy(runtime.handle()), 0);
                }
                assert!(
                    receiver.try_recv().is_err(),
                    "finite batch completes exactly once"
                );
            }

            #[test]
            fn batch_result_projection_preserves_order_u128_and_checks_type_size_bounds_and_release() {
                use crate::abi::ownership;
                use crate::abi::ownership::OwnedResult;
                use crate::abi::ownership::ResultPayload;
                use crate::abi::value::CitizenSdkAccountBalanceInfo;
                use crate::chain::{AccountId32, FinalizedAccountBalance, FinalizedBlockRef};
                let block = FinalizedBlockRef::from_parts(Hash32::from_bytes([0xaa; 32]), 77);
                let first = FinalizedAccountBalance::try_new(
                    &crate::chain::assets::network("CN").unwrap().config.identity().clone(),
                    block,
                    AccountId32::from_bytes([0x55; 32]),
                    u128::MAX,
                    0,
                )
                .expect("first balance");
                let second = FinalizedAccountBalance::try_new(
                    &crate::chain::assets::network("CN").unwrap().config.identity().clone(),
                    block,
                    AccountId32::from_bytes([0x44; 32]),
                    7,
                    9,
                )
                .expect("second balance");
                let result = ownership::insert(OwnedResult::success(
                    0,
                    ResultPayload::AccountBalances(vec![first, second, first]),
                ))
                .expect("batch result");
                let wrong = ownership::insert(OwnedResult::success(
                    0,
                    ResultPayload::AccountBalance(first),
                ))
                .expect("single result");
                let mut count = 999;
                let mut info = CitizenSdkAccountBalanceInfo::default();
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_count(result, &mut count),
                        0
                    );
                    assert_eq!(count, 3);
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_count(result, std::ptr::null_mut()),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    for (index, balance) in [first, second, first].into_iter().enumerate() {
                        assert_eq!(
                            super::citizensdk_result_get_account_balance_at(
                                result,
                                index as u32,
                                &mut info
                            ),
                            0
                        );
                        assert_eq!(info, super::account_balance_to_abi(balance));
                    }
                    let unchanged = info;
                    for index in [3, u32::MAX] {
                        assert_eq!(
                            super::citizensdk_result_get_account_balance_at(result, index, &mut info),
                            CitizenSdkErrorCode::InvalidArgument.as_i32()
                        );
                        assert_eq!(info, unchanged);
                    }
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_at(result, 0, std::ptr::null_mut()),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    info.struct_size -= 1;
                    let too_short = info;
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_at(result, 0, &mut info),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(info, too_short);
                    info = unchanged;
                    info.abi_version += 1;
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_at(result, 0, &mut info),
                        CitizenSdkErrorCode::Unsupported.as_i32()
                    );
                    info = unchanged;
                    count = 999;
                    assert_ne!(
                        super::citizensdk_result_get_account_balance_count(wrong, &mut count),
                        0
                    );
                    assert_eq!(count, 999);
                    assert_ne!(
                        super::citizensdk_result_get_account_balance_at(wrong, 0, &mut info),
                        0
                    );
                    assert_eq!(info, unchanged);
                    assert_ne!(
                        super::citizensdk_result_get_account_balance(result, &mut info),
                        0
                    );
                }
                ownership::release(wrong).expect("release single");
                ownership::release(result).expect("release batch");
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_at(result, 0, &mut info),
                        CitizenSdkErrorCode::InvalidHandle.as_i32()
                    );
                    assert_eq!(
                        super::citizensdk_result_get_account_balance_count(0, &mut count),
                        CitizenSdkErrorCode::InvalidHandle.as_i32()
                    );
                }
            }

            #[test]
            fn portable_u128_round_trips_boundary_values() {
                for value in [0, 1, u64::MAX as u128, 1_u128 << 64, u128::MAX] {
                    assert_eq!(u128_from_abi(u128_to_abi(value)), value);
                }
                assert_eq!(
                    u128_from_abi(CitizenSdkU128 {
                        low: 0x0123_4567_89ab_cdef,
                        high: 0xfedc_ba98_7654_3210,
                    }),
                    0xfedc_ba98_7654_3210_0123_4567_89ab_cdef,
                );
            }

            #[test]
            fn wallet_word_count_accepts_only_the_three_supported_values() {
                assert!(wallet_word_count(CitizenSdkWalletWordCount::Words12 as u32).is_ok());
                assert!(wallet_word_count(CitizenSdkWalletWordCount::Words18 as u32).is_ok());
                assert!(wallet_word_count(CitizenSdkWalletWordCount::Words24 as u32).is_ok());
                for invalid in [0, 11, 13, 15, 21, 23, 25, u32::MAX] {
                    assert!(wallet_word_count(invalid).is_err());
                }
            }

            #[test]
            fn synchronous_wallet_input_never_needs_a_runtime_or_returns_secrets() {
                fn view(bytes: &[u8]) -> CitizenSdkBytesView {
                    CitizenSdkBytesView {
                        data: bytes.as_ptr(),
                        len: bytes.len() as u64,
                    }
                }
                // 安全边界：仅合成输入，缓冲覆盖整个同步调用；无效输入通过原因而非秘密回显。 / Security boundary: only synthetic input, buffering covers the entire synchronous call; invalid input is echoed through the reason instead of the secret.
                unsafe {
                    let mut validation = crate::abi::value::CitizenSdkWalletInputValidationV1::default();
                    for accepted in [b"".as_slice(), b"abcdef"] {
                        assert_eq!(
                            super::citizensdk_validate_wallet_input(1, view(accepted), 0, &mut validation),
                            0
                        );
                        assert_eq!(validation.reason, 0);
                    }
                    for rejected in [b"short".as_slice(), b"abcdef ", &[0xff]] {
                        assert_eq!(
                            super::citizensdk_validate_wallet_input(1, view(rejected), 0, &mut validation),
                            0
                        );
                        assert_ne!(validation.reason, 0);
                    }
                    let mut required = u64::MAX;
                    assert_eq!(
                        super::citizensdk_wallet_word_suggestions(
                            view(b"aban"),
                            std::ptr::null_mut(),
                            0,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!(required, 7);
                    let mut output = [0xa5; 16];
                    assert_eq!(
                        super::citizensdk_wallet_word_suggestions(
                            view(b"aban"),
                            output.as_mut_ptr(),
                            6,
                            &mut required
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(output, [0xa5; 16]);
                    assert_eq!(required, 7);
                    assert_eq!(
                        super::citizensdk_wallet_word_suggestions(
                            view(b"aban"),
                            output.as_mut_ptr(),
                            16,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!(&output[..7], b"abandon");
                    assert_eq!(output[7], 0xa5);
                    assert_ne!(
                        super::citizensdk_wallet_word_suggestions(
                            view(b"A"),
                            output.as_mut_ptr(),
                            16,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!(required, 0);
                    assert_ne!(
                        super::citizensdk_wallet_word_suggestions(
                            view(b"a"),
                            output.as_mut_ptr(),
                            16,
                            std::ptr::null_mut()
                        ),
                        0
                    );
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(2, view(b""), 18, &mut validation),
                        0
                    );
                    assert_ne!(validation.reason, 0);
                    let previous = validation;
                    assert_eq!(
                        super::citizensdk_validate_wallet_input(2, view(b""), 15, &mut validation),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(validation, previous);
                }
            }

            #[test]
            fn invalid_secret_utf8_is_rejected_before_async_acceptance() {
                let bytes = [0xff, 0xfe];
                let view = CitizenSdkBytesView {
                    data: bytes.as_ptr(),
                    len: bytes.len() as u64,
                };
                // SAFETY：固定测试阵列仍然可以通过同步副本读取。 / SAFETY: the fixed test array remains readable through the synchronous copy.
                assert!(unsafe { secret_utf8(view, "test secret", bytes.len()) }.is_err());
            }

            #[test]
            fn multi_buffer_copy_validates_every_destination_before_writing_any() {
                let first = b"first";
                let second = b"second";
                let mut first_output = [0xaa; 5];
                let mut second_output = [0xbb; 2];
                let mut first_required = u64::MAX;
                let mut second_required = u64::MAX;
                // SAFETY：所有测试指针对其声明的容量有效。 足够的 第二种容量故意太小，必须原子失效。
                // SAFETY: all test pointers are valid for their declared capacities. The
                // second capacity is deliberately too small and must fail atomically.
                let result = unsafe {
                    copy_pair(
                        first,
                        first_output.as_mut_ptr(),
                        first_output.len() as u64,
                        &mut first_required,
                        second,
                        second_output.as_mut_ptr(),
                        second_output.len() as u64,
                        &mut second_required,
                    )
                };
                assert!(result.is_err());
                assert_eq!(first_output, [0xaa; 5]);
                assert_eq!(second_output, [0xbb; 2]);
                assert_eq!(first_required, u64::MAX);
                assert_eq!(second_required, u64::MAX);
            }

            #[test]
            fn absent_wallet_profile_is_a_successful_zeroed_projection() {
                let info = wallet_profile_to_abi(None)
                    .unwrap_or_else(|error| panic!("absent profile projection failed: {error:?}"));
                assert_eq!(info.present, 0);
                assert_eq!(info.origin, 0);
                assert_eq!(info.account_count, 0);
                assert_eq!(info.master_account_id.bytes, [0; 32]);
                assert_eq!(info.active_account_id.bytes, [0; 32]);
            }

            #[test]
            fn diagnostic_projection_and_record_ownership_are_exact_and_atomic() {
                use crate::abi::ownership;
                use crate::abi::ownership::OwnedResult;
                use crate::abi::ownership::ResultPayload;
                use crate::abi::value::CitizenSdkWalletDiagnosticInfoV1;
                use crate::wallet::model::WalletRecord;
                use std::mem::{offset_of, size_of};

                assert_eq!(size_of::<CitizenSdkWalletDiagnosticInfoV1>(), 80);
                assert_eq!(offset_of!(CitizenSdkWalletDiagnosticInfoV1, account_id), 24);
                assert_eq!(
                    offset_of!(CitizenSdkWalletDiagnosticInfoV1, wallet_name_len),
                    56
                );
                assert_eq!(
                    offset_of!(CitizenSdkWalletDiagnosticInfoV1, cc58_address_len),
                    64
                );
                assert_eq!(
                    offset_of!(CitizenSdkWalletDiagnosticInfoV1, cleanup_account_count),
                    72
                );
                assert_eq!(
                    offset_of!(CitizenSdkWalletDiagnosticInfoV1, delete_wallet_wide_key),
                    76
                );
                // 公开合成坏模式，不使用真实钱包；空原地址仍有值，不能当作缺失。 / Open synthetic bad mode, do not use real wallet; empty original address still has value, which cannot be regarded as missing.
                let record = WalletRecord::Account {
                    wallet_index: 1,
                    sign_mode: "invalid".into(),
                    account_id: AccountId32::from_bytes([0x41; 32]),
                    cc58_address: String::new(),
                    name: "异常钱包".into(),
                    created_at_millis: 17,
                };
                let state =
                    WalletState::try_from_catalog_parts(3, None, vec![], vec![], 2, None, None, vec![])
                        .unwrap()
                        .try_with_diagnostics(vec![record.clone()])
                        .unwrap();
                let result = ownership::insert(OwnedResult::success(
                    71,
                    ResultPayload::WalletState(Box::new(
                        crate::wallet::WalletStateSnapshot::from_state(&state).unwrap(),
                    )),
                ))
                .unwrap();
                assert_eq!(super::inspected_record(71, result, 1).unwrap(), (3, record));
                assert_eq!(
                    super::inspected_record(72, result, 1).unwrap_err().code,
                    CitizenSdkErrorCode::InvalidArgument
                );
                assert_eq!(
                    super::inspected_record(71, result, 0).unwrap_err().code,
                    CitizenSdkErrorCode::NotFound
                );
                let mut count = 99;
                let mut info = CitizenSdkWalletDiagnosticInfoV1::default();
                let mut required = 99;
                let mut bytes = [0xa5; 32];
                unsafe {
                    assert_eq!(
                        super::citizensdk_wallet_state_get_diagnostic_count(result, &mut count),
                        0
                    );
                    assert_eq!(count, 1);
                    assert_eq!(
                        super::citizensdk_wallet_state_get_diagnostic_at(result, 0, &mut info),
                        0
                    );
                    assert_eq!(
                        (
                            info.wallet_index,
                            info.diagnostic_reason,
                            info.has_cc58_address,
                            info.cc58_address_len
                        ),
                        (1, 1, 1, 0)
                    );
                    assert_eq!(info.account_id.bytes, [0x41; 32]);
                    assert_eq!(
                        (
                            info.sign_mode,
                            info.cleanup_account_count,
                            info.delete_wallet_wide_key
                        ),
                        (0, 1, 0)
                    );
                    let mut cleanup = crate::abi::value::CitizenSdkAccountId { bytes: [0xa5; 32] };
                    assert_ne!(
                        super::citizensdk_wallet_state_get_diagnostic_cleanup_account(
                            result,
                            0,
                            1,
                            &mut cleanup
                        ),
                        0
                    );
                    assert_eq!(cleanup.bytes, [0xa5; 32]);
                    assert_ne!(
                        super::citizensdk_wallet_state_get_diagnostic_cleanup_account(
                            result,
                            1,
                            0,
                            &mut cleanup
                        ),
                        0
                    );
                    assert_eq!(cleanup.bytes, [0xa5; 32]);
                    assert_eq!(
                        super::citizensdk_wallet_state_get_diagnostic_cleanup_account(
                            result,
                            0,
                            0,
                            &mut cleanup
                        ),
                        0
                    );
                    assert_eq!(cleanup.bytes, [0x41; 32]);
                    let before = info;
                    assert_ne!(
                        super::citizensdk_wallet_state_get_diagnostic_at(result, 1, &mut info),
                        0
                    );
                    assert_eq!(info, before);
                    assert_ne!(
                        super::citizensdk_wallet_state_copy_diagnostic_text(
                            result,
                            0,
                            1,
                            bytes.as_mut_ptr(),
                            1,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!((bytes, required), ([0xa5; 32], 99));
                    for field in [0, 3, u32::MAX] {
                        assert_ne!(
                            super::citizensdk_wallet_state_copy_diagnostic_text(
                                result,
                                0,
                                field,
                                bytes.as_mut_ptr(),
                                32,
                                &mut required
                            ),
                            0
                        );
                        assert_eq!((bytes, required), ([0xa5; 32], 99));
                    }
                    assert_eq!(
                        super::citizensdk_wallet_state_copy_diagnostic_text(
                            result,
                            0,
                            1,
                            bytes.as_mut_ptr(),
                            32,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!(&bytes[..required as usize], "异常钱包".as_bytes());
                    assert_eq!(
                        super::citizensdk_wallet_state_copy_diagnostic_text(
                            result,
                            0,
                            2,
                            std::ptr::null_mut(),
                            0,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!(required, 0);
                    info.struct_size = 8;
                    let invalid = info;
                    assert_ne!(
                        super::citizensdk_wallet_state_get_diagnostic_at(result, 0, &mut info),
                        0
                    );
                    assert_eq!(info, invalid);
                    assert_ne!(
                        super::citizensdk_wallet_state_get_diagnostic_count(result, std::ptr::null_mut()),
                        0
                    );
                }
                ownership::release(result).unwrap();
                assert!(super::inspected_record(71, result, 1).is_err());
                count = 99;
                assert_ne!(
                    unsafe { super::citizensdk_wallet_state_get_diagnostic_count(result, &mut count) },
                    0
                );
                assert_eq!(count, 99);
                for wrong in [
                    OwnedResult::success(71, ResultPayload::Empty),
                    OwnedResult::failure(71, crate::abi::error::FfiError::invalid("合成失败")),
                ] {
                    let result = ownership::insert(wrong).unwrap();
                    assert!(super::inspected_record(71, result, 1).is_err());
                    assert_ne!(
                        unsafe { super::citizensdk_wallet_state_get_diagnostic_count(result, &mut count) },
                        0
                    );
                    assert_eq!(count, 99);
                    ownership::release(result).unwrap();
                }
            }

            #[test]
            fn wallet_state_projection_is_globally_ordered_and_multi_buffer_copy_is_atomic() {
                use crate::abi::ownership::{self, OwnedResult, ResultPayload};

                let account_id = AccountId32::from_bytes([0xc1; 32]);
                let cc58 = citizen_cc58_address(account_id, crate::chain::assets::network("CN").unwrap().config.cc58_prefix());
                let cold = ColdWalletAccount::try_new(19_890_605, account_id, cc58.clone(), "离线签名", 17)
                    .expect("冷账户");
                let state = WalletState::try_from_catalog_parts(
                    3,
                    None,
                    vec![cold],
                    vec![account_id],
                    19_890_606,
                    None,
                    None,
                    Vec::new(),
                )
                .expect("统一钱包状态");
                let result = ownership::insert(OwnedResult::success(
                    0,
                    ResultPayload::WalletState(Box::new(
                        crate::wallet::WalletStateSnapshot::from_state(&state).unwrap(),
                    )),
                ))
                .expect("钱包状态 result");

                let mut state_info = CitizenSdkWalletStateInfo::default();
                let mut account_info = CitizenSdkWalletStateAccountInfo::default();
                let mut cc58_required = 0;
                let mut name_required = 0;
                unsafe {
                    assert_eq!(
                        super::citizensdk_result_get_wallet_state(result, &mut state_info),
                        0
                    );
                    assert_eq!(state_info.revision, 3);
                    assert_eq!(state_info.account_count, 1);
                    assert_eq!(state_info.has_default_account, 1);
                    assert_eq!(state_info.default_account_id.bytes, *account_id.as_bytes());
                    let mut initialization = 99;
                    let mut cleanup = 99;
                    assert_eq!(
                        super::citizensdk_wallet_state_get_initialization(
                            result,
                            &mut initialization,
                            &mut cleanup
                        ),
                        0
                    );
                    assert_eq!((initialization, cleanup), (1, 0));
                    assert_eq!(
                        super::citizensdk_wallet_state_get_initialization(
                            result,
                            &mut initialization,
                            std::ptr::null_mut()
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(initialization, 1);

                    assert_eq!(
                        super::citizensdk_result_get_wallet_state_account(
                            result,
                            0,
                            &mut account_info,
                            std::ptr::null_mut(),
                            0,
                            &mut cc58_required,
                            std::ptr::null_mut(),
                            0,
                            &mut name_required,
                        ),
                        0
                    );
                    assert_eq!(
                        account_info.sign_mode,
                        CitizenSdkWalletSignMode::Cold as u32
                    );
                    assert_eq!(account_info.wallet_index, 19_890_605);
                    assert_eq!(account_info.has_account_index, 0);
                    assert_eq!(account_info.is_default, 1);
                    assert_eq!(cc58_required, cc58.len() as u64);
                    assert_eq!(name_required, "离线签名".len() as u64);

                    let unchanged = account_info;
                    let mut cc58_output = vec![0xaa; cc58.len()];
                    let mut short_name = [0xbb; 1];
                    cc58_required = u64::MAX;
                    name_required = u64::MAX;
                    assert_eq!(
                        super::citizensdk_result_get_wallet_state_account(
                            result,
                            0,
                            &mut account_info,
                            cc58_output.as_mut_ptr(),
                            cc58_output.len() as u64,
                            &mut cc58_required,
                            short_name.as_mut_ptr(),
                            short_name.len() as u64,
                            &mut name_required,
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(account_info, unchanged);
                    assert!(cc58_output.iter().all(|byte| *byte == 0xaa));
                    assert_eq!(short_name, [0xbb]);
                    assert_eq!(cc58_required, u64::MAX);
                    assert_eq!(name_required, u64::MAX);

                    assert_eq!(
                        super::citizensdk_result_get_wallet_state_account(
                            result,
                            1,
                            &mut account_info,
                            std::ptr::null_mut(),
                            0,
                            &mut cc58_required,
                            std::ptr::null_mut(),
                            0,
                            &mut name_required,
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(account_info, unchanged);
                }
                ownership::release(result).expect("release wallet state result");
            }

            #[test]
            fn prepared_wallet_handles_are_nonzero_monotonic_and_never_reused() {
                let first = next_prepared_wallet_handle()
                    .unwrap_or_else(|error| panic!("first prepared handle failed: {error:?}"));
                let second = next_prepared_wallet_handle()
                    .unwrap_or_else(|error| panic!("second prepared handle failed: {error:?}"));
                assert_ne!(first, 0);
                assert_eq!(second, first + 1);
            }

            #[test]
            fn prepared_wallet_owner_is_checked_even_while_the_handle_is_claimed() {
                let handle = next_prepared_wallet_handle()
                    .unwrap_or_else(|error| panic!("prepared handle failed: {error:?}"));
                lock_prepared_wallets()
                    .unwrap_or_else(|error| panic!("prepared registry failed: {error:?}"))
                    .insert(handle, PreparedWalletSlot::Claimed { owner: 7001 });

                let error = claim_prepared_wallet(handle, 7002)
                    .err()
                    .unwrap_or_else(|| panic!("cross-instance claim must fail"));
                assert_eq!(error.code, CitizenSdkErrorCode::InvalidHandle);
                assert_eq!(
                    require_prepared_owner(7001, 7002)
                        .err()
                        .unwrap_or_else(|| panic!("cross-instance owner check must fail"))
                        .code,
                    CitizenSdkErrorCode::InvalidHandle,
                );

                lock_prepared_wallets()
                    .unwrap_or_else(|error| panic!("prepared registry cleanup failed: {error:?}"))
                    .remove(&handle);
            }

            #[test]
            fn wallet_metadata_result_projection_is_atomic_and_rejects_wrong_or_released_handles() {
                use crate::abi::ownership::{self, OwnedResult, ResultPayload};
                use crate::{
                    wallet::vault::{SecretOwner, SecretRef, VaultGeneration},
                    wallet::model::{WalletAccount, WalletOrigin, WalletProfile},
                };
                let account_id = AccountId32::from_bytes([0xe7; 32]);
                let generation = VaultGeneration::from_bytes([1; 16]);
                let reference = SecretRef::account_mini_secret(
                    0,
                    generation,
                    SecretOwner::from_bytes([2; 16]),
                    account_id,
                );
                let account = WalletAccount::try_new(
                    0,
                    account_id,
                    reference,
                    citizen_cc58_address(account_id, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()),
                    "账户",
                    1,
                )
                .unwrap();
                let profile = WalletProfile::try_new(
                    0,
                    generation,
                    account_id,
                    WalletOrigin::Created,
                    1,
                    account_id,
                    vec![account],
                )
                .and_then(|profile| profile.try_with_wallet_name("钱包级名称"))
                .unwrap();
                let state = WalletState::try_from_parts(9, Some(profile.clone()), None, None, Vec::new())
                    .and_then(|state| state.try_with_active_wallet(Some(0)))
                    .unwrap();
                let result = ownership::insert(OwnedResult::success(
                    0,
                    ResultPayload::WalletState(Box::new(
                        crate::wallet::WalletStateSnapshot::from_state(&state).unwrap(),
                    )),
                ))
                .unwrap();
                let hot = ownership::insert(OwnedResult::success(
                    0,
                    ResultPayload::WalletProfile(Some(profile)),
                ))
                .unwrap();
                let empty =
                    ownership::insert(OwnedResult::success(0, ResultPayload::WalletProfile(None))).unwrap();
                unsafe {
                    let mut present = 9;
                    let mut index = 99;
                    assert_eq!(
                        super::citizensdk_wallet_state_get_active_wallet(result, &mut present, &mut index),
                        0
                    );
                    assert_eq!((present, index), (1, 0), "零号热钱包不是缺省空值");
                    present = 9;
                    assert_eq!(
                        super::citizensdk_wallet_state_get_active_wallet(
                            result,
                            &mut present,
                            std::ptr::null_mut()
                        ),
                        CitizenSdkErrorCode::InvalidArgument.as_i32()
                    );
                    assert_eq!(present, 9);
                    assert_ne!(
                        super::citizensdk_wallet_state_get_active_wallet(hot, &mut present, &mut index),
                        0
                    );
                    assert_eq!(present, 9);
                    // 同一热快照的描述/账户必须一致；此处同时覆盖独立Profile和统一WalletState。 / The description/account of the same hot snapshot must be consistent; both the independent Profile and the unified WalletState are covered here.
                    for handle in [result, hot] {
                        let mut count = 99;
                        assert_eq!(
                            super::citizensdk_result_get_wallet_account_count(handle, &mut count),
                            0
                        );
                        assert_eq!(count, 1);
                        let mut account = super::CitizenSdkWalletAccountInfo::default();
                        let mut cc58 = 0;
                        let mut name = 0;
                        assert_eq!(
                            super::citizensdk_result_get_wallet_account(
                                handle,
                                0,
                                &mut account,
                                std::ptr::null_mut(),
                                0,
                                &mut cc58,
                                std::ptr::null_mut(),
                                0,
                                &mut name
                            ),
                            0
                        );
                        assert_eq!(account.account_id.bytes, [0xe7; 32]);
                        assert_eq!(account.is_active, 1);
                        assert!(cc58 > 0 && name > 0);
                        let mut required = 99;
                        assert_eq!(
                            super::citizensdk_wallet_profile_copy_name(
                                handle,
                                std::ptr::null_mut(),
                                0,
                                &mut required
                            ),
                            0
                        );
                        assert_eq!(required, "钱包级名称".len() as u64);
                        let mut bytes = vec![0xa5; required as usize];
                        let capacity = bytes.len() as u64;
                        required = 99;
                        assert_eq!(
                            super::citizensdk_wallet_profile_copy_name(
                                handle,
                                bytes.as_mut_ptr(),
                                capacity - 1,
                                &mut required
                            ),
                            CitizenSdkErrorCode::InvalidArgument.as_i32()
                        );
                        assert_eq!(required, 99);
                        assert!(bytes.iter().all(|byte| *byte == 0xa5));
                        assert_eq!(
                            super::citizensdk_wallet_profile_copy_name(
                                handle,
                                bytes.as_mut_ptr(),
                                capacity,
                                &mut required
                            ),
                            0
                        );
                        assert_eq!(bytes, "钱包级名称".as_bytes());
                    }
                    let mut required = 99;
                    assert_eq!(
                        super::citizensdk_wallet_profile_copy_name(
                            empty,
                            std::ptr::null_mut(),
                            0,
                            &mut required
                        ),
                        0
                    );
                    assert_eq!(required, 0);
                    // 合成投影结果未登记runtime；沿同一内部拥有者归还，不伪造公开异步请求。 / The synthetic projection result is not registered for runtime; it is returned by the same internal owner, and the public asynchronous request is not forged.
                    ownership::release(result).unwrap();
                    assert!(ownership::release(result).is_err());
                    assert_ne!(
                        super::citizensdk_wallet_state_get_active_wallet(result, &mut present, &mut index),
                        0
                    );
                    assert_eq!(present, 9);
                    ownership::release(hot).unwrap();
                    ownership::release(empty).unwrap();
                }
            }

            #[test]
            fn add_cancellation_drains_operation_and_preserves_already_committed_success() {
                futures_executor::block_on(async {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    let flag = Arc::new(AtomicBool::new(false));
                    let (cancel, cancellation) = futures_channel::oneshot::channel();
                    cancel.send(()).unwrap();
                    let observed = flag.clone();
                    let operation = async move {
                        assert!(observed.load(Ordering::Acquire));
                        // 模拟已经在持久提交边界内完成：必须排空并返回实际成功。 / Simulate completion already inside the persistent-commit boundary: drain and return actual success.
                        Ok::<_, crate::error::EngineError>(7)
                    };
                    assert_eq!(
                        super::add_accounts_or_cancellation(operation, Some(cancellation), flag)
                            .await
                            .unwrap(),
                        7
                    );
                });
            }
        }
    }

    #[cfg(all(test, not(feature = "chain")))]
    mod no_chain_tests {
    //! 验证未启用链模块时公开符号拒绝请求且不解引用宿主指针。 / Verify that when the chain module is not enabled, the public symbol rejects the request and does not refer to the host pointer.

    use super::*;
    use crate::history::abi::citizensdk_get_transaction_history;
    use crate::history::abi::citizensdk_sync_transaction_history;

    #[test]
    fn chain_symbols_reject_without_dereferencing_host_pointers() {
        // 没有链模块时，无效指针不会被读取；公开符号仍返回统一 Unsupported。 / When there is no chain module, the invalid pointer will not be read; the public symbol will still return the unified Unsupported.
        let unsupported = CitizenSdkErrorCode::Unsupported.as_i32();
        unsafe {
            assert_eq!(citizensdk_get_genesis_hash(0, ptr::null_mut()), unsupported);
            assert_eq!(
                citizensdk_get_finalized_account_balances(0, ptr::null(), u32::MAX, ptr::null_mut()),
                unsupported
            );
            assert_eq!(
                citizensdk_get_finalized_account_balance(0, ptr::null(), ptr::null_mut()),
                unsupported
            );
            assert_eq!(
                citizensdk_get_account_nonce(0, ptr::null(), ptr::null_mut()),
                unsupported
            );
            assert_eq!(
                citizensdk_get_best_fee_snapshot(0, ptr::null_mut()),
                unsupported
            );
            assert_eq!(
                citizensdk_get_transaction_history(0, ptr::null(), 100, ptr::null_mut()),
                unsupported
            );
            assert_eq!(
                citizensdk_sync_transaction_history(0, ptr::null_mut()),
                unsupported
            );
            assert_eq!(
                citizensdk_result_get_fee_snapshot(0, ptr::null_mut()),
                unsupported
            );
        }
    }

    }

}
