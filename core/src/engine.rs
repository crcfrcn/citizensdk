//! 组合SDK所选功能并持有实例生命周期和执行协调状态。 / Combine the selected functions of SDK and hold the instance lifecycle and execution coordination state.

// 组合实例所选链与钱包模块，协调能力、存储、生命周期和受控操作。 / Combine the selected chain and wallet module of the instance, coordinate ability, storage, lifecycle and controlled operation.

use crate::sign::SigningTransform;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::sync::Mutex;

use crate::chain::AccountId32;
use crate::chain::AccountNonce;
use crate::chain::AccountNonceSource;
use crate::capability::CapabilityName;
use crate::capability::CapabilityReason;
use crate::capability::CapabilitySnapshot;
use crate::store::contract::ChainDatabaseSnapshot;
use crate::store::contract::ChainDatabaseStore;
use crate::store::contract::EncryptedSecretBlobStore;
use crate::store::contract::RuntimeCacheStore;
use crate::transaction::TransactionHistoryIndex;
use crate::store::contract::TransactionHistoryStore;
use crate::store::contract::WalletProfileStore;
use crate::store::contract::MAX_PERSISTED_RUNTIME_METADATA_BYTES;

use crate::sign::AccountSignature;
use crate::chain::ChainSyncStatus;
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::sign::DefaultAccountChangeAuthorization;
use crate::transaction::ExecutionConclusion;
use crate::chain::ExportedChainState;
use crate::transaction::ExtrinsicWatchEvent;
use crate::chain::FinalizedAccountBalance;
use crate::chain::FinalizedBlockRef;
use crate::chain::Hash32;
use crate::capability::Modules;
use crate::transaction::OpaqueTransactionCall;
use crate::transaction::PreparedTransactionSummary;
use crate::chain::RuntimeContext;
use crate::wallet::vault::SecretBuffer;
use crate::wallet::vault::SecretVault;
use crate::transaction::SignedExtrinsic;
use crate::sign::SigningCompletion;
use crate::sign::SigningIntent;
use crate::chain::StateImportReceipt;
use crate::transaction::SubmittedExtrinsic;
use crate::transaction::TransactionExecutionCompleted;
use crate::transaction::TransactionExecutionId;
use crate::transaction::TransactionPreparationId;
use crate::transaction::UnverifiedReason;
use crate::chain::VerifiedBlockBody;
use crate::chain::VerifiedBlockHeader;
use crate::chain::VerifiedBlockRef;
use crate::chain::VerifiedChainClient;
use crate::wallet::model::WalletProfile;
use crate::wallet::model::WalletRecord;
use crate::wallet::model::WalletSignMode;
use crate::wallet::model::WalletState;
use zeroize::Zeroizing;

use crate::capability::CapabilityProbe;
use crate::capability::CapabilityTracker;
use crate::error::EngineError;
use crate::chain::context::RuntimeContextCache;
use crate::chain::state::validate_import_startup;
use crate::chain::state::validate_state_export;
use crate::chain::state::validate_state_import;
use crate::chain::state::EngineLifecycle;
use crate::chain::state::StateImportPolicy;
use crate::chain::state::StateImportRejection;
use crate::wallet::input::SystemWalletEntropy;
use crate::wallet::input::WalletWordCount;
use crate::wallet::PreparedWalletCreation;
use crate::sign::SigningService;
use crate::wallet::SystemWalletClock;
use crate::wallet::WalletPrivateKeyView;
use crate::wallet::WalletService;
use crate::wallet::WalletStateSnapshot;

#[cfg(feature = "chain")]
use crate::chain::account::AccountStateService;
#[cfg(feature = "chain")]
use crate::chain::account::BestFeeSnapshot;
#[cfg(feature = "chain")]
use crate::transaction::history::FinalizedHistoryRunGuard;
#[cfg(feature = "chain")]
use crate::transaction::history::FinalizedHistoryRuntime;
#[cfg(feature = "chain")]
use crate::chain::codec::SYSTEM_EVENTS_STORAGE_KEY;
#[cfg(feature = "chain")]
use crate::transaction::execution::persist_submit_and_verify_exact;
#[cfg(feature = "chain")]
use crate::transaction::execution::TransactionExecutionCancellation;
#[cfg(feature = "chain")]
use crate::transaction::history::TransactionHistoryService;
#[cfg(feature = "chain")]
use crate::transaction::outcome::verify_transaction_outcome;
#[cfg(feature = "chain")]
use crate::transaction::outcome::TransactionEvidence;
#[cfg(feature = "chain")]
use crate::transaction::prepare::build_prepared_transaction;
#[cfg(feature = "chain")]
use crate::transaction::prepare::PreparedTransaction;
#[cfg(feature = "chain")]
use crate::transaction::prepare::PreparedTransactionRegistry;

/// 引擎异步返回类型；嵌入层选择执行器。 / Engine async return type; the embedding layer chooses the executor.
pub type EngineFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, EngineError>> + Send + 'a>>;

/// 每个实例只组合实际启用的模块；链与钱包都可以缺席，绝不注入假 provider。 / Each instance only combines the actually enabled modules; chains and wallets can be absent, and never inject fake provider.
/// 完整装配与单模块装配使用同一实现，模块选择和实际资源共同约束能力快照。 / Complete assembly and single-module assembly use the same implementation, module selection and actual resources jointly constrain the ability snapshot.
impl CitizenEngine {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        network: Option<Arc<crate::chain::assets::ChainConfig>>,
        chain_client: Option<Arc<dyn VerifiedChainClient>>,

        secret_vault: Option<Arc<dyn SecretVault>>,
        chain_database: Option<Arc<dyn ChainDatabaseStore>>,
        runtime_cache: Option<Arc<dyn RuntimeCacheStore>>,
        wallet_profiles: Option<Arc<dyn WalletProfileStore>>,
        transaction_history: Option<Arc<dyn TransactionHistoryStore>>,
        encrypted_secrets: Option<Arc<dyn EncryptedSecretBlobStore>>,
    ) -> Self {
        Self {
            scope: network.as_ref().map(|n|n.scope()).unwrap_or_default(),
            network,
            chain_client,
            modules: Modules::full(),

            secret_vault,
            chain_database,
            runtime_cache,
            wallet_profiles,
            transaction_history,
            encrypted_secrets,
            account_nonce_source: None,

            catalog_closed: AtomicBool::new(false),
            runtime_contexts: Mutex::new(RuntimeContextCache::new()),
            capabilities: Mutex::new(EngineCapabilityState::default()),
            state: Arc::new(Mutex::new(EngineState::default())),
            chain_monitor: Mutex::new(crate::engine::ChainMonitorState::default()),
            #[cfg(feature = "chain")]
            prepared_transactions: Mutex::new(PreparedTransactionRegistry::default()),
            #[cfg(feature = "chain")]
            transaction_executions: Mutex::new(HashMap::new()),
        }
    }

    /// 实例模块选择只在创建期间固定，运行时不得绕过资源边界动态启用。 / The instance module selection is only fixed during creation, and it must not be dynamically enabled by bypassing the resource boundary at runtime.
    pub fn with_modules(mut self, modules: Modules) -> Self {
        self.modules = modules;
        self
    }

    pub fn network_identity(&self)->Result<crate::chain::ChainIdentity,EngineError> {Ok(self.network()?.identity.clone())}
    pub fn storage_scope(&self)->&str { &self.scope }
    pub(crate) fn with_scope(mut self,scope:String)->Self { self.scope=scope;self }
    fn network(&self)->Result<&Arc<crate::chain::assets::ChainConfig>,EngineError> {
        self.network.as_ref().ok_or_else(||EngineError::contract(ContractErrorCode::Unsupported,"实例未选择国家网络"))
    }

    pub const fn modules(&self) -> Modules {
        self.modules
    }

    /// 注入绑定准确 best Runtime 的 CitizenChain AccountNonceApi provider。 / Inject the CitizenChain AccountNonceApi provider that binds the exact best Runtime.
    ///
    /// 该 API 不是交易池感知 nonce；钱包广播安全由历史仓储中同账户 durable / This API is not a trading pool perception nonce; wallet broadcast security is guaranteed by the same account in the historical warehouse.
    /// single-flight pending CAS 门保证；没有该 provider 时不开放钱包交易构造。 / Single-flight pending CAS door guarantee; the wallet transaction structure is not open when there is no provider.
    pub fn with_account_nonce_source(
        mut self,
        account_nonce_source: Arc<dyn AccountNonceSource>,
    ) -> Self {
        self.account_nonce_source = Some(account_nonce_source);
        self
    }

    pub(crate) fn chain_client(&self) -> Result<&Arc<dyn VerifiedChainClient>, EngineError> {
        if !self.modules.contains(Modules::CHAIN) {
            return Err(component_missing("chain_module"));
        }
        self.chain_client
            .as_ref()
            .ok_or_else(|| component_missing("chain_client"))
    }

    pub(crate) fn runtime_cache(&self) -> Option<&Arc<dyn RuntimeCacheStore>> {
        self.runtime_cache.as_ref()
    }

    pub(crate) fn chain_database(&self) -> Option<&Arc<dyn ChainDatabaseStore>> {
        self.chain_database.as_ref()
    }

    pub(crate) fn secret_vault(&self) -> Option<&Arc<dyn SecretVault>> {
        self.secret_vault.as_ref()
    }

    pub(crate) fn wallet_profiles(&self) -> Option<&Arc<dyn WalletProfileStore>> {
        self.wallet_profiles.as_ref()
    }

    pub(crate) fn transaction_history(&self) -> Option<&Arc<dyn TransactionHistoryStore>> {
        self.transaction_history.as_ref()
    }

    pub(crate) fn encrypted_secrets(&self) -> Option<&Arc<dyn EncryptedSecretBlobStore>> {
        self.encrypted_secrets.as_ref()
    }

    pub(crate) fn account_nonce_source(&self) -> Option<&Arc<dyn AccountNonceSource>> {
        self.account_nonce_source.as_ref()
    }

    /// 是否注入了任何 SDK 热钱包交易栈组件。 / Whether any SDK hot wallet trading stack components have been injected.
    ///
    /// 只要宿主开始组合钱包能力，原始 signed-extrinsic 提交入口就必须服从 / As long as the host starts to combine wallet capabilities, the original signed-extrinsic submission entrance must obey.
    /// pending-before-broadcast 合同，不能因组件只装配了一部分而退回无历史旁路。 / The pending-before-broadcast contract cannot be returned without a historical bypass because only part of the component is assembled.
    /// nonce provider 只读取公开链状态，不属于秘密组件；纯链提交不能因此被误判为钱包。 / Nonce provider only reads the public chain status and is not a secret component; pure chain submission cannot be misjudged as a wallet.
    fn has_any_wallet_transaction_component(&self) -> bool {
        self.secret_vault.is_some()
            || self.wallet_profiles.is_some()
            || self.encrypted_secrets.is_some()
    }

    fn enforce_component_presence(&self, probes: &mut [CapabilityProbe]) {
        for probe in probes {
            let (compiled, selected, present) = match probe.name {
                CapabilityName::WalletProfile => (
                    cfg!(feature = "wallet"),
                    self.modules.contains(Modules::WALLET),
                    self.wallet_profiles.is_some(),
                ),
                CapabilityName::LocalSigning => (
                    cfg!(feature = "signing"),
                    self.modules.contains(Modules::SIGNING),
                    self.secret_vault.is_some()
                        && self.wallet_profiles.is_some()
                        && self.encrypted_secrets.is_some(),
                ),
                CapabilityName::HardwareVault | CapabilityName::UserAuthentication => (
                    cfg!(feature = "wallet") || cfg!(feature = "signing"),
                    self.modules.bits() & (Modules::WALLET | Modules::SIGNING) != 0,
                    self.secret_vault.is_some(),
                ),
                CapabilityName::History => (
                    cfg!(feature = "history"),
                    self.modules.contains(Modules::HISTORY),
                    self.chain_client.is_some() && self.transaction_history.is_some(),
                ),
                CapabilityName::BackgroundSync => (
                    cfg!(feature = "history"),
                    self.modules.contains(Modules::HISTORY),
                    self.chain_client.is_some()
                        && self.chain_database.is_some()
                        && self.transaction_history.is_some(),
                ),
                CapabilityName::TransactionBuild => (
                    cfg!(feature = "transactions"),
                    self.modules.contains(Modules::TRANSACTIONS),
                    self.chain_client.is_some() && self.account_nonce_source.is_some(),
                ),
                CapabilityName::TransactionSubmit | CapabilityName::TransactionVerify => (
                    cfg!(feature = "transactions"),
                    self.modules.contains(Modules::TRANSACTIONS),
                    self.chain_client.is_some(),
                ),
                CapabilityName::ChainRead => (
                    cfg!(feature = "chain"),
                    self.modules.contains(Modules::CHAIN),
                    self.chain_client.is_some(),
                ),
            };
            probe.supported &= compiled;
            if !selected {
                // 实例选择与资源就绪分开：未选模块才关闭 enabled。 / Instance selection is separated from resource readiness: the module is not selected until enabled is closed.
                probe.enabled = false;
                probe.runtime_ready = false;
                probe.not_ready_reason = Some(CapabilityReason::HostDisabled);
            } else if !present {
                // 例如纯链交易模块能提交外部签名交易，但无金库时不能构造本地钱包交易。 / For example, a chain-only transaction module can submit externally signed transactions but cannot construct local-wallet transactions without a vault.
                probe.runtime_ready = false;
                probe.not_ready_reason = Some(CapabilityReason::DependencyNotReady);
            }
        }
    }
}

/// 独立于产品的CitizenSDK核心引擎。 / Product-independent CitizenSDK Core Engine.
pub struct CitizenEngine {
    network: Option<Arc<crate::chain::assets::ChainConfig>>,
    scope: String,
    chain_client: Option<Arc<dyn VerifiedChainClient>>,
    modules: Modules,

    secret_vault: Option<Arc<dyn SecretVault>>,
    chain_database: Option<Arc<dyn ChainDatabaseStore>>,
    runtime_cache: Option<Arc<dyn RuntimeCacheStore>>,
    wallet_profiles: Option<Arc<dyn WalletProfileStore>>,
    transaction_history: Option<Arc<dyn TransactionHistoryStore>>,
    encrypted_secrets: Option<Arc<dyn EncryptedSecretBlobStore>>,
    account_nonce_source: Option<Arc<dyn AccountNonceSource>>,
    // 本地目录的销毁事实独立于链状态锁，链错误不能污染只读准入。 / The fact of destruction of the local directory is independent of the chain state lock, and chain errors cannot pollute read-only access.
    catalog_closed: AtomicBool,
    runtime_contexts: Mutex<RuntimeContextCache>,
    capabilities: Mutex<EngineCapabilityState>,
    state: Arc<Mutex<EngineState>>,
    chain_monitor: Mutex<crate::engine::ChainMonitorState>,
    /// 不持久化、仅属于当前实例的交易准备资源；条目不包含钱包秘密。 / Non-persistent, instance-scoped transaction preparations. Entries contain no wallet secret.
    #[cfg(feature = "chain")]
    prepared_transactions: Mutex<PreparedTransactionRegistry>,
    /// 声称的冷签名执行；每个价值都是其冻结签名材料的唯一所有者。 / Claimed cold-sign executions; each value is the sole owner of its frozen signer material.
    #[cfg(feature = "chain")]
    transaction_executions: Mutex<HashMap<TransactionExecutionId, ClaimedTransactionExecution>>,
}

#[cfg(feature = "chain")]
struct ClaimedTransactionExecution {
    preparation_id: TransactionPreparationId,
    prepared: PreparedTransaction,
}

/// `execute`的引擎完成：热帐户是终端，冷帐户只暴露一个 适配器就绪意图，FFI立即绑定到现有的QR_V1会话存储。
/// Engine completion of `execute`: hot accounts are terminal, cold accounts expose only an
/// adapter-ready intent which the FFI immediately binds to the existing QR_V1 session store.
#[derive(Clone, Debug)]
pub enum TransactionExecutionStart {
    Completed(TransactionExecutionCompleted),
    ExternalSigning {
        execution_id: TransactionExecutionId,
        source_account_id: AccountId32,
        call_data_hash: Hash32,
        action: u16,
        intent: SigningIntent,
    },
}

#[derive(Default)]
struct EngineCapabilityState {
    tracker: CapabilityTracker,
    /// 已完成宿主组件过滤、尚未叠加 Engine 生命周期的原始事实。 / The original fact that the host component has been filtered and the Engine lifecycle has not been superimposed.
    base_probes: Option<Vec<CapabilityProbe>>,
}

#[derive(Debug)]
struct EngineState {
    lifecycle: EngineLifecycle,
    generation: u64,
    provisional_import: Option<FinalizedBlockRef>,
    verified_finalized: Option<FinalizedBlockRef>,
    export_in_progress: bool,
    /// 已取得生命周期租约、尚未完成全部 provider/store await 的历史操作数。 / The lifecycle lease has been obtained and the historical operation of all provider/store await has not been completed.
    ///
    /// finalized 历史的一次原子提交可能跨越多个 await。stop/dispose 只有在这里为 / An atomic submission of finalized history may span multiple awaits. Stop/dispose only here for
    /// 0 时才能切换代际，从而保证最后一个 CAS 也不能穿越 Engine 停止边界。 / Only at 0 can the intergeneration be switched, so as to ensure that the last CAS cannot cross the Engine stop boundary.
    inflight_history_operations: u64,
    /// 内部安全查看从登记到 UI/认证双排空的租约；普通请求完成不能替代它。 / Internal secure-reveal lease from registration through draining both UI and authentication; ordinary request completion cannot substitute.
    private_key_views: u64,
    /// QR 审阅/认证期间保持原 Engine 代际，停止必须等待真实 await 排空。 / Retain the original Engine generation during QR review/authentication; stop must await actual draining.
    qr_operations: u64,
    /// 历史读取准入；停止节点后也保持暂停，不能兼作本地钱包操作互斥。 / Historical reading access; it is also paused after stopping the node, and cannot be mutually exclusive as a local wallet operation.
    history_paused: bool,
    /// 仅标记正在排空/执行的钱包变更；与链是否运行无关。 / Mark only wallet mutations executing or draining; this is independent of whether the chain is running.
    wallet_mutation_in_progress: bool,
    history_cancel: Arc<crate::engine::MonitorCancellation>,
    history_drain_waiters: Vec<std::task::Waker>,
}

