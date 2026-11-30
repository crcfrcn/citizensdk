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
        // 与已验证 Dart 实现保持相同恢复优先级：先清理补偿队列，再完成活动 cleanup， / Maintain the same recovery priority as the verified Dart implementation: clean up the compensation queue first, and then complete the activity cleanup,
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
#[path = "../../tests/wallet.rs"]
mod tests;

use crate::sign::SigningService;
use crate::wallet::model::{current_account, stable_profile};
use crate::wallet::vault::require_secure_device;
pub mod input;
pub mod model;
pub mod vault;
#[allow(unsafe_code)]
pub(crate) mod host;