impl Default for EngineState {
    fn default() -> Self {
        Self {
            lifecycle: EngineLifecycle::Created,
            generation: 0,
            provisional_import: None,
            verified_finalized: None,
            export_in_progress: false,
            inflight_history_operations: 0,
            private_key_views: 0,
            qr_operations: 0,
            history_paused: false,
            wallet_mutation_in_progress: false,
            history_cancel: Arc::new(crate::engine::MonitorCancellation::default()),
            history_drain_waiters: Vec::new(),
        }
    }
}

impl CitizenEngine {
    /// SDK 内部 SPI：仅登记受控查看，不暴露普通账户秘密读取能力。 / SDK internal SPI: only register for controlled viewing, do not expose the secret reading ability of ordinary accounts.
    #[doc(hidden)]
    pub fn internal_private_key_view(
        &self,
        account_id: AccountId32,
        private_key_view_vault: Option<Arc<dyn SecretVault>>,
    ) -> Result<Arc<InternalPrivateKeyView>, EngineError> {
        if !cfg!(feature = "wallet") || !self.modules.contains(Modules::WALLET) {
            return Err(EngineError::contract(
                ContractErrorCode::Unsupported,
                "安全查看要求 wallet 模块",
            ));
        }
        // FFI 只从本实例原 Host 构造专属观察器金库；不是业务可注入的秘密 API。 / FFI constructs the dedicated observer vault only from this instance's original Host; this is not a secret API injectable by business code.
        let service = self
            .wallet_service()?
            .with_private_key_view_vault(private_key_view_vault);
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if !matches!(
            state.lifecycle,
            EngineLifecycle::Created | EngineLifecycle::Running | EngineLifecycle::Stopped
        ) || state.private_key_views != 0
        {
            return Err(EngineError::contract(
                ContractErrorCode::Conflict,
                "实例不处于稳定生命周期或已有安全查看",
            ));
        }
        state.private_key_views += 1;
        let lease = EnginePrivateKeyViewLease {
            state: Arc::clone(&self.state),
            generation: state.generation,
        };
        Ok(Arc::new(InternalPrivateKeyView {
            service,
            account_id,
            lease: Mutex::new(Some(lease)),
            state: Mutex::new(InternalPrivateKeyViewState::default()),
        }))
    }

    /// 原子替换宿主及 provider 的能力事实。revision 的所有权留在 Engine 内部，防止绑定层生成分歧计数。
    /// Atomically replace host/provider capability facts. Revision ownership
    /// remains inside the Engine so bindings cannot create divergent counters.
    pub fn update_capabilities(
        &self,
        mut probes: Vec<CapabilityProbe>,
    ) -> Result<CapabilitySnapshot, EngineError> {
        self.enforce_component_presence(&mut probes);
        // 所有同时观察 lifecycle/capabilities 的路径统一按 state -> capabilities / All paths that observe lifecycle/capabilities at the same time are unified according to state -> capabilities
        // 加锁，避免 stop/dispose 与宿主 probe 更新交错后发布过期的 Running 快照。 / Lock to avoid posting expired Running snapshots after stop/dispose and host probe update stagger.
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        let effective = probes_for_lifecycle(probes.clone(), state.lifecycle);
        let mut capabilities = self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        let snapshot = capabilities.tracker.update(effective)?;
        capabilities.base_probes = Some(probes);
        Ok(snapshot)
    }

    /// 仅替换钱包相关事实；保留同一能力真源中的链/历史状态及生命周期门。 / Only replace the wallet-related facts; keep the chain/historical status and lifecycle gate in the true source of the same ability.
    /// 探测已在锁外完成，这里不调用仓储、金库或provider。 / Probing has already completed outside the lock; do not call storage, the vault, or the provider here.
    pub fn update_local_wallet_readiness(
        &self,
        updates: Vec<CapabilityProbe>,
    ) -> Result<CapabilitySnapshot, EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        let mut capabilities = self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        let mut probes = capabilities.base_probes.clone().ok_or_else(|| {
            EngineError::CapabilityUnavailable("capability state has not been established".into())
        })?;
        for update in updates {
            if matches!(
                update.name,
                CapabilityName::WalletProfile
                    | CapabilityName::HardwareVault
                    | CapabilityName::UserAuthentication
                    | CapabilityName::LocalSigning
            ) {
                let target = probes
                    .iter_mut()
                    .find(|probe| probe.name == update.name)
                    .ok_or_else(|| {
                        EngineError::CapabilityUnavailable("wallet capability is missing".into())
                    })?;
                *target = update;
            }
        }
        self.enforce_component_presence(&mut probes);
        let snapshot = capabilities
            .tracker
            .update(probes_for_lifecycle(probes.clone(), state.lifecycle))?;
        capabilities.base_probes = Some(probes);
        Ok(snapshot)
    }

    /// 公开链查询仅刷新真实 provider 就绪事实，不重新读取无关钱包/历史仓储。 / The public chain query only refreshes the fact that the real provider is ready, and does not re-read the irrelevant wallet/historical storage.
    /// 其余原始 probe 保留；模块、组件和 lifecycle 仍经过与全量刷新相同的门。 / The rest of the original probe is retained; modules, components and lifecycle still go through the same gate as the full refresh.
    pub fn update_chain_readiness(
        &self,
        runtime_ready: bool,
    ) -> Result<CapabilitySnapshot, EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        let mut capabilities = self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        let mut probes = capabilities.base_probes.clone().ok_or_else(|| {
            EngineError::CapabilityUnavailable(
                "capability state has not been established".to_owned(),
            )
        })?;
        let chain_read = probes
            .iter_mut()
            .find(|probe| probe.name == CapabilityName::ChainRead)
            .ok_or_else(|| {
                EngineError::CapabilityUnavailable("chain capability is missing".to_owned())
            })?;
        chain_read.runtime_ready = runtime_ready;
        chain_read.not_ready_reason = (!runtime_ready).then_some(CapabilityReason::ChainUnsynced);
        self.enforce_component_presence(&mut probes);
        let snapshot = capabilities
            .tracker
            .update(probes_for_lifecycle(probes.clone(), state.lifecycle))?;
        capabilities.base_probes = Some(probes);
        Ok(snapshot)
    }

    pub fn capabilities(&self) -> Result<Option<CapabilitySnapshot>, EngineError> {
        let _state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        Ok(self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .tracker
            .current()
            .cloned())
    }

    /// 当前引擎自有的生命周期。 绑定可以观察它，但不能设置 它绕过状态导入门。
    /// Current Engine-owned lifecycle. Bindings may observe it but cannot set
    /// it to bypass state import gates.
    pub fn lifecycle(&self) -> Result<EngineLifecycle, EngineError> {
        Ok(self
            .state
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .lifecycle)
    }

    /// 返回 SDK 发行包链资料中的 genesis_hash，不调用 provider、网络或钱包仓储。 / Return to genesis_hash in the SDK distribution packet chain data, and do not call provider, network or wallet warehousing.
    ///
    /// 静态链身份不依赖 Running 或同步就绪，但仍要求已编译、已选择 chain 模块， / The static chain identity does not depend on Running or synchronous readiness, but still requires compiled and selected chain modules.
    /// 且实例没有销毁；不能借此为未启用链功能的实例开放另一条链入口。 / And the instance has not been destroyed; this cannot be used to open another chain entrance for instances that do not enable the chain function.
    pub fn genesis_hash(&self) -> Result<Hash32, EngineError> {
        if !cfg!(feature = "chain") || !self.modules.contains(Modules::CHAIN) {
            return Err(EngineError::contract(
                ContractErrorCode::Unsupported,
                "genesis_hash requires the compiled and selected chain module",
            ));
        }
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle == EngineLifecycle::Disposed {
            return Err(lifecycle_error("genesis_hash requires a live Engine"));
        }
        Ok(self.network()?.identity.genesis_hash())
    }

    /// 通过引擎功能读取提供商经过验证的最佳头 和生命周期门。 装订必须使用这种方法，而不是保留 或者暴露提供者本身。
    /// Read the provider's verified best head through the Engine capability
    /// and lifecycle gate. Bindings must use this method instead of retaining
    /// or exposing the provider itself.
    pub fn best_head(&self) -> EngineFuture<'_, VerifiedBlockRef> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_best_head()
                .await
                .map_err(EngineError::from)
        })
    }

    /// 阅读提供商的独立验证的最终标题。 / Read the provider's independently verified finalized head.
    pub fn finalized_head(&self) -> EngineFuture<'_, FinalizedBlockRef> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_finalized_head()
                .await
                .map_err(EngineError::from)
        })
    }

    /// 运行中的轻节点即使尚未同步，也必须能报告真实状态；不能用数据就绪门禁 / Even if the running light node has not been synchronized, it must be able to report the real state; data-ready access control cannot be used.
    /// 阻止读取is_usable本身。模块/宿主准入保留，余额与交易仍走原完整就绪检查。 / Prevent reading is_usable itself. Module/host access is reserved, and the balance and transaction are still intact for inspection.
    pub fn chain_sync_status(&self) -> EngineFuture<'_, ChainSyncStatus> {
        Box::pin(async move {
            self.require_running_capability_admission(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_sync_status()
                .await
                .map_err(EngineError::from)
        })
    }

    /// 通过提供商经过验证的最终祖先来解决一个高度。 / Resolve one height through the provider's verified finalized ancestry.
    pub fn finalized_block_at(&self, number: u64) -> EngineFuture<'_, FinalizedBlockRef> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_finalized_block_at(number)
                .await
                .map_err(EngineError::from)
        })
    }

    pub fn finalized_block_range(
        &self,
        start: u64,
        end: u64,
    ) -> EngineFuture<'_, Vec<FinalizedBlockRef>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_finalized_blocks_at(start, end)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 证明调用方提供的哈希/高度对是最终的规范块。 / Prove that a caller-supplied hash/height pair is the finalized canonical block.
    pub fn resolve_finalized_block(
        &self,
        hash: Hash32,
        number: u64,
    ) -> EngineFuture<'_, FinalizedBlockRef> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .resolve_finalized_block(hash, number)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 读取并加密地将解码的标头绑定到一个精确的验证块上。 / Read and cryptographically bind the decoded header to one exact verified block.
    pub fn block_header_at(
        &self,
        block: VerifiedBlockRef,
    ) -> EngineFuture<'_, VerifiedBlockHeader> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_block_header_at(block)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 读取一个经过验证的精确块的有序不透明外在。 / Read the ordered opaque extrinsics of one exact verified block.
    pub fn block_body_at(&self, block: VerifiedBlockRef) -> EngineFuture<'_, VerifiedBlockBody> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_block_body_at(block)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 在 provider 已验证的准确区块上读取一个存储键。 / Read one storage key at one exact, provider-verified block.
    pub fn storage_at(
        &self,
        block: VerifiedBlockRef,
        key: Vec<u8>,
    ) -> EngineFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_storage_at(block, key)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 在同一准确区块上批量读取存储键，保留输入顺序与重复条目。
    /// Read a batch of storage keys at one exact block while preserving input
    /// order and duplicate entries.
    pub fn storage_batch_at(
        &self,
        block: VerifiedBlockRef,
        keys: Vec<Vec<u8>>,
    ) -> EngineFuture<'_, Vec<Option<Vec<u8>>>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_storage_batch_at(block, keys)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 读取一个准确 finalized 块上的有界 storage key 页面。 / Read the bounded storage key page on an accurate finalized block.
    pub fn storage_keys_paged(
        &self,
        block: FinalizedBlockRef,
        prefix: Vec<u8>,
        start_key: Option<Vec<u8>>,
        limit: u32,
    ) -> EngineFuture<'_, Vec<Vec<u8>>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_storage_keys_paged(block, prefix, start_key, limit)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 在一个准确 verified block 上执行 opaque Runtime API。 / Execute opaque Runtime API on an accurate verified block.
    pub fn call_runtime_api(
        &self,
        block: VerifiedBlockRef,
        method: String,
        arguments: Vec<u8>,
    ) -> EngineFuture<'_, Vec<u8>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .call_runtime_api(block, method, arguments)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 返回最终块中原始 `System.Events` 字节。事件解码及全部产品语义归接入应用；SDK 只固定协议存储键和锚点。
    /// Return raw finalized `System.Events` bytes. Event decoding and all product semantics stay
    /// in the integrating application; the SDK only fixes the protocol storage key and anchor.
    #[cfg(feature = "chain")]
    pub fn finalized_system_events_at(
        &self,
        block: FinalizedBlockRef,
    ) -> EngineFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            self.chain_client()?
                .get_finalized_storage_at(block, SYSTEM_EVENTS_STORAGE_KEY.to_vec())
                .await
                .map_err(EngineError::from)
        })
    }

    /// 从准确 finalized `System.Account` 读取一个账户的公开余额。 / Read the public balance of an account from the accurate finalized `System.Account`.
    #[cfg(feature = "chain")]
    pub fn finalized_account_balance(
        &self,
        account_id: AccountId32,
    ) -> EngineFuture<'_, FinalizedAccountBalance> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            AccountStateService::new(
                self.network()?.identity.clone(),
                self.chain_client()?.as_ref(),
                self.account_nonce_source().map(|source| source.as_ref()),
            )
            .finalized_account_balance(account_id)
            .await
        })
    }

    /// 批量余额保持输入顺序和重复项，底层只请求去重后的 storage key。 / The batch balance maintains the input order and duplicate items, and the bottom layer only requests the storage key after deduplication.
    #[cfg(feature = "chain")]
    pub fn finalized_account_balances(
        &self,
        account_ids: Vec<AccountId32>,
    ) -> EngineFuture<'_, Vec<FinalizedAccountBalance>> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            AccountStateService::new(
                self.network()?.identity.clone(),
                self.chain_client()?.as_ref(),
                self.account_nonce_source().map(|source| source.as_ref()),
            )
            .finalized_account_balances(account_ids)
            .await
        })
    }

    /// 读取绑定准确 best Runtime 的链 nonce；同账户并发由 durable pending 门串行化。 / Read the chain nonce that binds the exact best Runtime; the same account is serialized by the durable pending gate.
    #[cfg(feature = "chain")]
    pub fn account_next_index(&self, account_id: AccountId32) -> EngineFuture<'_, AccountNonce> {
        Box::pin(async move {
            // 公开链 nonce 读取不接触私钥，不能要求交易构造或钱包模块。 / The public chain nonce reading does not touch the private key, and cannot require the transaction structure or wallet module.
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            AccountStateService::new(
                self.network()?.identity.clone(),
                self.chain_client()?.as_ref(),
                self.account_nonce_source().map(|source| source.as_ref()),
            )
            .account_next_index(account_id)
            .await
        })
    }

    /// 准备一项应用拥有的不透明 RuntimeCall，不读取或使用任何钱包密钥。 / Prepare one application-owned opaque RuntimeCall without reading or using any wallet key.
    ///
    /// 该准备工作是非持久的、实例绑定和一次性的。 一个来源帐户可能 只有一个机上或准备好的条目；不相关的来源帐户保持并行。
    /// The preparation is non-persistent, instance-bound and single-use. One source account may
    /// have only one in-flight or prepared entry; unrelated source accounts remain concurrent.
    #[cfg(feature = "chain")]
    pub fn prepare_transaction(
        &self,
        source_account_id: AccountId32,
        call_data: Vec<u8>,
    ) -> EngineFuture<'_, PreparedTransactionSummary> {
        let preparation = (|| {
            self.require_capabilities(&[
                CapabilityName::ChainRead,
                CapabilityName::TransactionBuild,
            ])?;
            let call = OpaqueTransactionCall::try_new(call_data)?;
            let generation = {
                let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                if state.lifecycle != EngineLifecycle::Running {
                    return Err(lifecycle_error(
                        "transaction preparation requires a running Engine generation",
                    ));
                }
                state.generation
            };
            let preparation_id = self
                .prepared_transactions
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?
                .reserve(source_account_id)?;
            Ok((
                call,
                generation,
                preparation_id,
                Arc::clone(self.chain_client()?),
                Arc::clone(self.account_nonce_source().ok_or_else(|| {
                    EngineError::CapabilityUnavailable("account_nonce_source_missing".to_owned())
                })?),
            ))
        })();
        Box::pin(async move {
            let (call, generation, preparation_id, chain_client, nonce_source) = preparation?;
            let built = async {
                let mut prepared = build_prepared_transaction(
                    chain_client.as_ref(),
                    nonce_source.as_ref(),
                    preparation_id,
                    generation,
                    source_account_id,
                    call,
                )
                .await?;
                if let Some((_, _, target)) = prepared.rebind_parameters()? {
                    let wallet = self.wallet_state().await?;
                    if wallet.cleanup_pending()
                        || wallet.default_account_id().is_none()
                        || !wallet.ordered_account_ids().contains(&source_account_id)
                    {
                        return Err(EngineError::contract(
                            ContractErrorCode::Conflict,
                            "自助换绑必须从当前默认账户切换到另一本机账户",
                        ));
                    }
                    let effective = target.filter(|target| wallet.ordered_account_ids().contains(target))
                        .unwrap_or(source_account_id);
                    if wallet.default_account_id() != Some(effective) {
                        prepared.freeze_rebind_wallet(wallet);
                    }
                } else if prepared.register_parameters()?.is_some() {
                    let wallet = self.wallet_state().await?;
                    if !wallet.cleanup_pending() && wallet.default_account_id() != Some(source_account_id)
                        && wallet.ordered_account_ids().contains(&source_account_id)
                    {
                        prepared.freeze_rebind_wallet(wallet);
                    }
                }
                Ok(prepared)
            }
            .await;
            let prepared = match built {
                Ok(prepared) => prepared,
                Err(error) => {
                    self.prepared_transactions
                        .lock()
                        .map_err(|_| EngineError::StatePoisoned)?
                        .release_reservation(source_account_id, preparation_id);
                    return Err(error);
                }
            };
            let current = {
                let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                state.lifecycle == EngineLifecycle::Running
                    && state.generation == generation
                    && prepared.generation() == generation
            };
            if !current {
                self.prepared_transactions
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?
                    .release_reservation(source_account_id, preparation_id);
                return Err(EngineError::contract(
                    ContractErrorCode::Conflict,
                    "transaction preparation outlived its Engine generation",
                ));
            }
            let mut registry = self
                .prepared_transactions
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?;
            let result = registry.commit(source_account_id, preparation_id, prepared);
            if result.is_err() {
                registry.release_reservation(source_account_id, preparation_id);
            }
            result
        })
    }

    /// 取消当前实例拥有的一项准备资源；身份未知或已经消耗时直接拒绝。 / Cancel one instance-owned preparation. Unknown or already-consumed identities fail closed.
    #[cfg(feature = "chain")]
    pub fn cancel_prepared_transaction(
        &self,
        preparation_id: TransactionPreparationId,
    ) -> Result<(), EngineError> {
        #[cfg(feature = "chain")]
        self.prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .cancel(preparation_id)
            .map(|_| ())
            .ok_or_else(|| {
                EngineError::contract(
                    ContractErrorCode::NotFound,
                    "transaction preparation 不存在、已取消或已失效",
                )
            })
    }

    /// ABI仅为实际自助换绑预留目录事件；普通交易不增加目录读取或事件槽。 / ABI only reserves directory events for actual self-service binding; general transactions do not add directory reading or event slots.
    #[cfg(feature = "chain")]
    pub(crate) fn transaction_rebind_wallet(
        &self,
        id: [u8; 16],
    ) -> Result<Option<WalletStateSnapshot>, EngineError> {
        if let Some(wallet) = self
            .prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .rebind_wallet(TransactionPreparationId::try_new(id)?)
        {
            return Ok(Some(wallet));
        }
        Ok(self
            .transaction_executions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .get(&TransactionExecutionId::try_new(id)?)
            .and_then(|execution| execution.prepared.rebind_wallet().cloned()))
    }

    /// 原子消耗一个制剂，并运行通用热/冷执行闭包。 / Atomically consume one preparation and run the generic hot/cold execution closure.
    #[cfg(feature = "chain")]
    pub fn execute_prepared_transaction(
        &self,
        preparation_id: TransactionPreparationId,
    ) -> EngineFuture<'_, TransactionExecutionStart> {
        let claimed = (|| {
            self.require_capabilities(&[
                CapabilityName::ChainRead,
                CapabilityName::TransactionBuild,
                CapabilityName::TransactionSubmit,
                CapabilityName::TransactionVerify,
                CapabilityName::History,
                CapabilityName::WalletProfile,
            ])?;
            let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if state.lifecycle != EngineLifecycle::Running {
                return Err(lifecycle_error(
                    "transaction execution requires a running Engine generation",
                ));
            }
            let generation = state.generation;
            drop(state);
            let prepared = self
                .prepared_transactions
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?
                .claim(preparation_id)
                .ok_or_else(|| {
                    EngineError::contract(
                        ContractErrorCode::NotFound,
                        "transaction preparation 不存在或已经消费",
                    )
                })?;
            Ok((generation, prepared))
        })();
        Box::pin(async move {
            let (generation, prepared) = claimed?;
            let summary = prepared.summary();
            let source = summary.source_account_id();
            let result = async {
                // 准备阶段已冻结同一准确块的 Runtime、nonce 和待签字节。 / In the preparation stage, the same exact block of Runtime, nonce and pending signature sections have been frozen.
                // 执行只消费这一份结果；账户并发门及验签继续生效，不再联网重建或换 nonce。 / Only consume this result; account concurrency and signature verification continue to take effect, and no more network reconstruction or change nonce.
                let execution_is_current = {
                    let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                    state.lifecycle == EngineLifecycle::Running
                        && state.generation == generation
                        && prepared.generation() == generation
                };
                if !execution_is_current {
                    return Err(EngineError::contract(
                        ContractErrorCode::Conflict,
                        "transaction execution outlived its Engine generation",
                    ));
                }
                let sign_mode = self.wallet_account_sign_mode(source).await?;
                self.history_service()?
                    .preflight_execution_before_signing(
                        source,
                        prepared.call_data().len(),
                        prepared.signed_extrinsic_len(),
                    )
                    .await?;
                // 同一随机标识贯穿准备、执行与历史，观察者可精确关联本次签名。 / The same random identification runs through preparation, execution and history, and the observer can accurately associate this signature.
                let execution_id = TransactionExecutionId::try_new(preparation_id.into_bytes())?;
                let intent = prepared.signing_intent()?;
                match sign_mode {
                    Some(WalletSignMode::Hot) => {
                        let completion = self.sign_wallet_intent(intent).await?;
                        if completion.account_id() != source
                            || completion.payload_hash()
                                != prepared.signing_intent()?.payload_hash()?
                        {
                            return Err(EngineError::contract(
                                ContractErrorCode::Integrity,
                                "热签完成值与冻结交易不一致",
                            ));
                        }
                        let completed = self
                            .complete_claimed_transaction(
                                execution_id,
                                preparation_id,
                                prepared,
                                completion.signature(),
                                None,
                            )
                            .await?;
                        Ok(TransactionExecutionStart::Completed(completed))
                    }
                    Some(WalletSignMode::Cold) => {
                        let action = prepared.external_action()?;
                        self.transaction_executions
                            .lock()
                            .map_err(|_| EngineError::StatePoisoned)?
                            .insert(
                                execution_id,
                                ClaimedTransactionExecution {
                                    preparation_id,
                                    prepared,
                                },
                            );
                        Ok(TransactionExecutionStart::ExternalSigning {
                            execution_id,
                            source_account_id: source,
                            call_data_hash: summary.call_data_hash(),
                            action,
                            intent,
                        })
                    }
                    None => Err(EngineError::contract(
                        ContractErrorCode::NotFound,
                        "transaction source 不存在于 WalletState",
                    )),
                }
            }
            .await;
            if result.is_err() {
                self.prepared_transactions
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?
                    .finish(source, preparation_id);
            }
            result
        })
    }

    /// 在QR_V1适配器验证其确切响应后，继续进行一次声称的冷执行。 / Continue one claimed cold execution after the QR_V1 adapter verified its exact response.
    #[cfg(feature = "chain")]
    pub fn complete_external_transaction_execution(
        &self,
        execution_id: TransactionExecutionId,
        signature: AccountSignature,
        cancellation: TransactionExecutionCancellation,
    ) -> EngineFuture<'_, TransactionExecutionCompleted> {
        let claimed = self
            .transaction_executions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)
            .and_then(|mut executions| {
                executions.remove(&execution_id).ok_or_else(|| {
                    EngineError::contract(
                        ContractErrorCode::NotFound,
                        "transaction execution 不存在或已经消费",
                    )
                })
            });
        Box::pin(async move {
            let claimed = claimed?;
            let source = claimed.prepared.summary().source_account_id();
            let preparation_id = claimed.preparation_id;
            let result = self
                .complete_claimed_transaction(
                    execution_id,
                    preparation_id,
                    claimed.prepared,
                    signature,
                    Some(&cancellation),
                )
                .await;
            if result.is_err() {
                self.prepared_transactions
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?
                    .finish(source, preparation_id);
            }
            result
        })
    }

    /// 仅取消尚未坚持的冷执行。 持久/广播事实永远不会被删除。 / Cancel only a not-yet-persisted cold execution. Durable/broadcast facts are never removed.
    #[cfg(feature = "chain")]
    pub fn cancel_transaction_execution(
        &self,
        execution_id: TransactionExecutionId,
    ) -> Result<(), EngineError> {
        let claimed = self
            .transaction_executions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .remove(&execution_id)
            .ok_or_else(|| {
                EngineError::contract(
                    ContractErrorCode::NotFound,
                    "transaction execution 不存在、已消费或已广播",
                )
            })?;
        self.prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .finish(
                claimed.prepared.summary().source_account_id(),
                claimed.preparation_id,
            );
        Ok(())
    }

    #[cfg(feature = "chain")]
    async fn complete_claimed_transaction(
        &self,
        execution_id: TransactionExecutionId,
        preparation_id: TransactionPreparationId,
        prepared: PreparedTransaction,
        signature: AccountSignature,
        cancellation: Option<&TransactionExecutionCancellation>,
    ) -> Result<TransactionExecutionCompleted, EngineError> {
        let summary = prepared.summary();
        let source = summary.source_account_id();
        let call_data = prepared.call_data().to_vec();
        let runtime = prepared.runtime_context().clone();
        let genesis_hash = prepared.identity().genesis_hash();
        let nonce = prepared.nonce().value();

        let generation = prepared.generation();
        let rebind = prepared.rebind_parameters()?;
        let registration = prepared.register_parameters()?;
        let wallet = prepared.rebind_wallet().cloned();
        let build = prepared.complete_with_signature(signature)?;
        let result = persist_submit_and_verify_exact(
            self.chain_client()?.as_ref(),
            &self.history_service()?,
            execution_id,
            source,
            summary.call_data_hash(),
            call_data,
            summary.best_block(),
            runtime,
            genesis_hash,
            nonce,
            build.extrinsic().clone(),
            cancellation,
        )
        .await;
        let outcome = async {
            let completed = result?;
            if let (Some((cid, revision, target)), Some(wallet)) = (rebind, wallet.as_ref()) {
                // 冷热共用此收尾；链上成功事实先持久保存，目录失败不能重写为交易失败。 / Hot and cold share this closing; the success fact on the chain is saved permanently first, and the failure of the directory cannot be rewritten as a transaction failure.
                if let crate::transaction::TransactionExecutionResolution::Finalized(
                    ExecutionConclusion::Success { .. },
                ) = completed.resolution()
                {
                    self.finish_identity_rebind(wallet, &cid, revision, target, &completed, || {
                        if cancellation.is_some_and(TransactionExecutionCancellation::is_cancelled)
                        {
                            return Err(EngineError::Cancelled);
                        }
                        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                        if state.lifecycle != EngineLifecycle::Running
                            || state.generation != generation
                        {
                            return Err(EngineError::contract(
                                ContractErrorCode::Conflict,
                                "换绑收尾已超出原Engine代次",
                            ));
                        }
                        Ok(())
                    })
                    .await?;
                }
            }
            if let (Some((cid, backups)), Some(wallet)) = (registration, wallet.as_ref()) {
                if let crate::transaction::TransactionExecutionResolution::Finalized(
                    ExecutionConclusion::Success { block, .. },
                ) = completed.resolution() {
                    let client = self.chain_client()?;
                    let finalized = client.resolve_finalized_block(block.hash(), block.number()).await?;
                    if finalized.verified() != *block {
                        return Err(EngineError::contract(ContractErrorCode::Integrity, "注册最终区块不一致"));
                    }
                    let runtime = client.get_finalized_runtime_context_at(finalized).await?;
                    let metadata = crate::chain::codec::decode_metadata_strict(runtime.metadata())?;
                    let keys = ["AccountIdByCid", "BackupAccountsByCid", "BindingRevisionByCid"]
                        .into_iter()
                        .map(|entry| {
                            let address = subxt_core::dynamic::storage(
                                "Identity", entry, vec![subxt_core::dynamic::Value::from_bytes(&cid)],
                            );
                            subxt_core::storage::get_address_bytes(&address, &metadata)
                                .map_err(|error| EngineError::InvalidMetadata(error.to_string()))
                        }).collect::<Result<Vec<_>, _>>()?;
                    let rows = client.get_finalized_storage_batch_at(finalized, keys).await?;
                    if rows.as_slice() != [
                        Some(source.as_bytes().to_vec()),
                        Some(backups.concat()),
                        Some(1u64.to_le_bytes().to_vec()),
                    ] {
                        return Err(EngineError::contract(ContractErrorCode::Integrity,
                            "注册已上链，三账户结果不一致，禁止重发交易"));
                    }
                    self.local_wallet_read_service()?.commit_finalized_rebind(wallet, source, || {
                        if cancellation.is_some_and(TransactionExecutionCancellation::is_cancelled) {
                            return Err(EngineError::Cancelled);
                        }
                        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                        if state.lifecycle != EngineLifecycle::Running || state.generation != generation {
                            return Err(EngineError::Cancelled);
                        }
                        Ok(())
                    }).await?;
                }
            }
            Ok(completed)
        }
        .await;
        // 同账户门直到公开目录收尾完成才释放；错误与取消仍按原路径归还。 / The same account door will not be released until the completion of the public catalog; errors and cancellations are still returned according to the original path.
        self.prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .finish(source, preparation_id);
        outcome
    }

    /// 同次自助换绑的链上证明是唯一授权；不把任意成功交易或宿主布尔值当作证明。 / The on-chain proof of the same self-service swapping is the only authorization; do not take any successful transaction or host Boolean value as proof.
    #[cfg(feature = "chain")]
    pub(crate) async fn finish_identity_rebind(
        &self,
        before: &WalletStateSnapshot,
        cid: &[u8],
        revision: u64,
        target: Option<AccountId32>,
        completed: &TransactionExecutionCompleted,
        ensure_current: impl Fn() -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        use subxt_core::ext::codec::Decode;
        let invalid = || {
            EngineError::contract(
                ContractErrorCode::Integrity,
                "链上交易已完成，自助换绑证明不完整；本机默认账户未同步，禁止重发交易",
            )
        };
        ensure_current()?;
        let crate::transaction::TransactionExecutionResolution::Finalized(ExecutionConclusion::Success {
            block,
            extrinsic_index: index,
        }) = completed.resolution()
        else {
            return Err(invalid());
        };
        let recovering = target.is_some();
        let (block, index, target) = (*block, *index, target.unwrap_or(completed.source_account_id()));
        let client = self.chain_client()?;
        let finalized = client
            .resolve_finalized_block(block.hash(), block.number())
            .await?;
        if finalized.verified() != block {
            return Err(invalid());
        }
        let runtime = client.get_finalized_runtime_context_at(finalized).await?;
        if runtime.block() != block {
            return Err(invalid());
        }
        let raw = client
            .get_finalized_storage_at(finalized, SYSTEM_EVENTS_STORAGE_KEY.to_vec())
            .await?
            .ok_or_else(invalid)?;
        let decoded = crate::chain::codec::decode_system_events(runtime.metadata(), &raw)?;
        let events: serde_json::Value = serde_json::from_slice(&decoded).map_err(|_| invalid())?;
        let matches = events
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter(|event| {
                event["extrinsic_index"].as_u64() == Some(u64::from(index))
                    && event["pallet"] == "Identity"
                    && event["name"] == "CidAccountIdRebound"
            })
            .collect::<Vec<_>>();
        let [event] = matches.as_slice() else {
            return Err(invalid());
        };
        let bytes = |value: &serde_json::Value| -> Result<Vec<u8>, EngineError> {
            let mut value = value;
            while let Some(array) = value
                .as_array()
                .filter(|array| array.len() == 1 && array[0].is_array())
            {
                value = &array[0];
            }
            value
                .as_array()
                .ok_or_else(invalid)?
                .iter()
                .map(|item| {
                    item.as_str()
                        .and_then(|s| s.parse::<u8>().ok())
                        .ok_or_else(invalid)
                })
                .collect()
        };
        let fields = &event["fields"];
        let previous = AccountId32::from_bytes(
            bytes(&fields["previous_account_id"])?.try_into().map_err(|_| invalid())?,
        );
        if bytes(&fields["cid_number"])? != cid
            || (!recovering && before.default_account_id() != Some(previous))
            || bytes(&fields["new_account_id"])? != target.as_bytes()
            || fields["binding_revision"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                != revision.checked_add(1)
        {
            return Err(invalid());
        }
        // 同一精确块末态再核对双向绑定，避免块内后续交易已将该CID再次换走。 / Check the two-way binding at the end of the same precise block to avoid that the subsequent transaction in the block has changed the CID again.
        let metadata = crate::chain::codec::decode_metadata_strict(runtime.metadata())?;
        let key = |entry: &str, value: &[u8]| {
            let address = subxt_core::dynamic::storage(
                "Identity",
                entry,
                vec![subxt_core::dynamic::Value::from_bytes(value)],
            );
            subxt_core::storage::get_address_bytes(&address, &metadata)
                .map_err(|error| EngineError::InvalidMetadata(error.to_string()))
        };
        let rows = client
            .get_finalized_storage_batch_at(
                finalized,
                vec![
                    key("AccountIdByCid", cid)?,
                    key("BindingRevisionByCid", cid)?,
                    key("CidRegistry", cid)?,
                    key("CidByAccountId", target.as_bytes())?,
                    key("CidByAccountId", previous.as_bytes())?,
                ],
            )
            .await?;
        if rows.len() != 5 {
            return Err(invalid());
        }
        let registry = rows[2].as_ref().ok_or_else(invalid)?;
        let request = serde_json::json!({"op":"decode_storage", "pallet":"Identity",
            "entry":"CidRegistry", "value":registry});
        let registry: serde_json::Value = serde_json::from_slice(&crate::chain::codec::chain_codec(
            runtime.metadata(),
            &serde_json::to_vec(&request).map_err(|_| invalid())?,
        )?)
        .map_err(|_| invalid())?;
        let rev = rows[1]
            .as_ref()
            .filter(|v| v.len() == 8)
            .ok_or_else(invalid)?;
        let reverse = rows[3].as_ref().ok_or_else(invalid)?;
        let mut reverse = reverse.as_slice();
        let reversed = Vec::<u8>::decode(&mut reverse).map_err(|_| invalid())?;
        if rows[0].as_deref() != Some(target.as_bytes().as_slice())
            || u64::decode(&mut rev.as_slice()).map_err(|_| invalid())? != revision + 1
            || registry["status"]["variant"] != "Active"
            || reversed != cid
            || !reverse.is_empty()
            || rows[4].is_some()
        {
            return Err(invalid());
        }
        let effective = if before.ordered_account_ids().contains(&target) {
            target
        } else {
            completed.source_account_id()
        };
        self.local_wallet_read_service()?
            .commit_finalized_rebind(before, effective, ensure_current)
            .await?;
        Ok(())
    }

    /// 从同一准确 best Runtime metadata 解码费率、最低费和存在性存款。 / Decode rates, minimum fees and existential deposits from the same accurate best Runtime metadata.
    #[cfg(feature = "chain")]
    pub fn best_fee_snapshot(&self) -> EngineFuture<'_, BestFeeSnapshot> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            AccountStateService::new(
                self.network()?.identity.clone(),
                self.chain_client()?.as_ref(),
                self.account_nonce_source().map(|source| source.as_ref()),
            )
            .best_fee_snapshot()
            .await
        })
    }

    /// 读取不含秘密的钱包公开资料；轻节点尚未启动时也可使用本机钱包能力。 / Read the public information of the wallet that does not contain secrets; the local wallet capability can also be used when the light node has not been started.
    pub fn wallet_profile(&self) -> EngineFuture<'_, Option<WalletProfile>> {
        let service = self.local_wallet_read_service();
        Box::pin(async move { service?.profile().await })
    }

    /// 稳定冷热目录、初始化和待清理事实共享同一读取，不把读取失败合成为空钱包。 / Stable hot and cold directories, initialization and facts to be cleaned share the same reading, and do not combine reading failures into empty wallets.
    pub fn wallet_state(&self) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_read_service();
        Box::pin(async move { service?.state().await })
    }

    /// 公开付款选择不需要签名/金库就绪；修订检查和写入由唯一钱包服务负责。 / Selecting public payment options requires neither signing nor vault readiness; the sole wallet service owns revision checking and writes.
    /// 诊断快照引用由绑定层验证实例归属；Engine再比对当前修订和完整原记录。 / The diagnostic snapshot reference is attributed to the binding layer to verify the instance; Engine then compares the current revision and the complete original record.
    pub fn repair_hot_wallet(
        &self,
        expected_revision: u64,
        record: WalletRecord,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::LocalSigning,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move {
            let state = self
                .with_wallet_monitor_paused(service?.repair_hot_wallet(expected_revision, &record))
                .await?;
            WalletStateSnapshot::from_state(&state)
        })
    }
    pub fn rename_diagnostic_wallet(
        &self,
        expected_revision: u64,
        record: WalletRecord,
        name: String,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move {
            let state = service?
                .rename_diagnostic_wallet(expected_revision, &record, &name)
                .await?;
            WalletStateSnapshot::from_state(&state)
        })
    }
    pub fn delete_diagnostic_wallet(
        &self,
        expected_revision: u64,
        record: WalletRecord,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let required: &[CapabilityName] = if matches!(record, WalletRecord::Profile { .. }) {
            &[CapabilityName::WalletProfile, CapabilityName::HardwareVault]
        } else {
            &[CapabilityName::WalletProfile]
        };
        let service = self.local_wallet_service(required);
        Box::pin(async move {
            self.with_wallet_monitor_paused(
                service?.delete_diagnostic_wallet(expected_revision, &record),
            )
            .await
        })
    }

    pub fn set_active_wallet(
        &self,
        expected_revision: u64,
        wallet_index: u32,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move {
            let state = service?
                .set_active_wallet(expected_revision, wallet_index)
                .await?;
            WalletStateSnapshot::from_state(&state)
        })
    }

    /// 钱包级改名不借用账户改名，不触碰账户身份、默认顺序或密钥。 / Wallet-level name change does not borrow account name change, and does not touch account identity, default order or key.
    pub fn rename_wallet(
        &self,
        expected_revision: u64,
        wallet_index: u32,
        name: String,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move {
            let state = service?
                .rename_wallet(expected_revision, wallet_index, &name)
                .await?;
            WalletStateSnapshot::from_state(&state)
        })
    }

    pub fn import_cold_wallet_account(
        &self,
        account_id: AccountId32,
        name: String,
    ) -> EngineFuture<'_, crate::wallet::model::ColdWalletAccount> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move { service?.import_cold_account(account_id, &name).await })
    }

    pub fn import_cold_wallet_cc58(
        &self,
        cc58_address: String,
        name: String,
    ) -> EngineFuture<'_, crate::wallet::model::ColdWalletAccount> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move {
            service?
                .import_cold_cc58_account(&cc58_address, &name)
                .await
        })
    }

    /// 面向公开绑定的唯一普通重排入口：revision 必须匹配，且第一项保持不变。 / The only ordinary re-setching entrance for public binding: the revision must be matched, and the first item remains unchanged.
    pub fn reorder_wallet_accounts_without_default_change(
        &self,
        expected_revision: u64,
        ordered_account_ids: Vec<AccountId32>,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move {
            let state = service?
                .reorder_accounts_without_default_change(expected_revision, ordered_account_ids)
                .await?;
            WalletStateSnapshot::from_state(&state)
        })
    }

    pub fn rename_cold_wallet_account(
        &self,
        account_id: AccountId32,
        name: String,
    ) -> EngineFuture<'_, crate::wallet::model::ColdWalletAccount> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move { service?.rename_cold_account(account_id, &name).await })
    }

    pub fn delete_cold_wallet_account(&self, account_id: AccountId32) -> EngineFuture<'_, ()> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move { service?.delete_cold_account(account_id).await })
    }

    /// 统一账户改名；账户类型只决定底层公开事实所在位置，不改变业务调用形状。 / Unified account name change; the account type only determines the location of the underlying public facts, and does not change the shape of the business call.
    pub fn rename_wallet_account_any(
        &self,
        account_id: AccountId32,
        name: String,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        Box::pin(async move {
            match self.wallet_account_sign_mode(account_id).await? {
                Some(WalletSignMode::Hot) => {
                    self.rename_wallet_account(account_id, name).await?;
                }
                Some(WalletSignMode::Cold) => {
                    self.rename_cold_wallet_account(account_id, name).await?;
                }
                None => {
                    return Err(EngineError::contract(
                        ContractErrorCode::NotFound,
                        "钱包账户不存在",
                    ));
                }
            }
            self.wallet_state().await
        })
    }

    /// 统一账户删除；冷账户路径不要求硬件金库，热账户仍执行原有精确清理。 / Unified account deletion: the cold-account path requires no hardware vault, while hot accounts still perform the existing precise cleanup.
    pub fn delete_wallet_account_any(
        &self,
        account_id: AccountId32,
    ) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        let hardware = self.require_local_capabilities(&[CapabilityName::HardwareVault]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.delete_account_any(account_id, hardware))
                .await
        })
    }

    pub fn wallet_account_sign_mode(
        &self,
        account_id: AccountId32,
    ) -> EngineFuture<'_, Option<WalletSignMode>> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move { service?.account_sign_mode(account_id).await })
    }

    /// 对硬件密钥、全部密文和 child 公钥做一次完整核验。 / Do a complete verification of the hardware key, all citertext and child public key.
    pub fn usable_wallet_profile(&self) -> EngineFuture<'_, Option<WalletProfile>> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move { service?.usable_profile().await })
    }

    /// 生成一次性恢复词会话；准备阶段不会写入 profile、密文或硬件 KEK。 / Generate a one-time recovery word session; the preparation stage will not be written to profile, cymertext or hardware KEK.
    pub fn prepare_wallet_creation(
        &self,
        word_count: WalletWordCount,
        password: Zeroizing<String>,
    ) -> EngineFuture<'_, PreparedWalletCreation> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move { service?.prepare_create(word_count, password).await })
    }

    /// 用户确认已经备份恢复词后消费会话并提交钱包。 / The user confirms that he has backed up the recovery words and then consumes the session and submits the wallet.
    pub fn commit_wallet_creation_after_backup(
        &self,
        prepared: PreparedWalletCreation,
    ) -> EngineFuture<'_, WalletProfile> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.commit_create_after_backup(prepared))
                .await
        })
    }

    pub fn import_wallet(
        &self,
        mnemonic: SecretBuffer,
        password: Zeroizing<String>,
    ) -> EngineFuture<'_, WalletProfile> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.import(&mnemonic, &password))
                .await
        })
    }

    pub fn add_wallet_accounts(
        &self,
        mnemonic: SecretBuffer,
        password: Zeroizing<String>,
        indices: Vec<u32>,
        cancelled: Arc<AtomicBool>,
    ) -> EngineFuture<'_, WalletProfile> {
        self.add_wallet_accounts_with_algorithm(
            mnemonic,
            password,
            indices,
            cancelled,
            mldsa::AccountAlgorithm::default(),
        )
    }

    pub fn add_wallet_accounts_with_algorithm(
        &self,
        mnemonic: SecretBuffer,
        password: Zeroizing<String>,
        indices: Vec<u32>,
        cancelled: Arc<AtomicBool>,
        algorithm: mldsa::AccountAlgorithm,
    ) -> EngineFuture<'_, WalletProfile> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(
                service?
                    .with_add_cancellation(cancelled)
                    .add_accounts(&mnemonic, &password, &indices, algorithm),
            )
            .await
        })
    }

    /// 显式“下一个账户”，复用与指定追加相同的归属校验、金库和提交路径。 / The explicit next-account operation reuses the same ownership validation, vault, and commit path as appending a specified account.
    pub fn add_next_wallet_account(
        &self,
        mnemonic: SecretBuffer,
        password: Zeroizing<String>,
        cancelled: Arc<AtomicBool>,
    ) -> EngineFuture<'_, WalletProfile> {
        self.add_next_wallet_account_with_algorithm(
            mnemonic,
            password,
            cancelled,
            mldsa::AccountAlgorithm::default(),
        )
    }

    pub fn add_next_wallet_account_with_algorithm(
        &self,
        mnemonic: SecretBuffer,
        password: Zeroizing<String>,
        cancelled: Arc<AtomicBool>,
        algorithm: mldsa::AccountAlgorithm,
    ) -> EngineFuture<'_, WalletProfile> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(
                service?
                    .with_add_cancellation(cancelled)
                    .add_next_account(&mnemonic, &password, algorithm),
            )
            .await
        })
    }

    pub fn set_active_wallet_account(
        &self,
        account_id: AccountId32,
    ) -> EngineFuture<'_, WalletProfile> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move { service?.set_active_account(account_id).await })
    }

    pub fn rename_wallet_account(
        &self,
        account_id: AccountId32,
        name: String,
    ) -> EngineFuture<'_, WalletProfile> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move { service?.rename_account(account_id, &name).await })
    }

    /// 使用 SDK 安全账户密文签名；公开签名模块独立于钱包管理模块。 / Use SDK to secure account password signature; the public signature module is independent of the wallet management module.
    pub fn sign_wallet_payload(
        &self,
        account_id: AccountId32,
        message: Vec<u8>,
    ) -> EngineFuture<'_, AccountSignature> {
        Box::pin(async move {
            self.require_local_capabilities(&[
                CapabilityName::LocalSigning,
                CapabilityName::HardwareVault,
                CapabilityName::UserAuthentication,
            ])?;
            // LocalSigning 可独立于钱包管理模块启用，但仍必须从同一 WalletState / LocalSigning can be enabled independently of the wallet management module, but it must still be from the same WalletState
            // 真源核对热/冷账户；不能调用要求 WalletProfile capability 的公开管理入口。 / True source check hot/cold accounts; cannot call the public management entrance that requires WalletProfile capability.
            match self.wallet_service()?.account_sign_mode(account_id).await? {
                Some(WalletSignMode::Hot) => {}
                Some(WalletSignMode::Cold) => {
                    return Err(EngineError::Contract(ContractError::new(
                        ContractErrorCode::Unsupported,
                        "冷账户必须由独立外部设备完成签名",
                    )));
                }
                None => {
                    return Err(EngineError::Contract(ContractError::new(
                        ContractErrorCode::NotFound,
                        "签名账户不存在",
                    )));
                }
            }
            let service = SigningService::new(
                Arc::clone(self.network()?),
                &self.scope,
                self.secret_vault()
                    .cloned()
                    .ok_or_else(|| component_missing("secret_vault"))?,
                self.wallet_profiles()
                    .cloned()
                    .ok_or_else(|| component_missing("wallet_profile_store"))?,
                self.encrypted_secrets()
                    .cloned()
                    .ok_or_else(|| component_missing("encrypted_secret_blob_store"))?,
            );
            service.sign(account_id, message).await
        })
    }

    /// 与产品无关的热签名路径，用于经过验证的不透明意图。 / Product-independent hot signing path for a validated opaque intent.
    ///
    /// 路由以 WalletState 为权威。冷账户绝不能落入 Vault；返回签名在越过 Engine 边界前必须与冻结的变换结果核验。
    /// WalletState is authoritative for routing. Cold accounts are never allowed to fall through
    /// to Vault, and the returned signature is verified against the frozen transform before it
    /// crosses the Engine boundary.
    pub fn sign_wallet_intent(&self, intent: SigningIntent) -> EngineFuture<'_, SigningCompletion> {
        Box::pin(async move {
            match self
                .wallet_service()?
                .account_sign_mode(intent.account_id())
                .await?
            {
                Some(WalletSignMode::Hot) => {}
                Some(WalletSignMode::Cold) => {
                    return Err(EngineError::contract(
                        ContractErrorCode::Unsupported,
                        "冷账户必须通过 external signer transport 完成签名",
                    ));
                }
                None => {
                    return Err(EngineError::contract(
                        ContractErrorCode::NotFound,
                        "签名账户不存在",
                    ));
                }
            }
            self.require_local_capabilities(&[
                CapabilityName::LocalSigning,
                CapabilityName::HardwareVault,
                CapabilityName::UserAuthentication,
            ])?;
            let service = SigningService::new(
                Arc::clone(self.network()?),
                &self.scope,
                self.secret_vault()
                    .cloned()
                    .ok_or_else(|| component_missing("secret_vault"))?,
                self.wallet_profiles()
                    .cloned()
                    .ok_or_else(|| component_missing("wallet_profile_store"))?,
                self.encrypted_secrets()
                    .cloned()
                    .ok_or_else(|| component_missing("encrypted_secret_blob_store"))?,
            );
            let signature = service.sign_intent_guarded(&intent, &|| Ok(())).await?;
            let message = crate::sign::signing_message_for_account(
                intent.account_id(),
                intent.payload(),
                intent.transform(),
                signature.algorithm(),
            )?;

            if !crate::sign::verify(intent.account_id(), message, signature.clone())? {
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "热钱包签名未通过原账户和冻结 transform 复核",
                ));
            }
            Ok(SigningCompletion::new(
                intent.account_id(),
                intent.payload_hash()?,
                signature,
            ))
        })
    }

    /// 用当前 SDK 钱包 revision 和 CSPRNG nonce 冻结默认账户变更。 / Freeze a default-account mutation using the current SDK wallet revision and CSPRNG nonce.
    pub fn prepare_default_wallet_account_change(
        &self,
        expected_revision: u64,
        ordered_account_ids: Vec<AccountId32>,
        ttl_seconds: u64,
    ) -> EngineFuture<'_, DefaultAccountChangeAuthorization> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        Box::pin(async move {
            service?
                .prepare_default_account_change(expected_revision, ordered_account_ids, ttl_seconds)
                .await
        })
    }

    /// 只提交对上面返回的准确且不可变授权所作的签名。 / Commit only a signature over the exact immutable authorization returned above.
    pub fn commit_default_wallet_account_change<'a>(
        &'a self,
        authorization: &'a DefaultAccountChangeAuthorization,
        signature: impl Into<AccountSignature> + Send + 'a,
    ) -> EngineFuture<'a, WalletState> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        let signature = signature.into();
        Box::pin(async move {
            service?
                .commit_default_account_change(authorization, signature)
                .await
        })
    }

    /// 热钱包默认账户变更使用同一个通用签名意图，再采用与外部签名完全相同的准确 CAS 提交；账户模式绝不由调用方提供。
    /// Hot default changes use the same generic signing intent, then the same exact CAS commit as
    /// external signatures. The account mode is never supplied by the caller.
    pub fn authorize_hot_default_wallet_account_change(
        &self,
        authorization: DefaultAccountChangeAuthorization,
    ) -> EngineFuture<'_, WalletState> {
        Box::pin(async move {
            let intent = authorization.signing_intent()?;
            let completion = self.sign_wallet_intent(intent).await?;
            self.commit_default_wallet_account_change(&authorization, completion.signature())
                .await
        })
    }

    /// 已验证链调用审阅独立于钱包管理；不启动 provider，也不调用宿主传入的 metadata。 / Verified chain call review is independent of wallet management; provider is not started, and metadata input from the host is not called.
    #[cfg(all(feature = "qr", feature = "chain"))]
    pub fn review_qr_sign_request(
        &self,
        request: crate::qr::SignRequest,
    ) -> EngineFuture<'_, crate::qr::review::QrReview> {
        Box::pin(async move {
            let lease = self.begin_qr_operation()?;
            let result =
                crate::qr::review::review_request(self.chain_client()?.as_ref(), request).await?;
            lease.ensure_current()?;
            Ok(result)
        })
    }

    /// 用户确认后的唯一 QR 安全签名管线：复查相同 Runtime，复用 SigningService，最后再验真。 / The only QR security signature pipeline after user confirmation: review the same Runtime, reuse SigningService, and finally verify the authenticity.
    #[cfg(all(feature = "qr", feature = "chain"))]
    pub fn sign_qr_review<'a>(
        &'a self,
        review: crate::qr::review::QrReview,
        ensure_current: impl Fn() -> Result<(), EngineError> + Send + Sync + 'a,
    ) -> EngineFuture<'a, AccountSignature> {
        Box::pin(async move {
            let lease = self.begin_qr_operation()?;
            self.require_local_capabilities(&[
                CapabilityName::LocalSigning,
                CapabilityName::HardwareVault,
                CapabilityName::UserAuthentication,
            ])?;
            ensure_current()?;
            let client = self.chain_client()?;
            let current =
                crate::qr::review::review_request(client.as_ref(), review.request().clone()).await?;
            if !review.matches(&current) {
                return Err(EngineError::contract(
                    ContractErrorCode::Conflict,
                    "确认后交易 Runtime 或检查点已改变",
                ));
            }
            let guard = || {
                lease.ensure_current()?;
                ensure_current()
            };
            let service = SigningService::new(
                Arc::clone(self.network()?),
                &self.scope,
                self.secret_vault()
                    .cloned()
                    .ok_or_else(|| component_missing("secret_vault"))?,
                self.wallet_profiles()
                    .cloned()
                    .ok_or_else(|| component_missing("wallet_profile_store"))?,
                self.encrypted_secrets()
                    .cloned()
                    .ok_or_else(|| component_missing("encrypted_secret_blob_store"))?,
            );
            let message = review.request().signing_message().map_err(|_| {
                EngineError::contract(ContractErrorCode::Decode, "二维码签名载荷无效")
            })?;
            let signer_account_id = AccountId32::from_bytes(
                *review
                    .request()
                    .require_signer()
                    .map_err(|_| {
                        EngineError::contract(ContractErrorCode::Decode, "二维码未指定签名账户")
                    })?
                    .as_bytes(),
            );
            let transform = if review.request().action >= 256 {
                SigningTransform::SubstrateSigningPayload
            } else {
                SigningTransform::Raw
            };
            let signing_payload = if review.request().action >= 256 {
                review.request().review_payload.clone()
            } else {
                message.clone()
            };
            let intent = SigningIntent::try_new(signer_account_id, signing_payload, transform)?;
            let signature = service.sign_intent_guarded(&intent, &guard).await?;
            if review.request().algorithm_hint != 0 && review.request().algorithm_hint != signature.algorithm() {
                return Err(EngineError::contract(ContractErrorCode::Conflict, "签名算法与二维码要求不一致"));
            }
            let message = crate::sign::signing_message_for_account(
                intent.account_id(),
                intent.payload(),
                intent.transform(),
                signature.algorithm(),
            )?;
            guard()?;

            if !crate::sign::verify(signer_account_id, message, signature.clone())? {
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "二维码签名未通过原账户和已审阅载荷复核",
                ));
            }
            guard()?;
            let current =
                crate::qr::review::review_request(client.as_ref(), review.request().clone()).await?;
            if !review.matches(&current) {
                return Err(EngineError::contract(
                    ContractErrorCode::Conflict,
                    "认证期间交易 Runtime 或检查点已改变",
                ));
            }
            guard()?;
            Ok(signature)
        })
    }

    #[cfg(all(feature = "qr", feature = "chain"))]
    fn begin_qr_operation(&self) -> Result<EngineQrOperationLease, EngineError> {
        if !self.modules.contains(Modules::QR | Modules::CHAIN) {
            return Err(EngineError::contract(
                ContractErrorCode::Unsupported,
                "链调用审阅要求 qr 与 chain 模块",
            ));
        }
        self.require_capabilities(&[CapabilityName::ChainRead])?;
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running {
            return Err(lifecycle_error("二维码审阅要求已运行的 verified chain"));
        }
        state.qr_operations = state
            .qr_operations
            .checked_add(1)
            .ok_or_else(|| lifecycle_error("二维码操作数量耗尽"))?;
        Ok(EngineQrOperationLease {
            state: Arc::clone(&self.state),
            generation: state.generation,
        })
    }

    pub fn delete_wallet_account(&self, account_id: AccountId32) -> EngineFuture<'_, ()> {
        let service = self
            .local_wallet_service(&[CapabilityName::WalletProfile, CapabilityName::HardwareVault]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.delete_account(account_id))
                .await
        })
    }

    pub fn delete_wallet(&self) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[CapabilityName::WalletProfile]);
        let hardware = self.require_local_capabilities(&[CapabilityName::HardwareVault]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.wipe_wallets(hardware))
                .await
        })
    }

    /// 签名删除与无签名擦除分开接纳，共用WalletService的唯一清理路径。 / Signature deletion is accepted separately from non-signature erasure, and the only cleaning path of WalletService is shared.
    pub fn sign_and_delete_wallet(&self) -> EngineFuture<'_, WalletStateSnapshot> {
        let service = self.local_wallet_service(&[
            CapabilityName::WalletProfile,
            CapabilityName::LocalSigning,
            CapabilityName::HardwareVault,
            CapabilityName::UserAuthentication,
        ]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.sign_and_delete_wallet())
                .await
        })
    }

    pub fn reconcile_wallet_cleanup(&self) -> EngineFuture<'_, ()> {
        let service = self
            .local_wallet_service(&[CapabilityName::WalletProfile, CapabilityName::HardwareVault]);
        Box::pin(async move {
            self.with_wallet_monitor_paused(service?.reconcile_cleanup())
                .await
        })
    }

    /// 从本地仅执行存储中读取确定性公共页面。 / Reads a deterministic public page from the local execution-only store.
    #[cfg(feature = "chain")]
    pub fn get_transaction_history(
        &self,
        before_execution_id: Option<TransactionExecutionId>,
        limit: usize,
    ) -> EngineFuture<'_, crate::transaction::TransactionHistoryPage> {
        let service = self.history_service();
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::History])?;
            service?.page(before_execution_id, limit).await
        })
    }

    /// 最多根据最终的链证据对32非终端SDK执行进行核对。 / Reconciles at most 32 non-terminal SDK executions against finalized chain evidence.
    #[cfg(feature = "chain")]
    pub fn sync_transaction_history(&self) -> EngineFuture<'_, TransactionHistoryIndex> {
        let preparation = self.prepare_finalized_history_runtime(&[
            CapabilityName::ChainRead,
            CapabilityName::History,
            CapabilityName::TransactionSubmit,
            CapabilityName::TransactionVerify,
        ]);
        Box::pin(async move {
            let (runtime, guard) = preparation?;

            let (mut positions, mut rebroadcasted) = {
                let monitor = self
                    .chain_monitor
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?;
                (
                    monitor.execution_positions.clone(),
                    monitor.rebroadcasted_executions.clone(),
                )
            };
            let state = runtime
                .reconcile_generic_execution_batch(&mut positions, &mut rebroadcasted, &guard)
                .await?;
            guard.ensure_current()?;
            let mut monitor = self
                .chain_monitor
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?;
            monitor.execution_positions = positions;
            monitor.rebroadcasted_executions = rebroadcasted;
            Ok(state)
        })
    }

    /// 提交宿主在 SDK 外部完成签名的完整 extrinsic。 / Submit the complete extrinsic signed by the host outside the SDK.
    ///
    /// 这是供已完成签名的纯链客户端使用的高级入口，不是 SDK 钱包交易入口。只要当前 / This is an advanced entrance for pure chain clients who have completed the signature, not the SDK wallet transaction entrance. As long as the current
    /// Engine 注入任一钱包交易栈组件，该交易哈希就必须已经由内部钱包路径写入 pending， / Engine injects any wallet transaction stack component, and the transaction hash must have been written to pending by the internal wallet path.
    /// 否则拒绝广播。交易池接受仍不等于链上执行成功。 / Otherwise, the broadcast will be refused. The acceptance of the trading pool still does not mean the successful execution on the chain.
    #[cfg(feature = "chain")]
    pub fn submit_signed_extrinsic(
        &self,
        extrinsic: SignedExtrinsic,
    ) -> EngineFuture<'_, SubmittedExtrinsic> {
        Box::pin(async move {
            self.require_capabilities(&[
                CapabilityName::ChainRead,
                CapabilityName::TransactionSubmit,
            ])?;
            if self.has_any_wallet_transaction_component() {
                self.require_capabilities(&[CapabilityName::History])?;
                let best = self.chain_client()?.get_best_head().await?;
                let context = self.chain_client()?.get_runtime_context_at(best).await?;
                if context.block() != best {
                    return Err(EngineError::BlockContextMismatch(
                        "原始提交哈希使用的 Runtime context 不属于当前 best 块".to_owned(),
                    ));
                }
                let transaction_hash = crate::transaction::outcome::signed_extrinsic_hash(&context, &extrinsic)?;
                self.history_service()?
                    .require_recorded_before_broadcast(transaction_hash)
                    .await?;
            }
            extrinsic.validate_v5_submission()?;
            self.chain_client()?
                .submit_extrinsic(extrinsic)
                .await
                .map_err(EngineError::from)
        })
    }

    /// 提交并监听宿主在 SDK 外部完成签名的完整 extrinsic。 / Submit and listen to the complete extrinsic of the host's signature outside the SDK.
    ///
    /// 这是供已完成签名的纯链客户端使用的高级入口；底层 provider 的 watch 合同会广播 / This is an advanced entrance for pure chain clients who have completed the signature; the watch contract of the underlying provider will be broadcast.
    /// extrinsic，而不是只观察一个既有哈希。只要 Engine 注入任一钱包交易栈组件，就必须 / Extrinsic, instead of just observing an existing hash. As long as Engine injects any wallet trading stack component, it must
    /// 改用内部高层钱包交易路径，避免绕过 pending-before-broadcast 合同。 / Use the internal high-level wallet transaction path to avoid bypassing the pending-before-broadcast contract.
    pub fn watch_signed_extrinsic(
        &self,
        extrinsic: SignedExtrinsic,
    ) -> Result<crate::ContractStream<'_, ExtrinsicWatchEvent>, EngineError> {
        self.require_capabilities(&[CapabilityName::ChainRead, CapabilityName::TransactionSubmit])?;
        if self.has_any_wallet_transaction_component() {
            return Err(EngineError::contract(
                ContractErrorCode::InvalidState,
                "组合钱包组件后禁止原始 submit-and-watch；钱包交易必须使用高层交易入口",
            ));
        }
        #[cfg(feature = "chain")]
        extrinsic.validate_v5_submission()?;
        Ok(self.chain_client()?.watch_extrinsic(extrinsic))
    }

    /// 保留向提供商启动的单向过渡。 / Reserve the one-way transition into provider startup.
    pub fn begin_provider_start(&self) -> Result<(), EngineError> {
        self.chain_client()?;
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Created || state.export_in_progress {
            return Err(lifecycle_error(
                "provider start requires a never-started Engine",
            ));
        }
        require_no_inflight_history_operations(&state, "provider start")?;
        state.generation = next_generation(state.generation)?;
        state.lifecycle = EngineLifecycle::Starting;
        self.refresh_capabilities_while_state_locked(EngineLifecycle::Starting)
    }

    /// 只有在提供商独立公开后才能完成启动 经过验证的最终负责人。 回归的临时进口或 冲突将引擎移动到`StartFailed`；提供商适配器必须 然后在创建新引擎之前销毁其失败的实例。
    /// Complete startup only after the provider exposes an independently
    /// verified finalized head. A provisional import that regresses or
    /// conflicts moves the Engine to `StartFailed`; the provider adapter must
    /// then destroy its failed instance before a new Engine is created.
    pub fn complete_provider_start(&self) -> EngineFuture<'_, FinalizedBlockRef> {
        let generation = self
            .state
            .lock()
            .map_err(|_| EngineError::StatePoisoned)
            .and_then(|state| {
                if state.lifecycle == EngineLifecycle::Starting {
                    Ok(state.generation)
                } else {
                    Err(lifecycle_error("provider is not starting"))
                }
            });
        Box::pin(async move {
            let generation = generation?;
            let identity = match self.chain_client()?.identity().await {
                Ok(identity) => identity,
                Err(error) => {
                    self.fail_start_if_current(generation)?;
                    return Err(EngineError::from(error));
                }
            };
            if identity != *StateImportPolicy::new(self.network()?.identity.clone(), None).identity() {
                self.fail_start_if_current(generation)?;
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "provider identity changed away from CitizenChain during startup".to_owned(),
                ));
            }
            let finalized = match self.chain_client()?.get_finalized_head().await {
                Ok(finalized) => finalized,
                Err(error) => {
                    self.fail_start_if_current(generation)?;
                    return Err(EngineError::from(error));
                }
            };
            let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if state.lifecycle != EngineLifecycle::Starting || state.generation != generation {
                return Err(lifecycle_error(
                    "provider startup completed after its lifecycle generation ended",
                ));
            }
            if let Some(imported) = state.provisional_import {
                if let Err(rejection) = validate_import_startup(imported, finalized) {
                    state.lifecycle = EngineLifecycle::StartFailed;
                    state.generation = next_generation(state.generation)?;
                    self.refresh_capabilities_while_state_locked(EngineLifecycle::StartFailed)?;
                    return Err(state_rejection_error(rejection));
                }
            }
            state.lifecycle = EngineLifecycle::Running;
            state.provisional_import = None;
            state.verified_finalized = Some(finalized);
            self.refresh_capabilities_while_state_locked(EngineLifecycle::Running)?;
            Ok(finalized)
        })
    }

    /// 在不允许同一引擎的情况下记录提供商启动失败 恢复到可进口状态。
    /// Record a provider startup failure without allowing the same Engine to
    /// return to the importable state.
    pub fn mark_provider_start_failed(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Starting {
            return Err(lifecycle_error("only a starting provider can fail startup"));
        }
        require_no_inflight_history_operations(&state, "provider start failure")?;
        state.lifecycle = EngineLifecycle::StartFailed;
        state.generation = next_generation(state.generation)?;
        #[cfg(feature = "chain")]
        self.prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .clear();
        #[cfg(feature = "chain")]
        self.transaction_executions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .clear();
        self.refresh_capabilities_while_state_locked(EngineLifecycle::StartFailed)
    }

    pub fn mark_provider_stopped(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running || state.export_in_progress {
            return Err(lifecycle_error("only an idle running provider can stop"));
        }
        require_no_inflight_history_operations(&state, "provider stop")?;
        state.lifecycle = EngineLifecycle::Stopped;
        state.generation = next_generation(state.generation)?;
        state.export_in_progress = false;
        #[cfg(feature = "chain")]
        self.prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .clear();
        #[cfg(feature = "chain")]
        self.transaction_executions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .clear();
        self.refresh_capabilities_while_state_locked(EngineLifecycle::Stopped)
    }

    pub fn dispose(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle == EngineLifecycle::Disposed {
            return Ok(());
        }
        if state.private_key_views != 0 {
            return Err(EngineError::contract(
                ContractErrorCode::Conflict,
                "安全查看尚未完成清理",
            ));
        }
        require_no_inflight_history_operations(&state, "engine dispose")?;
        state.lifecycle = EngineLifecycle::Disposed;
        self.catalog_closed
            .store(true, std::sync::atomic::Ordering::Release);
        state.generation = next_generation(state.generation)?;
        state.export_in_progress = false;
        #[cfg(feature = "chain")]
        self.prepared_transactions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .clear();
        #[cfg(feature = "chain")]
        self.transaction_executions
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .clear();
        self.refresh_capabilities_while_state_locked(EngineLifecycle::Disposed)
    }

    /// 在一个精确的块上加载上下文，并拒绝提供商跨块数据。 / Load a context at one exact block and reject provider cross-block data.
    pub fn runtime_context_at(&self, block: VerifiedBlockRef) -> EngineFuture<'_, RuntimeContext> {
        Box::pin(async move {
            self.require_capabilities(&[CapabilityName::ChainRead])?;
            let request = self
                .runtime_contexts
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?
                .begin(block)?;

            // 内存 cache 能承载完整 Core 合同允许的 metadata，也是超过宿主持久记录容量时 / Memory cache can carry the metadata allowed by the complete Core contract, and when it exceeds the persistent record capacity of the host
            // 的唯一缓存层。不能为了持久 cache 的性能上限降低链读取能力。 / The unique cache layer. The chain reading ability cannot be reduced for the performance limit of persistent cache.
            let memory_cached = {
                let contexts = self
                    .runtime_contexts
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?;
                contexts.get(block).cloned()
            };
            if let Some(cached) = memory_cached {
                return self
                    .runtime_contexts
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?
                    .complete(request, cached);
            }

            if let Some(store) = self.runtime_cache() {
                let cached = store.load(block.hash()).await.map_err(EngineError::from)?;
                // 持久 cache 是可重建的性能层。宿主若返回超出其合同容量的旧/异常记录， / Persistent cache is a rebuildable performance layer. If the host returns an old/abnormal record that exceeds its contract capacity,
                // 不让它阻塞 provider 读取，也不在这里执行迁移或兼容逻辑。 / Don't let it block provider reading, and don't perform migration or compatibility logic here.
                if let Some(cached) = cached.filter(|context| {
                    context.metadata().len() <= MAX_PERSISTED_RUNTIME_METADATA_BYTES
                }) {
                    return self
                        .runtime_contexts
                        .lock()
                        .map_err(|_| EngineError::StatePoisoned)?
                        .complete(request, cached);
                }
            }

            let context = self
                .chain_client()?
                .get_runtime_context_at(block)
                .await
                .map_err(EngineError::from)?;
            let context = self
                .runtime_contexts
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?
                .complete(request, context)?;
            if context.metadata().len() <= MAX_PERSISTED_RUNTIME_METADATA_BYTES {
                if let Some(store) = self.runtime_cache() {
                    store
                        .store(context.clone())
                        .await
                        .map_err(EngineError::from)?;
                }
            }
            Ok(context)
        })
    }

    /// 收集 provider 解析出的准确最终块证据，并返回失败即拒绝的执行结论。
    /// Gather evidence for an exact provider-resolved finalized block and return a fail-closed
    /// execution conclusion.
    ///
    /// `VerifiedBlockRef`是可序列化的主机输入，而不是不可证明的证明令牌。 所以 此边界要求`VerifiedChainClient`将提供的哈希/高度解析到其 在读取运行时/正文/事件之前，最终确定了规范链。 呼叫者提供的最终点 永远无法制造`Success`或`Failed`，而历史上的最终追赶仍然存在 头部前进后可用。
    /// `VerifiedBlockRef` is serializable host input, not an unforgeable proof token. Therefore
    /// this boundary asks `VerifiedChainClient` to resolve the supplied hash/height onto its
    /// finalized canonical chain before reading Runtime/body/events. A caller-provided finality bit
    /// can never manufacture `Success` or `Failed`, while historical finalized catch-up remains
    /// available after the head advances.
    #[cfg(feature = "chain")]
    pub fn verify_transaction_at(
        &self,
        block: VerifiedBlockRef,
        signed_extrinsic: SignedExtrinsic,
        submitted_hash: Hash32,
    ) -> EngineFuture<'_, ExecutionConclusion> {
        Box::pin(async move {
            if self
                .require_capabilities(&[
                    CapabilityName::ChainRead,
                    CapabilityName::TransactionVerify,
                ])
                .is_err()
            {
                return Ok(unverified(block, None, UnverifiedReason::ProviderFailure));
            }
            if !block.is_finalized() {
                return Ok(unverified(
                    block,
                    None,
                    UnverifiedReason::TargetBlockUnavailable,
                ));
            }
            let provider_finalized = match self
                .chain_client()?
                .resolve_finalized_block(block.hash(), block.number())
                .await
            {
                Ok(finalized) => finalized,
                Err(error)
                    if matches!(
                        error.code(),
                        ContractErrorCode::Network
                            | ContractErrorCode::Timeout
                            | ContractErrorCode::Unavailable
                            | ContractErrorCode::NotReady
                            | ContractErrorCode::Internal
                    ) =>
                {
                    return Ok(unverified(block, None, UnverifiedReason::ProviderFailure));
                }
                Err(_) => {
                    return Ok(unverified(
                        block,
                        None,
                        UnverifiedReason::TargetBlockUnavailable,
                    ));
                }
            };
            if block != provider_finalized.verified() {
                return Ok(unverified(
                    block,
                    None,
                    UnverifiedReason::TargetBlockUnavailable,
                ));
            }
            // 持久 RuntimeCacheStore 是性能层，不是 provider-issued 证明。执行结论 / The persistent RuntimeCacheStore is a performance layer, not a provider-issued proof. Executive conclusion
            // 会按 metadata 解释真实 System.Events，因此安全关键核验必须直接取得 / The real System.Events will be interpreted according to metadata, so the security key verification must be obtained directly.
            // 轻节点对该 finalized 块返回的 context；不允许持久 cache 重映射 / The context returned by the light node to the finalized block; persistent cache remapping is not allowed
            // Success/Failed 语义。 / Success/Failed semantics.
            let runtime_context = match self
                .chain_client()?
                .get_finalized_runtime_context_at(provider_finalized)
                .await
            {
                Ok(context) if context.block() == provider_finalized.verified() => context,
                Ok(_) | Err(_) => {
                    return Ok(unverified(
                        block,
                        None,
                        UnverifiedReason::RuntimeContextUnavailable,
                    ));
                }
            };
            let block_extrinsics = match self
                .chain_client()?
                .get_finalized_block_extrinsics_at(provider_finalized)
                .await
            {
                Ok(extrinsics) => extrinsics,
                Err(_) => {
                    return Ok(unverified(
                        block,
                        None,
                        UnverifiedReason::BlockBodyUnavailable,
                    ));
                }
            };
            let system_events = self
                .chain_client()?
                .get_finalized_storage_at(provider_finalized, SYSTEM_EVENTS_STORAGE_KEY.to_vec())
                .await
                .ok()
                .flatten();
            Ok(verify_transaction_outcome(TransactionEvidence {
                block,
                runtime_context: &runtime_context,
                signed_extrinsic: &signed_extrinsic,
                submitted_hash,
                block_extrinsics: &block_extrinsics,
                system_events: system_events.as_deref(),
            }))
        })
    }

    /// 在提供商看到数据库字节之前验证所有导入门，然后 要求其收据来保留确切的最终锚点。
    /// Validate all import gates before the provider sees database bytes, then
    /// require its receipt to preserve the exact finalized anchor.
    pub fn import_state(
        &self,
        imported: ExportedChainState,
    ) -> EngineFuture<'_, StateImportReceipt> {
        let preparation = self.prepare_state_import(&imported);
        Box::pin(async move {
            let (reservation, provisional_finalized) = preparation?;
            let store = Arc::clone(self.chain_database().ok_or_else(|| {
                EngineError::CapabilityUnavailable(
                    "chain database store is required for state import".to_owned(),
                )
            })?);
            let stored = store.load().await.map_err(EngineError::from)?;
            self.complete_state_import(imported, reservation, provisional_finalized, store, stored)
                .await
        })
    }

    /// 启动前恢复公开轻节点快照；异链快照仅以精确 revision CAS 作废后重新同步。
    /// 同链快照沿用显式导入的验证、收据及单向失败规则；不触及钱包或历史数据。
    /// Restore the public light-client snapshot before startup. Invalidate a
    /// foreign-chain snapshot with an exact revision CAS and synchronize anew.
    /// Matching snapshots retain explicit-import validation and failure rules.
    pub fn restore_state_from_store(&self) -> EngineFuture<'_, Option<StateImportReceipt>> {
        Box::pin(async move {
            let store = Arc::clone(self.chain_database().ok_or_else(|| {
                EngineError::CapabilityUnavailable(
                    "chain database store is required for state restore".to_owned(),
                )
            })?);
            let stored = store.load().await.map_err(EngineError::from)?;
            let Some(imported) = stored.state().cloned() else {
                // 针对启动/导入将空结果线性化。 返回 当另一个生命周期过渡已经获胜时，没有 在提供商启动之前错误地声称恢复已完成。
                // Linearize the empty result against startup/import. Returning
                // None while another lifecycle transition already won would
                // falsely claim restore completed before provider startup.
                let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                if state.lifecycle != EngineLifecycle::Created || state.export_in_progress {
                    return Err(lifecycle_error(
                        "empty state restore requires a never-started Engine",
                    ));
                }
                return Ok(None);
            };
            if imported.identity() != &self.network()?.identity {
                let mut reservation = {
                    let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                    if state.lifecycle != EngineLifecycle::Created
                        || state.export_in_progress
                        || state.provisional_import.is_some()
                    {
                        return Err(lifecycle_error(
                            "foreign state reset requires a never-imported, never-started Engine",
                        ));
                    }
                    require_no_inflight_history_operations(&state, "foreign state reset")?;
                    state.generation = next_generation(state.generation)?;
                    state.lifecycle = EngineLifecycle::ImportingState;
                    StateImportReservation::new(Arc::clone(&self.state), state.generation)
                };
                let expected = next_chain_database_snapshot(&stored, None)?;
                persist_chain_database_exact(&store, stored.revision(), expected).await?;
                reservation.commit(None)?;
                return Ok(None);
            }
            let (reservation, provisional_finalized) = self.prepare_state_import(&imported)?;
            self.complete_state_import(imported, reservation, provisional_finalized, store, stored)
                .await
                .map(Some)
        })
    }

    async fn complete_state_import(
        &self,
        imported: ExportedChainState,
        mut reservation: StateImportReservation,
        provisional_finalized: Option<FinalizedBlockRef>,
        store: Arc<dyn ChainDatabaseStore>,
        stored: ChainDatabaseSnapshot,
    ) -> Result<StateImportReceipt, EngineError> {
        let stored_finalized = validate_persisted_chain_state(&self.network()?.identity,&stored)?;
        let current_finalized = merge_finalized_anchors(provisional_finalized, stored_finalized)?;
        let policy = StateImportPolicy::new(self.network()?.identity.clone(), current_finalized);
        validate_state_import(&policy, EngineLifecycle::Created, &imported)
            .map_err(state_rejection_error)?;
        let provider_identity = self
            .chain_client()?
            .identity()
            .await
            .map_err(EngineError::from)?;
        if &provider_identity != policy.identity() {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "provider identity does not match CitizenChain".to_owned(),
            ));
        }
        // 在不可逆的提供商导入之前证明修订能力。 / Prove revision capacity before the irreversible provider import.
        let expected_persisted = next_chain_database_snapshot(&stored, Some(imported.clone()))?;
        let expected = imported.finalized();
        reservation.mark_provider_invoked()?;
        let receipt = self
            .chain_client()?
            .import_state(imported)
            .await
            .map_err(EngineError::from)?;
        if receipt.finalized() != expected {
            return Err(EngineError::BlockContextMismatch(
                "state import receipt changed the finalized anchor".to_owned(),
            ));
        }
        // 即使加载状态等于候选者，CAS也证明没有其他 在提供商导入飞行时，流程更改了该修订版。
        // Even when the loaded state equals the candidate, CAS proves no other
        // process changed that revision while provider import was in flight.
        persist_chain_database_exact(&store, stored.revision(), expected_persisted).await?;
        reservation.commit(Some(expected))?;
        Ok(receipt)
    }

    /// 仅从一个稳定运行代次导出，且 provider 已验证的最终块头在序列化前后必须保持不变。
    /// Export only from one stable running generation and require the
    /// provider's verified finalized head to remain unchanged across
    /// serialization.
    pub fn export_state(&self) -> EngineFuture<'_, ExportedChainState> {
        self.export_state_inner(false, true)
    }

    /// 导出一个稳定 provider 快照，在释放 Engine 代次之前，将其原子持久化到已配置的类型化链数据库。
    /// Export one stable provider snapshot and atomically persist it to the
    /// configured typed chain database before releasing the Engine generation.
    pub fn export_and_persist_state(&self) -> EngineFuture<'_, ExportedChainState> {
        self.export_state_inner(true, true)
    }

    /// 停止时允许已验证的 finalized 锚点进入同一持久化验真流程；同步未 usable / When stopping, the verified finalized anchor point is allowed to enter the same persistent authentication process; synchronization is not usable
    /// 不等于允许跳过身份、前后 finalized 一致性或存储 CAS。 / It does not mean that it is allowed to skip identity, finalized consistency before and after, or storage CAS.
    pub fn persist_state_before_stop(&self) -> EngineFuture<'_, ExportedChainState> {
        self.export_state_inner(true, false)
    }

    fn export_state_inner(
        &self,
        persist: bool,
        require_readiness: bool,
    ) -> EngineFuture<'_, ExportedChainState> {
        let reservation = self.prepare_state_export();
        let store = if persist {
            self.chain_database().map(Arc::clone)
        } else {
            None
        };
        Box::pin(async move {
            let mut reservation = reservation?;
            if require_readiness {
                self.require_capabilities(&[CapabilityName::ChainRead])?;
            } else if reservation.verified_finalized.is_none() {
                return Err(EngineError::CapabilityUnavailable(
                    "stop persistence requires a verified finalized anchor".to_owned(),
                ));
            }
            let stored = if persist {
                let store = store.as_ref().ok_or_else(|| {
                    EngineError::CapabilityUnavailable(
                        "chain database store is required for persistent state export".to_owned(),
                    )
                })?;
                let snapshot = store.load().await.map_err(EngineError::from)?;
                // 在询问提供商之前，拒绝损坏的持久信封 序列化另一个数据库。
                // Reject corrupt persisted envelopes before asking the provider
                // to serialize another database.
                let _ = validate_persisted_chain_state(&self.network()?.identity,&snapshot)?;
                Some(snapshot)
            } else {
                None
            };
            let before = self
                .chain_client()?
                .get_finalized_head()
                .await
                .map_err(EngineError::from)?;
            let provider_identity = self
                .chain_client()?
                .identity()
                .await
                .map_err(EngineError::from)?;
            if provider_identity != *StateImportPolicy::new(self.network()?.identity.clone(), None).identity() {
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "provider identity changed away from CitizenChain during export".to_owned(),
                ));
            }
            if let Some(current) = reservation.verified_finalized {
                validate_import_startup(current, before).map_err(state_rejection_error)?;
            }
            if let Some(stored_finalized) = stored
                .as_ref()
                .and_then(|snapshot| snapshot.state().map(ExportedChainState::finalized))
            {
                validate_import_startup(stored_finalized, before).map_err(state_rejection_error)?;
            }
            let exported = self
                .chain_client()?
                .export_state()
                .await
                .map_err(EngineError::from)?;
            let after = self
                .chain_client()?
                .get_finalized_head()
                .await
                .map_err(EngineError::from)?;
            let policy = StateImportPolicy::new(self.network()?.identity.clone(), Some(before));
            validate_state_export(&policy, EngineLifecycle::Running, before, &exported, after)
                .map_err(state_rejection_error)?;
            if let Some(stored) = stored {
                let store = store.as_ref().ok_or_else(|| {
                    EngineError::CapabilityUnavailable(
                        "chain database store disappeared during persistent export".to_owned(),
                    )
                })?;
                let expected_persisted = next_chain_database_snapshot(&stored, Some(exported.clone()))?;
                persist_chain_database_exact(store, stored.revision(), expected_persisted).await?;
            }
            reservation.commit(after)?;
            Ok(exported)
        })
    }

    fn prepare_state_import(
        &self,
        imported: &ExportedChainState,
    ) -> Result<(StateImportReservation, Option<FinalizedBlockRef>), EngineError> {
        if self.chain_database().is_none() {
            return Err(EngineError::CapabilityUnavailable(
                "chain database store is required for state import".to_owned(),
            ));
        }
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        let policy = StateImportPolicy::new(self.network()?.identity.clone(), state.provisional_import);
        validate_state_import(&policy, state.lifecycle, imported).map_err(state_rejection_error)?;
        require_no_inflight_history_operations(&state, "state import")?;
        state.generation = next_generation(state.generation)?;
        state.lifecycle = EngineLifecycle::ImportingState;
        Ok((
            StateImportReservation::new(Arc::clone(&self.state), state.generation),
            state.provisional_import,
        ))
    }

    fn prepare_state_export(&self) -> Result<StateExportReservation, EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running || state.export_in_progress {
            return Err(lifecycle_error(
                "state export requires one idle running Engine generation",
            ));
        }
        state.export_in_progress = true;
        Ok(StateExportReservation::new(
            Arc::clone(&self.state),
            state.generation,
            state.verified_finalized,
        ))
    }

    fn fail_start_if_current(&self, generation: u64) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        let mut changed = false;
        if state.lifecycle == EngineLifecycle::Starting && state.generation == generation {
            require_no_inflight_history_operations(&state, "provider start failure")?;
            state.lifecycle = EngineLifecycle::StartFailed;
            state.generation = next_generation(state.generation)?;
            changed = true;
        }
        if changed {
            self.refresh_capabilities_while_state_locked(EngineLifecycle::StartFailed)?;
        }
        Ok(())
    }

    fn wallet_service(&self) -> Result<WalletService, EngineError> {
        let vault = self
            .secret_vault()
            .cloned()
            .ok_or_else(|| component_missing("secret_vault"))?;
        let profiles = self
            .wallet_profiles()
            .cloned()
            .ok_or_else(|| component_missing("wallet_profile_store"))?;
        let encrypted_secrets = self
            .encrypted_secrets()
            .cloned()
            .ok_or_else(|| component_missing("encrypted_secret_blob_store"))?;
        Ok(WalletService::new(
            Arc::clone(self.network()?),
            vault,
            profiles,
            encrypted_secrets,
            Arc::new(SystemWalletEntropy),
            Arc::new(SystemWalletClock),
        ).with_scope(self.scope.clone()))
    }

    /// 目录读取只核对不可变模块及本实例销毁门；真实仓储错误由load原样返回。 / The directory reading only checks the immutable module and the destruction door of this instance; the real warehousing error is returned by load as it is.
    /// 不刷新能力、不探测金库或历史、不读取provider及其运行状态。 / Do not refresh capabilities, probe the vault or history, or read the provider or its runtime state.
    fn local_wallet_read_service(&self) -> Result<WalletService, EngineError> {
        if !cfg!(feature = "wallet") || !self.modules.contains(Modules::WALLET) {
            return Err(EngineError::contract(
                ContractErrorCode::Unsupported,
                "wallet module is not selected",
            ));
        }
        if self
            .catalog_closed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(EngineError::contract(
                ContractErrorCode::InvalidState,
                "wallet catalog is closed",
            ));
        }
        self.wallet_service()
    }

    fn local_wallet_service(
        &self,
        required: &[CapabilityName],
    ) -> Result<WalletService, EngineError> {
        self.require_local_capabilities(required)?;
        self.wallet_service()
    }

    #[cfg(feature = "chain")]
    fn history_service(&self) -> Result<TransactionHistoryService, EngineError> {
        let store = self
            .transaction_history()
            .cloned()
            .ok_or_else(|| component_missing("transaction_history_store"))?;
        Ok(TransactionHistoryService::new(
            store,
            Arc::new(SystemWalletClock),
        ))
    }

    #[cfg(feature = "chain")]
    fn prepare_finalized_history_runtime(
        &self,
        required: &[CapabilityName],
    ) -> Result<(FinalizedHistoryRuntime, EngineHistoryOperationLease), EngineError> {
        self.require_capabilities(required)?;
        // 先解析全部组件，避免租约计数增加后因缺少 store 提前返回而泄漏。 / Parse all components first to avoid leakage due to the lack of store early return after the lease count increases.
        let runtime =
            FinalizedHistoryRuntime::new(Arc::clone(self.chain_client()?), self.history_service()?);
        let (generation, cancellation) = {
            let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if state.lifecycle != EngineLifecycle::Running || state.history_paused {
                return Err(lifecycle_error(
                    "finalized history requires a running Engine generation",
                ));
            }
            state.inflight_history_operations = state
                .inflight_history_operations
                .checked_add(1)
                .ok_or_else(|| lifecycle_error("finalized history operation count overflowed"))?;
            (state.generation, Arc::clone(&state.history_cancel))
        };
        Ok((
            runtime,
            EngineHistoryOperationLease {
                state: Arc::clone(&self.state),
                generation,
                cancellation,
            },
        ))
    }

    /// 只用于同步状态和后台监控接纳，不授予读取链业务数据或发交易的权限。 / It is only used for synchronization status and background monitoring acceptance, and the permission to read chain business data or issue transactions is not granted.
    /// 未同步属于正常运行阶段；未启用、缺组件或宿主不可用仍然失败关闭。 / Non-synchronization belongs to the normal operation stage; if it is not enabled, missing components or the host is not available, it still fails to shut down.
    fn require_running_capability_admission(
        &self,
        required: &[CapabilityName],
    ) -> Result<(), EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running {
            return Err(EngineError::CapabilityUnavailable(
                "engine_not_running".to_owned(),
            ));
        }
        let capabilities = self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        let probes = capabilities.base_probes.as_ref().ok_or_else(|| {
            EngineError::CapabilityUnavailable(
                "capability state has not been established".to_owned(),
            )
        })?;
        for name in required {
            // 原始事实已经过唯一组件/模块过滤；只豁免正常同步等待，缺组件、存储或授权 / The original fact has been filtered by the unique component/module; only exempt from normal synchronous waiting, missing components, storage or authorization
            // 未就绪不能借此放行。依赖链未就绪也不能反过来禁止启动观察它的监控。 / If you are not ready, you can't take this opportunity to release it. If the dependency chain is not ready, it cannot be forbidden to start monitoring to observe it.
            if !probes
                .iter()
                .find(|probe| probe.name == *name)
                .is_some_and(|probe| {
                    probe.supported
                        && probe.available
                        && probe.enabled
                        && (probe.runtime_ready
                            || probe.not_ready_reason == Some(CapabilityReason::ChainUnsynced))
                })
            {
                return Err(EngineError::CapabilityUnavailable(format!(
                    "{} is unavailable",
                    name.as_str()
                )));
            }
        }
        Ok(())
    }

    fn require_capabilities(&self, required: &[CapabilityName]) -> Result<(), EngineError> {
        self.require_capability_snapshot(required, true)
    }

    fn require_local_capabilities(&self, required: &[CapabilityName]) -> Result<(), EngineError> {
        self.require_capability_snapshot(required, false)
    }

    fn require_capability_snapshot(
        &self,
        required: &[CapabilityName],
        require_running: bool,
    ) -> Result<(), EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if require_running && state.lifecycle != EngineLifecycle::Running {
            return Err(EngineError::CapabilityUnavailable(
                "engine_not_running".to_owned(),
            ));
        }
        let capabilities = self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        let Some(snapshot) = capabilities.tracker.current() else {
            return Err(EngineError::CapabilityUnavailable(
                "capability state has not been established".to_owned(),
            ));
        };
        for name in required {
            if !snapshot
                .status(*name)
                .is_some_and(|status| status.is_ready())
            {
                return Err(EngineError::CapabilityUnavailable(format!(
                    "{} is not ready",
                    name.as_str()
                )));
            }
        }
        Ok(())
    }

    /// 调用方仍持有 Engine 状态锁时，刷新由生命周期导出的快照。每条双锁路径都采用 state -> capabilities 顺序。
    /// Refresh a lifecycle-derived snapshot while the caller still owns the
    /// Engine state lock. Every dual-lock path uses state -> capabilities.
    fn refresh_capabilities_while_state_locked(
        &self,
        lifecycle: EngineLifecycle,
    ) -> Result<(), EngineError> {
        let mut capabilities = self
            .capabilities
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        let Some(base_probes) = capabilities.base_probes.clone() else {
            return Ok(());
        };
        let _ = capabilities
            .tracker
            .update(probes_for_lifecycle(base_probes, lifecycle))?;
        Ok(())
    }
}

struct EnginePrivateKeyViewLease {
    state: Arc<Mutex<EngineState>>,
    generation: u64,
}

#[cfg(all(feature = "qr", feature = "chain"))]
struct EngineQrOperationLease {
    state: Arc<Mutex<EngineState>>,
    generation: u64,
}

#[cfg(all(feature = "qr", feature = "chain"))]
impl EngineQrOperationLease {
    fn ensure_current(&self) -> Result<(), EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running || state.generation != self.generation {
            return Err(lifecycle_error("二维码操作越过已验证链代际"));
        }
        Ok(())
    }
}

#[cfg(all(feature = "qr", feature = "chain"))]
impl Drop for EngineQrOperationLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            state.qr_operations = state.qr_operations.saturating_sub(1);
        }
    }
}

impl Drop for EnginePrivateKeyViewLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            state.private_key_views = state.private_key_views.saturating_sub(1);
        }
    }
}

#[derive(Default)]
struct InternalPrivateKeyViewState {
    bound: Option<Arc<WalletPrivateKeyView>>,
    confirmed: bool,
    revoked: bool,
    ui_finished: bool,
    working: bool,
    displayed: bool,
    notified: bool,
    notifying: bool,
    completed: bool,
    outcome: Option<Result<(), EngineError>>,
}

/// SDK 内部跨 crate 控制对象。只能由受控平台桥接持有，不是普通钱包秘密 getter。 / SDK internal cross-crate control object. It can only be bridged and held by the controlled platform, not an ordinary wallet secret getter.
#[doc(hidden)]
pub struct InternalPrivateKeyView {
    service: WalletService,
    account_id: AccountId32,
    lease: Mutex<Option<EnginePrivateKeyViewLease>>,
    state: Mutex<InternalPrivateKeyViewState>,
}

impl InternalPrivateKeyView {
    /// 只预留短阶段作业；空闲 UI 不占用工作线程。 / Only short-stage work is reserved; the idle UI does not occupy the work thread.
    pub fn reserve_work(&self) -> Result<bool, EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.completed
            || state.working
            || state.revoked
            || state.outcome.is_some()
            || (state.bound.is_some() && !state.confirmed)
        {
            return Ok(false);
        }
        state.working = true;
        Ok(true)
    }

    pub fn confirm(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.completed || state.revoked || state.confirmed || state.outcome.is_some() {
            return Err(EngineError::contract(
                ContractErrorCode::Conflict,
                "查看已确认、撤销或结束",
            ));
        }
        state.confirmed = true;
        Ok(())
    }

    pub fn cancel(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.completed {
            return Err(lifecycle_error("查看已结束"));
        }
        state.revoked = true;
        if state.outcome.as_ref().is_none_or(Result::is_ok) {
            state.outcome = Some(Err(private_key_view_cancelled()));
        }
        Ok(())
    }

    pub fn finish(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.completed {
            return Err(lifecycle_error("查看已结束"));
        }
        state.ui_finished = true;
        state.revoked = true;
        if state.outcome.is_none() {
            state.outcome = Some(if state.displayed {
                Ok(())
            } else {
                Err(private_key_view_cancelled())
            });
        }
        Ok(())
    }

    pub fn fail(&self, error: EngineError) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        state.revoked = true;
        if state.outcome.is_none() {
            state.outcome = Some(Err(error));
        }
        Ok(())
    }

    /// prepare 成功保持静默；确认到达后才进入认证，认证 future 不参与 drop 式取消。 / Prepare successfully remains silent; only enter the authentication after confirming the arrival, and the authentication future does not participate in the drop cancellation.
    pub async fn run_work(
        &self,
        display: impl FnOnce(&[u8]) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let needs_prepare = {
            let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if !state.working || state.completed {
                return Err(lifecycle_error("查看没有已登记作业"));
            }
            if state.revoked {
                return Ok(());
            }
            state.bound.is_none()
        };
        if needs_prepare {
            let bound = self
                .service
                .prepare_private_key_view(self.account_id)
                .await?;
            self.state
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?
                .bound = Some(bound);
        }
        let bound = {
            let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if state.revoked || !state.confirmed {
                return Ok(());
            }
            state
                .bound
                .clone()
                .ok_or_else(|| lifecycle_error("查看账户未绑定"))?
        };
        let outcome = self
            .service
            .reveal_private_key_view(
                &bound,
                || {
                    let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                    if state.revoked || state.completed {
                        Err(private_key_view_cancelled())
                    } else {
                        Ok(())
                    }
                },
                |bytes| {
                    // 同一 Core 门串行化 display 与 cancel/finish；display 合同禁止反调 SDK 或等 UI。 / The same Core gate serializes display and cancel/finish; the display contract prohibits inverting SDK or UI.
                    let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                    if state.revoked || state.completed {
                        return Err(private_key_view_cancelled());
                    }
                    let lease = self.lease.lock().map_err(|_| EngineError::StatePoisoned)?;
                    let lease = lease
                        .as_ref()
                        .ok_or_else(|| lifecycle_error("查看租约已释放"))?;
                    let engine = lease.state.lock().map_err(|_| EngineError::StatePoisoned)?;
                    if engine.lifecycle == EngineLifecycle::Disposed
                        || engine.generation != lease.generation
                    {
                        return Err(lifecycle_error("查看实例代际已改变"));
                    }
                    drop(engine);
                    display(bytes)?;
                    state.displayed = true;
                    Ok(())
                },
            )
            .await;
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.outcome.is_none() {
            state.outcome = Some(outcome);
        }
        Ok(())
    }

    pub fn release_work(&self) -> Result<(), EngineError> {
        self.state
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .working = false;
        Ok(())
    }

    /// 唯一无秘密阶段通知；回调自身也计入排空，允许 settled 内安全调用 finish。 / The sole secret-free phase notification; the callback itself counts toward draining so finish can safely be called within settled.
    pub fn take_notification(&self) -> Result<Option<Result<(), EngineError>>, EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.notified {
            return Ok(None);
        }
        let Some(outcome) = state.outcome.clone() else {
            return Ok(None);
        };
        state.notified = true;
        state.notifying = true;
        Ok(Some(outcome))
    }

    pub fn finish_notification(&self) -> Result<(), EngineError> {
        self.state
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .notifying = false;
        Ok(())
    }

    pub fn take_completion(&self) -> Result<Option<Result<(), EngineError>>, EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.completed
            || !state.ui_finished
            || state.working
            || state.notifying
            || !state.notified
        {
            return Ok(None);
        }
        state.completed = true;
        state.bound.take();
        self.lease
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .take();
        Ok(Some(
            state
                .outcome
                .clone()
                .unwrap_or_else(|| Err(private_key_view_cancelled())),
        ))
    }
}

fn private_key_view_cancelled() -> EngineError {
    EngineError::Cancelled
}

impl CitizenEngine {
    /// 启动SDK自有钱包监控；没有钱包或尚未同步都是合法初始状态。 / Start SDK's own wallet monitoring; no wallet or not yet synchronized is the legal initial state.
    /// 后台具体读取仍复核完整就绪条件，不能因监控启动过早而停掉正在同步的节点。 / The background specific reading still reviews the complete readiness conditions, and the nodes being synchronized cannot be stopped due to premature monitoring start.
    pub fn start_chain_monitor(&self) -> EngineFuture<'_, ()> {
        Box::pin(async move {
            self.require_running_capability_admission(&[
                CapabilityName::ChainRead,
                CapabilityName::History,
            ])?;
            let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if state.lifecycle != EngineLifecycle::Running || state.history_paused {
                return Err(lifecycle_error(
                    "chain monitor requires a running, unpaused Engine",
                ));
            }
            let mut monitor = self
                .chain_monitor
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?;
            if !monitor.running {
                monitor.execution_positions.clear();
                monitor.rebroadcasted_executions.clear();
            }
            monitor.running = true;
            Ok(())
        })
    }

    /// 先使旧账户代际不可继续发起读取/CAS；真正的持久化排空由 drain 完成。 / First prevent the old account generation from starting further reads/CAS; drain performs actual persistent-operation draining.
    pub fn stop_chain_monitor(&self) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        state.history_paused = true;
        state.history_cancel.cancel();
        // 独立 stop 不得被先前正在执行的钱包变更恢复；更换 token 防止迟到恢复。 / Independent stop must not be restored by the previously executed wallet change; replace the token to prevent late recovery.
        state.history_cancel = Arc::new(crate::engine::MonitorCancellation::default());
        state.history_cancel.cancel();
        let mut monitor = self
            .chain_monitor
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        monitor.running = false;
        monitor.execution_positions.clear();
        monitor.rebroadcasted_executions.clear();
        Ok(())
    }

    pub fn drain_chain_monitor(&self) -> EngineFuture<'_, ()> {
        Box::pin(std::future::poll_fn(|cx| {
            let mut state = match self.state.lock() {
                Ok(state) => state,
                Err(_) => return std::task::Poll::Ready(Err(EngineError::StatePoisoned)),
            };
            if state.inflight_history_operations == 0 {
                return std::task::Poll::Ready(Ok(()));
            }
            if !state
                .history_drain_waiters
                .iter()
                .any(|w| w.will_wake(cx.waker()))
            {
                state.history_drain_waiters.push(cx.waker().clone());
            }
            std::task::Poll::Pending
        }))
    }

    async fn with_wallet_monitor_paused<T>(
        &self,
        mutation: impl Future<Output = Result<T, EngineError>>,
    ) -> Result<T, EngineError> {
        if !self.modules.contains(Modules::CHAIN | Modules::HISTORY)
            || self.chain_client.is_none()
            || self.transaction_history.is_none()
        {
            return mutation.await;
        }
        self.with_wallet_history_paused(mutation).await
    }

    /// 单一历史协调入口：模块筛选与状态所有权分开，停止不再冒充钱包变更占用。 / Single historical coordination entrance: module screening is separated from state ownership, and stop pretending to be wallet change occupation.
    async fn with_wallet_history_paused<T>(
        &self,
        mutation: impl Future<Output = Result<T, EngineError>>,
    ) -> Result<T, EngineError> {
        let (generation, cancellation, was_paused) = {
            let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            if state.lifecycle == EngineLifecycle::Disposed {
                return Err(lifecycle_error("wallet mutation requires a live Engine"));
            }
            if state.wallet_mutation_in_progress {
                return Err(lifecycle_error("wallet mutation is already in progress"));
            }
            let was_paused = state.history_paused;
            state.wallet_mutation_in_progress = true;
            state.history_paused = true;
            state.history_cancel.cancel();
            (
                state.generation,
                Arc::clone(&state.history_cancel),
                was_paused,
            )
        };
        // 停止/启动失败只关闭链历史准入，不关闭本地钱包。两种状态都先排空旧读取； / Stop/start failure closes only chain-history admission, not the local wallet. Both states first drain old reads;
        // 已接纳的store/CAS仍等真实返回，不能用丢弃future或清暂停标志伪造取消。 / accepted store/CAS operations still await their actual return; discarding futures or clearing a pause flag must not fabricate cancellation.
        let result = match self.drain_chain_monitor().await {
            Ok(()) => mutation.await,
            Err(error) => Err(error),
        };
        {
            let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
            state.wallet_mutation_in_progress = false;
            // 只归还自己取得的临时暂停；停止、失败或并发stop换过的取消代次不复活。 / Only return the temporary suspension obtained by oneself; the cancellation of the stop, failure or concurrent stop replacement will not be revived.
            if !was_paused
                && state.generation == generation
                && Arc::ptr_eq(&state.history_cancel, &cancellation)
                && !matches!(
                    state.lifecycle,
                    EngineLifecycle::Stopped
                        | EngineLifecycle::Disposed
                        | EngineLifecycle::StartFailed
                )
            {
                state.history_paused = false;
                state.history_cancel =
                    Arc::new(crate::engine::MonitorCancellation::default());
            }
        }
        // 成功和失败都使旧集合失效；下次 tick 从真实 WalletProfileStore 重读，不猜测回滚结果。 / Success and failure both invalidate the old set; the next tick rereads the actual WalletProfileStore without guessing rollback outcomes.
        let mut monitor = self
            .chain_monitor
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        monitor.revision = None;
        result
    }

    /// 运行一个有界的通用执行对账批次。 / Runs one bounded generic execution reconciliation batch.
    #[cfg(feature = "chain")]
    pub fn poll_chain_monitor(&self) -> EngineFuture<'_, crate::engine::ChainMonitorUpdate> {
        Box::pin(async move {
            {
                let mut monitor = self
                    .chain_monitor
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?;
                if !monitor.running || monitor.polling {
                    return Err(lifecycle_error("chain monitor is stopped or busy"));
                }
                monitor.polling = true;
            }
            struct PollLease<'a>(&'a Mutex<crate::engine::ChainMonitorState>);
            impl Drop for PollLease<'_> {
                fn drop(&mut self) {
                    if let Ok(mut state) = self.0.lock() {
                        state.polling = false;
                    }
                }
            }
            let _poll = PollLease(&self.chain_monitor);
            let (runtime, guard) = self.prepare_finalized_history_runtime(&[
                CapabilityName::History,
                CapabilityName::ChainRead,
                CapabilityName::TransactionSubmit,
                CapabilityName::TransactionVerify,
            ])?;
            let (local, reconcilable) = self.history_service()?.open_batch(1).await?;
            guard.ensure_current()?;
            let has_reconcilable = !reconcilable.is_empty();
            let (mut positions, mut rebroadcasted, chain_revision, should_sync) = {
                let monitor = self
                    .chain_monitor
                    .lock()
                    .map_err(|_| EngineError::StatePoisoned)?;
                (
                    monitor.execution_positions.clone(),
                    monitor.rebroadcasted_executions.clone(),
                    monitor.chain_revision,
                    has_reconcilable
                        || monitor.revision.is_none()
                        || monitor.chain_revision != monitor.synced_chain_revision,
                )
            };
            let mut finalized_block = None;
            let history = if should_sync {
                finalized_block = Some(
                    crate::transaction::history::cancellable_chain(
                        self.chain_client()?.get_finalized_head(),
                        &guard,
                    )
                    .await??,
                );

                runtime
                    .reconcile_generic_execution_batch(&mut positions, &mut rebroadcasted, &guard)
                    .await?
            } else {
                local
            };
            guard.ensure_current()?;
            let pending_count = history.open_count();
            let mut monitor = self
                .chain_monitor
                .lock()
                .map_err(|_| EngineError::StatePoisoned)?;
            let history_changed = monitor.revision != Some(history.revision());
            monitor.revision = Some(history.revision());
            monitor.execution_positions = positions;
            monitor.rebroadcasted_executions = rebroadcasted;
            monitor.synced_chain_revision = chain_revision;
            monitor.needs_catchup = false;
            Ok(crate::engine::ChainMonitorUpdate {
                finalized_block,
                history_revision: history.revision(),
                history_changed,
                pending_count,
            })
        })
    }

    pub fn invalidate_chain_read_cache(&self) -> Result<(), EngineError> {
        let mut monitor = self
            .chain_monitor
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?;
        monitor.chain_revision = monitor
            .chain_revision
            .checked_add(1)
            .ok_or_else(|| lifecycle_error("chain notification revision exhausted"))?;
        drop(monitor);
        self.runtime_contexts
            .lock()
            .map_err(|_| EngineError::StatePoisoned)?
            .invalidate_current_best();
        Ok(())
    }
}

/// finalized 协调器持有的不可复用 Engine 代际与完整操作租约。 / Non-reusable Engine intergenerational and complete operation lease held by the finalized coordinator.
///
/// guard 从 prepare 开始一直活到所有 provider/store await 与最后一次 CAS 结束。只要 / Guard lives from prepare to all provider/store await and the end of the last CAS. As long as
/// guard 存活，stop/dispose 就会失败关闭；这比单纯在 await 前后比较 generation 更强， / Guard survives, and stop/dispose will fail to close; this is stronger than simply comparing generation before and after await.
/// 因为代际切换无法插入最后一次检查与异步 CAS 之间。 / Because the intergenerational switching cannot be inserted between the last check and the asynchronous CAS.
#[cfg(any(feature = "chain", test))]
struct EngineHistoryOperationLease {
    state: Arc<Mutex<EngineState>>,
    generation: u64,
    cancellation: Arc<crate::engine::MonitorCancellation>,
}

#[cfg(feature = "chain")]
impl FinalizedHistoryRunGuard for EngineHistoryOperationLease {
    fn ensure_current(&self) -> Result<(), EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running
            || state.generation != self.generation
            || self.cancellation.is_cancelled()
        {
            return Err(lifecycle_error(
                "finalized history operation outlived its running Engine generation",
            ));
        }
        Ok(())
    }

    fn poll_cancelled(&self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        self.cancellation.poll_cancelled(cx)
    }
}

#[cfg(any(feature = "chain", test))]
impl Drop for EngineHistoryOperationLease {
    fn drop(&mut self) {
        // Drop 不能返回错误；锁若已 poisoned，Engine 后续所有状态入口本来也会失败。 / Drop cannot return the error; if the lock has been poisoned, all subsequent state entrances of Engine will also have failed.
        if let Ok(mut state) = self.state.lock() {
            if let Some(remaining) = state.inflight_history_operations.checked_sub(1) {
                state.inflight_history_operations = remaining;
                if remaining == 0 {
                    for waiter in std::mem::take(&mut state.history_drain_waiters) {
                        waiter.wake();
                    }
                }
            }
        }
    }
}

fn require_no_inflight_history_operations(
    state: &EngineState,
    operation: &str,
) -> Result<(), EngineError> {
    if state.qr_operations != 0 {
        return Err(lifecycle_error(format!(
            "{operation} requires QR authentication and review operations to drain"
        )));
    }
    if state.private_key_views != 0 {
        return Err(lifecycle_error(format!(
            "{operation} requires the private-key view UI and authentication to drain"
        )));
    }
    if state.inflight_history_operations != 0 {
        return Err(lifecycle_error(format!(
            "{operation} requires all finalized history operations to drain"
        )));
    }
    Ok(())
}

fn probes_for_lifecycle(
    mut probes: Vec<CapabilityProbe>,
    lifecycle: EngineLifecycle,
) -> Vec<CapabilityProbe> {
    if lifecycle == EngineLifecycle::Disposed {
        for probe in &mut probes {
            probe.runtime_ready = false;
            probe.not_ready_reason = Some(CapabilityReason::EngineNotRunning);
        }
    }
    if lifecycle != EngineLifecycle::Running {
        if let Some(chain_read) = probes
            .iter_mut()
            .find(|probe| probe.name == CapabilityName::ChainRead)
        {
            chain_read.runtime_ready = false;
            chain_read.not_ready_reason = Some(CapabilityReason::EngineNotRunning);
        }
    }
    probes
}

struct StateImportReservation {
    state: Arc<Mutex<EngineState>>,
    generation: u64,
    provider_invoked: bool,
    committed: bool,
}

impl StateImportReservation {
    const fn new(state: Arc<Mutex<EngineState>>, generation: u64) -> Self {
        Self {
            state,
            generation,
            provider_invoked: false,
            committed: false,
        }
    }

    fn mark_provider_invoked(&mut self) -> Result<(), EngineError> {
        let state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::ImportingState || state.generation != self.generation
        {
            return Err(lifecycle_error(
                "state import lost its lifecycle reservation before provider mutation",
            ));
        }
        self.provider_invoked = true;
        Ok(())
    }

    fn commit(&mut self, finalized: Option<FinalizedBlockRef>) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::ImportingState || state.generation != self.generation
        {
            return Err(lifecycle_error(
                "state import completed after its lifecycle generation ended",
            ));
        }
        state.lifecycle = EngineLifecycle::Created;
        state.provisional_import = finalized;
        self.committed = true;
        Ok(())
    }
}

impl Drop for StateImportReservation {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            if state.lifecycle == EngineLifecycle::ImportingState
                && state.generation == self.generation
            {
                if self.provider_invoked {
                    state.lifecycle = EngineLifecycle::StartFailed;
                    state.generation = state.generation.saturating_add(1);
                } else {
                    state.lifecycle = EngineLifecycle::Created;
                }
            }
        }
    }
}

struct StateExportReservation {
    state: Arc<Mutex<EngineState>>,
    generation: u64,
    verified_finalized: Option<FinalizedBlockRef>,
    committed: bool,
}

impl StateExportReservation {
    const fn new(
        state: Arc<Mutex<EngineState>>,
        generation: u64,
        verified_finalized: Option<FinalizedBlockRef>,
    ) -> Self {
        Self {
            state,
            generation,
            verified_finalized,
            committed: false,
        }
    }

    fn commit(&mut self, finalized: FinalizedBlockRef) -> Result<(), EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::StatePoisoned)?;
        if state.lifecycle != EngineLifecycle::Running || state.generation != self.generation {
            return Err(lifecycle_error(
                "state export completed after its lifecycle generation ended",
            ));
        }
        state.export_in_progress = false;
        state.verified_finalized = Some(finalized);
        self.committed = true;
        Ok(())
    }
}

impl Drop for StateExportReservation {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            if state.generation == self.generation {
                state.export_in_progress = false;
            }
        }
    }
}

fn next_generation(current: u64) -> Result<u64, EngineError> {
    current
        .checked_add(1)
        .ok_or_else(|| lifecycle_error("engine lifecycle generation overflowed"))
}

/// 在任何 provider 变更之前校验已持久化的公开轻客户端快照。类型化宿主编解码器约束二进制结构，CitizenChain 身份、格式、大小和创世语义仍归 Engine。
/// Validate a persisted public light-client snapshot before any provider
/// mutation. The typed host codec protects its binary shape; the Engine still
/// owns CitizenChain identity, format, size and genesis semantics.
fn validate_persisted_chain_state(
    identity:&crate::chain::ChainIdentity,
    snapshot: &ChainDatabaseSnapshot,
) -> Result<Option<FinalizedBlockRef>, EngineError> {
    let Some(state) = snapshot.state() else {
        return Ok(None);
    };
    validate_state_import(
        &StateImportPolicy::new(identity.clone(), None),
        EngineLifecycle::Created,
        state,
    )
    .map_err(state_rejection_error)?;
    Ok(Some(state.finalized()))
}

/// 构造链数据库 CAS 后预期的唯一准确带修订事实。在 provider 导入前计算它，先确认 revision 容量，再允许 provider 接受不可逆数据库变更。
/// Build the one exact revisioned fact expected after a chain-database CAS.
/// Computing this before a provider import proves revision capacity before the
/// provider receives the irreversible database mutation.
fn next_chain_database_snapshot(
    current: &ChainDatabaseSnapshot,
    candidate: Option<ExportedChainState>,
) -> Result<ChainDatabaseSnapshot, EngineError> {
    let revision = current
        .revision()
        .checked_add(1)
        .ok_or_else(|| lifecycle_error("chain database revision is exhausted"))?;
    Ok(ChainDatabaseSnapshot::new(revision, candidate))
}

/// 坚持一个精确的链数据库候选，只收敛模棱两可的 “写已提交，然后主机报告失败”案例。 仅限州的比赛在 另一个修订是故意不充分的：修订是 持久的事实，并防止竞争作家被误认为是这个 操作。
/// Persist one exact chain-database candidate and converge only the ambiguous
/// "write committed, then host reported failure" case. A state-only match at
/// another revision is deliberately insufficient: revision is part of the
/// durable fact and prevents a competing writer from being mistaken for this
/// operation.
async fn persist_chain_database_exact(
    store: &Arc<dyn ChainDatabaseStore>,
    expected_revision: u64,
    expected: ChainDatabaseSnapshot,
) -> Result<(), EngineError> {
    match store
        .compare_and_swap(expected_revision, expected.state().cloned())
        .await
    {
        Ok(observed) if observed == expected => Ok(()),
        Ok(_) => Err(EngineError::contract(
            ContractErrorCode::Integrity,
            "chain database CAS returned a fact other than the exact revisioned candidate",
        )),
        Err(write_error) => {
            let observed = store.load().await;
            if observed
                .as_ref()
                .is_ok_and(|snapshot| snapshot == &expected)
            {
                Ok(())
            } else {
                Err(EngineError::from(write_error))
            }
        }
    }
}

fn merge_finalized_anchors(
    left: Option<FinalizedBlockRef>,
    right: Option<FinalizedBlockRef>,
) -> Result<Option<FinalizedBlockRef>, EngineError> {
    match (left, right) {
        (None, None) => Ok(None),
        (Some(anchor), None) | (None, Some(anchor)) => Ok(Some(anchor)),
        (Some(left), Some(right)) if left.number() == right.number() => {
            if left.hash() == right.hash() {
                Ok(Some(left))
            } else {
                Err(EngineError::BlockContextMismatch(
                    "persisted and provisional finalized anchors conflict at one height".to_owned(),
                ))
            }
        }
        (Some(left), Some(right)) => Ok(Some(if left.number() > right.number() {
            left
        } else {
            right
        })),
    }
}

fn lifecycle_error(reason: impl Into<String>) -> EngineError {
    EngineError::contract(ContractErrorCode::InvalidState, reason)
}

fn component_missing(name: &str) -> EngineError {
    EngineError::CapabilityUnavailable(format!("{name}_missing"))
}

fn state_rejection_error(rejection: StateImportRejection) -> EngineError {
    let code = match rejection {
        StateImportRejection::ProviderAlreadyStarted
        | StateImportRejection::ExportLifecycleInvalid => ContractErrorCode::InvalidState,
        StateImportRejection::FormatVersionMismatch => ContractErrorCode::Unsupported,
        StateImportRejection::DatabaseTooLarge => ContractErrorCode::InvalidArgument,
        StateImportRejection::ChainIdentityMismatch
        | StateImportRejection::GenesisAnchorMismatch
        | StateImportRejection::FinalizedHeightRegression
        | StateImportRejection::FinalizedHashConflict
        | StateImportRejection::StartupAnchorRegression
        | StateImportRejection::ExportAnchorMoved
        | StateImportRejection::ExportEnvelopeMismatch => ContractErrorCode::Integrity,
    };
    EngineError::contract(code, format!("{rejection:?}"))
}

const fn unverified(
    block: VerifiedBlockRef,
    extrinsic_index: Option<u32>,
    reason: UnverifiedReason,
) -> ExecutionConclusion {
    ExecutionConclusion::Unverified {
        block: Some(block),
        extrinsic_index,
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/query.rs"]
mod query_tests;
use std::sync::atomic::Ordering;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;

// 维护SDK通用交易历史监视的取消、代次及更新协调状态。 / Maintain the cancellation, replacement and update coordination status of SDK general transaction history monitoring.
#[derive(Default, Debug)]
pub(crate) struct MonitorCancellation {
    cancelled: AtomicBool,
    waiters: Mutex<Vec<Waker>>,
}
impl MonitorCancellation {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Ok(mut waiters) = self.waiters.lock() {
            for waiter in std::mem::take(&mut *waiters) {
                waiter.wake();
            }
        }
    }
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub(crate) fn poll_cancelled(&self, cx: &mut Context<'_>) -> Poll<()> {
        if self.is_cancelled() {
            return Poll::Ready(());
        }
        let Ok(mut waiters) = self.waiters.lock() else {
            return Poll::Ready(());
        };
        if !waiters.iter().any(|w| w.will_wake(cx.waker())) {
            waiters.push(cx.waker().clone());
        }
        if self.is_cancelled() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

#[derive(Default)]
pub(crate) struct ChainMonitorState {
    pub(crate) running: bool,
    pub(crate) polling: bool,
    pub(crate) revision: Option<u64>,
    // 只是通知代次，不是区块高度或第二份链状态；避免空闲钱包不断请求链。 / It's just a notification of the generation, not the block height or the second chain status; avoid the idle wallet from constantly requesting the chain.
    pub(crate) chain_revision: u64,
    pub(crate) synced_chain_revision: u64,
    pub(crate) needs_catchup: bool,
    /// 每个流程的通用恢复进度。 耐用的事实只留在打字的商店里。 / Per-process generic recovery progress. Durable facts stay exclusively in the typed store.
    pub(crate) execution_positions: std::collections::BTreeMap<TransactionExecutionId, u64>,
    /// 每个运行中监控器代次至多重新提交一次准确的已签名字节。 / Exact signed bytes are resubmitted at most once per running monitor generation.
    pub(crate) rebroadcasted_executions: std::collections::BTreeSet<TransactionExecutionId>,
}

/// Core 与 SDK 调度器之间的更新，不是新的持久模型或宿主账户真源。 / The update between Core and the SDK scheduler is not a new persistent model or the true source of the main account.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ChainMonitorUpdate {
    pub(crate) finalized_block: Option<FinalizedBlockRef>,
    pub(crate) history_revision: u64,
    pub(crate) history_changed: bool,
    pub(crate) pending_count: usize,
}
impl ChainMonitorUpdate {
    pub const fn finalized_block(&self) -> Option<FinalizedBlockRef> {
        self.finalized_block
    }
    pub const fn history_revision(&self) -> u64 {
        self.history_revision
    }
    pub const fn history_changed(&self) -> bool {
        self.history_changed
    }
    pub const fn pending_count(&self) -> usize {
        self.pending_count
    }
}
