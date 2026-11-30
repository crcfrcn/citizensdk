//! 将原生smoldot接入类型化链客户端，管理安全传输、链身份和运行生命周期。 / Connect the native smoldot to the typified chain client to manage secure transmission, chain identity and run lifecycle.

#![forbid(unsafe_code)]
use std::borrow::Cow;
use std::future::Future;
use std::io;
use std::num::NonZeroU32;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use crate::chain::state::{CHAIN_STATE_FORMAT_VERSION, MAX_CHAIN_DATABASE_BYTES};
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::ContractFuture;
use crate::error::ContractResult;
use crate::chain::ExportedChainState;
use crate::chain::FinalizedBlockRef;
use futures_util::FutureExt;
use parking_lot::Mutex as ParkingMutex;
use serde_json::Value;
use smoldot_light::platform::Address;
use smoldot_light::platform::ConnectionType;
use smoldot_light::platform::DefaultPlatform;
use smoldot_light::platform::LogLevel;
use smoldot_light::platform::MultiStreamAddress;
use smoldot_light::platform::MultiStreamWebRtcConnection;
use smoldot_light::platform::PlatformRef;
use smoldot_light::platform::SubstreamDirection;
use smoldot_light::AddChainConfig;
use smoldot_light::AddChainConfigJsonRpc;
use smoldot_light::AddChainSuccess;
use smoldot_light::ChainId;
use smoldot_light::Client;
use smoldot_light::StartupFinalizedSource;

use crate::chain::client::read::RuntimeContexts;
use crate::chain::client::rpc::Rpc;
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const PROVIDER_WORKER_THREADS: usize = 2;
const MAX_PENDING_REQUESTS: u32 = 256;
const MAX_SUBSCRIPTIONS: u32 = 128;

type SystemPlatform = Arc<DefaultPlatform>;
pub(crate) type NativeClient = Client<WssPlatform, ()>;

// 只限制SDK允许的传输，调度、随机数、网络与TLS仍复用同一原生smoldot实例。 / Only the transmission allowed by SDK is limited, and scheduling, random numbers, networks and TLS still reuse the same native smoldot instance.
// 不把生产拓扑锁死到一个节点；测试的实例级端点限制仍由原平台实现执行。 / Do not lock the production topology to a node; the instance-level endpoint restrictions of the test are still implemented by the original platform.
#[derive(Clone)]
pub(crate) struct WssPlatform(SystemPlatform);

pub(crate) enum WssStream {
    Connected(Pin<Box<<SystemPlatform as PlatformRef>::Stream>>),
    Rejected(io::Error),
}

impl PlatformRef for WssPlatform {
    type Delay = <SystemPlatform as PlatformRef>::Delay;
    type Instant = <SystemPlatform as PlatformRef>::Instant;
    type MultiStream = std::convert::Infallible;
    type Stream = WssStream;
    type StreamConnectFuture = futures_util::future::BoxFuture<'static, WssStream>;
    type MultiStreamConnectFuture =
        std::future::Pending<MultiStreamWebRtcConnection<Self::MultiStream>>;
    type ReadWriteAccess<'a> = <SystemPlatform as PlatformRef>::ReadWriteAccess<'a>;
    type StreamErrorRef<'a> = &'a io::Error;
    type StreamUpdateFuture<'a> = <SystemPlatform as PlatformRef>::StreamUpdateFuture<'a>;
    type NextSubstreamFuture<'a> = std::future::Pending<Option<(Self::Stream, SubstreamDirection)>>;

    fn now_from_unix_epoch(&self) -> Duration {
        self.0.now_from_unix_epoch()
    }
    fn now(&self) -> Self::Instant {
        self.0.now()
    }
    fn fill_random_bytes(&self, buffer: &mut [u8]) {
        self.0.fill_random_bytes(buffer);
    }
    fn sleep(&self, duration: Duration) -> Self::Delay {
        self.0.sleep(duration)
    }
    fn sleep_until(&self, when: Self::Instant) -> Self::Delay {
        self.0.sleep_until(when)
    }
    fn spawn_task(&self, name: Cow<str>, task: impl Future<Output = ()> + Send + 'static) {
        self.0.spawn_task(name, task);
    }
    fn log<'a>(
        &self,
        level: LogLevel,
        target: &'a str,
        message: &'a str,
        values: impl Iterator<Item = (&'a str, &'a dyn std::fmt::Display)>,
    ) {
        self.0.log(level, target, message, values);
    }
    fn client_name(&self) -> Cow<'_, str> {
        self.0.client_name()
    }
    fn client_version(&self) -> Cow<'_, str> {
        self.0.client_version()
    }

    fn supports_connection_type(&self, kind: ConnectionType) -> bool {
        matches!(kind, ConnectionType::WebSocketDns { secure: true, .. })
            && self.0.supports_connection_type(kind)
    }
    fn connect_stream(&self, address: Address) -> Self::StreamConnectFuture {
        // 即使越过能力检查直接调用，也在进入上游DNS/套接字实现前拒绝不安全地址。 / Even if it crosses the capacity check and calls directly, it rejects the insecure address before entering the upstream DNS/socket implementation.
        if !matches!(address, Address::WebSocketDns { secure: true, .. }) {
            return Box::pin(async {
                WssStream::Rejected(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "CitizenSDK requires WSS",
                ))
            });
        }
        let connect = self.0.connect_stream(address);
        Box::pin(async move { WssStream::Connected(Box::pin(connect.await)) })
    }
    fn connect_multistream(&self, _: MultiStreamAddress) -> Self::MultiStreamConnectFuture {
        std::future::pending()
    }
    fn open_out_substream(&self, connection: &mut Self::MultiStream) {
        match *connection {}
    }
    fn next_substream<'a>(
        &self,
        connection: &'a mut Self::MultiStream,
    ) -> Self::NextSubstreamFuture<'a> {
        match *connection {}
    }
    fn read_write_access<'a>(
        &self,
        stream: Pin<&'a mut Self::Stream>,
    ) -> Result<Self::ReadWriteAccess<'a>, Self::StreamErrorRef<'a>> {
        match stream.get_mut() {
            WssStream::Connected(stream) => self.0.read_write_access(stream.as_mut()),
            WssStream::Rejected(error) => Err(error),
        }
    }
    fn wait_read_write_again<'a>(
        &self,
        stream: Pin<&'a mut Self::Stream>,
    ) -> Self::StreamUpdateFuture<'a> {
        match stream.get_mut() {
            WssStream::Connected(stream) => self.0.wait_read_write_again(stream.as_mut()),
            WssStream::Rejected(_) => Box::pin(async {}),
        }
    }
}

/// smoldot provider 的单向生命周期。失败或停止后必须创建新实例，禁止复用旧状态。 / The one-way lifecycle of smoldot provider. A new instance must be created after failure or stop, and the reuse of the old state is prohibited.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProviderLifecycle {
    Created,
    Starting,
    Running,
    StartFailed,
    Stopped,
}

/// 由 smoldot 同步服务直接给出的能力事实；不根据 UI 计时或历史高度自行推断。 / The ability facts directly given by the smoldot synchronization service; it is not self-inferred based on UI timing or historical height.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SmoldotProviderStatus {
    pub lifecycle: ProviderLifecycle,
    pub peer_count: u64,
    pub is_syncing: bool,
    pub is_usable: bool,
    pub best_block_number: u64,
    pub best_block_hash: [u8; 32],
    pub verified_finalized_block_number: u64,
    pub verified_finalized_block_hash: [u8; 32],
}

/// 创建正式 CitizenChain smoldot 实例所需的不可变配置。 / The immutable configuration required to create an official CitizenChain smoldot instance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SmoldotProviderConfig {
    pub(crate) network: Arc<crate::chain::assets::ChainConfig>,
    pub(crate) chain_spec: String,
    pub(crate) system_name: String,
    pub(crate) system_version: String,
    pub(crate) request_timeout: Duration,
    pub(crate) bootstrap: bool,
    endpoint: Option<(String, u16)>,
}

impl SmoldotProviderConfig {
    /// 接受资产层验证并注入随包 `lightSyncState` #0 checkpoint 的 chainspec JSON。 / Accept asset layer verification and inject chainspec JSON with the package `lightSyncState` #0 checkpoint.
    ///
    /// 本层再次固定 `id` 与 `protocolId`；genesis hash 会在轻节点真实启动后从其已解析 / This layer fixes `id` and `protocolId` again; genesis hash will be resolved from the light node after it is actually started.
    /// 链身份读取并核对，不能仅相信 JSON 文本。设备持久化 finalized database 是另一类 / Read and check the chain identity, and you can't just trust the JSON text. Device persistence finalized database is another category.
    /// 状态，只能经 `VerifiedChainClient::import_state` 在首次启动前单独提供，不能与随包 / The status can only be provided separately through `VerifiedChainClient::import_state` before the first start, and cannot be with the package.
    /// `lightSyncState` checkpoint 混为一物。 / `lightSyncState` checkpoint is mixed together.
    pub fn try_new(
        network: Arc<crate::chain::assets::ChainConfig>,
        chain_spec: impl Into<String>,
        system_name: impl Into<String>,
        system_version: impl Into<String>,
    ) -> ContractResult<Self> {
        let chain_spec = chain_spec.into();
        let parsed: Value = serde_json::from_str(&chain_spec).map_err(|error| {
            contract_error(
                ContractErrorCode::InvalidArgument,
                format!("chainspec 不是有效 JSON: {error}"),
            )
        })?;
        let chain_id = parsed.get("id").and_then(Value::as_str);
        let protocol_id = parsed.get("protocolId").and_then(Value::as_str);
        if chain_id != Some(network.identity.chain_id()) || protocol_id != Some(network.identity.protocol_id())
        {
            return Err(contract_error(
                ContractErrorCode::Integrity,
                "chainspec 的 id 与 protocolId 必须与发行包链资料一致",
            ));
        }

        let system_name = system_name.into();
        let system_version = system_version.into();
        if system_name.trim().is_empty() || system_version.trim().is_empty() {
            return Err(contract_error(
                ContractErrorCode::InvalidArgument,
                "system_name 与 system_version 不能为空",
            ));
        }

        Ok(Self {
            network,
            chain_spec,
            system_name,
            system_version,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            bootstrap: false,
            endpoint: None,
        })
    }

    /// SDK 产品组合显式启用公民网非权威节点建议；裸 provider 不隐式访问额外服务。 / The SDK product portfolio explicitly enables non-authoritative node suggestions of the citizen network; bare provider does not implicitly access additional services.
    /// 只改变启动时的节点候选，不影响信任资产、验证语义或上游网络算法。 / Only change the node candidate at startup, which does not affect trust assets, verification semantics or upstream network algorithms.
    pub fn with_bootstrap(mut self) -> Self {
        self.bootstrap = self.endpoint.is_none();
        self
    }
}

pub(crate) struct RunningProvider {
    pub(crate) network: Arc<crate::chain::assets::ChainConfig>,
    pub(crate) client: Arc<ParkingMutex<NativeClient>>,
    pub(crate) chain_id: ChainId,
    pub(crate) rpc: Rpc,
    pub(crate) runtime_contexts: ParkingMutex<RuntimeContexts>,
}

struct ProviderState {
    lifecycle: ProviderLifecycle,
    running: Option<Arc<RunningProvider>>,
    pending_import: Option<ExportedChainState>,
}

/// 启动 Future 的 panic 先收敛生命周期，再由外层固定 ABI 诊断捕获原 unwind。 / Start the panic of Future to converge the lifecycle first, and then capture the original unwind by the outer fixed ABI diagnosis.
async fn converge_start_unwind<T>(
    state: &Mutex<ProviderState>,
    operation: impl Future<Output = T>,
) -> T {
    match std::panic::AssertUnwindSafe(operation).catch_unwind().await {
        Ok(result) => result,
        Err(payload) => {
            let mut state = state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.running = None;
            state.lifecycle = ProviderLifecycle::StartFailed;
            // 抛出前释放锁；否则 panic 会把已收敛状态再次变成不可读取的毒化锁。 / Release the lock before throwing; otherwise, panic will turn the converged state into an unreadable toxic lock again.
            drop(state);
            std::panic::resume_unwind(payload);
        }
    }
}

/// 随包 smoldot 的真实 `VerifiedChainClient` 实现。 / The real `VerifiedChainClient` implementation of smoldot with the package.
pub(crate) struct SmoldotVerifiedChainClient {
    pub(crate) config: SmoldotProviderConfig,
    runtime: tokio::runtime::Runtime,
    state: Mutex<ProviderState>,
}

impl SmoldotVerifiedChainClient {
    pub fn new(config: SmoldotProviderConfig) -> ContractResult<Arc<Self>> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(PROVIDER_WORKER_THREADS)
            .thread_name("cit-sdk-smoldot")
            .enable_all()
            .build()
            .map_err(|error| {
                contract_error(
                    ContractErrorCode::Unavailable,
                    format!("无法创建 smoldot provider runtime: {error}"),
                )
            })?;
        Ok(Arc::new(Self {
            config,
            runtime,
            state: Mutex::new(ProviderState {
                lifecycle: ProviderLifecycle::Created,
                running: None,
                pending_import: None,
            }),
        }))
    }

    pub fn lifecycle(&self) -> ContractResult<ProviderLifecycle> {
        Ok(self.lock_state()?.lifecycle)
    }

    /// 真实启动 smoldot，并在公开 Running 前核对 genesis 与导入锚。 / Really start smoldot, and check genesis and import anchor before public Running.
    pub fn start(&self) -> ContractFuture<'_, ()> {
        Box::pin(async move {
            let pending_import = {
                let mut state = self.lock_state()?;
                if state.lifecycle != ProviderLifecycle::Created {
                    return Err(contract_error(
                        ContractErrorCode::InvalidState,
                        "smoldot provider 只能启动一次",
                    ));
                }
                state.lifecycle = ProviderLifecycle::Starting;
                state.pending_import.clone()
            };

            // HTTPS 证书或轻节点启动中的 panic 不能把 STARTING 留给 UI。 / The panic in the HTTPS certificate or light node startup cannot leave the STARTING to the UI.
            let result =
                converge_start_unwind(&self.state, self.start_inner(pending_import.as_ref())).await;
            match result {
                Ok(running) => {
                    let mut state = self.lock_state()?;
                    if state.lifecycle != ProviderLifecycle::Starting {
                        Self::remove_running_chain(&running);
                        return Err(contract_error(
                            ContractErrorCode::Conflict,
                            "provider 启动完成时生命周期已改变",
                        ));
                    }
                    state.running = Some(running);
                    state.pending_import = None;
                    state.lifecycle = ProviderLifecycle::Running;
                    Ok(())
                }
                Err(error) => {
                    let mut state = self.lock_state()?;
                    state.running = None;
                    state.lifecycle = ProviderLifecycle::StartFailed;
                    Err(error)
                }
            }
        })
    }

    pub fn stop(&self) -> ContractResult<()> {
        let running = {
            let mut state = self.lock_state()?;
            if state.lifecycle != ProviderLifecycle::Running {
                return Err(contract_error(
                    ContractErrorCode::InvalidState,
                    "只有 Running provider 可以停止",
                ));
            }
            if let Some(running) = &state.running {
                if !running.rpc.close_finalized_gate_if_idle() {
                    return Err(contract_error(
                        ContractErrorCode::InvalidState,
                        "finalized subscriptions must be drained before provider stop",
                    ));
                }
            }
            state.lifecycle = ProviderLifecycle::Stopped;
            state.running.take().ok_or_else(|| {
                contract_error(
                    ContractErrorCode::Integrity,
                    "Running provider 缺少 smoldot 实例",
                )
            })?
        };
        running.runtime_contexts.lock().close();
        Self::remove_running_chain(&running);
        Ok(())
    }

    /// 排空 SDK 订阅适配任务，不实现或重启 smoldot 的网络服务。 / Drain SDK subscription-adapter tasks without implementing or restarting smoldot network services.
    pub fn drain_finalized_subscriptions(&self) -> ContractFuture<'_, ()> {
        Box::pin(async move { self.running()?.rpc.drain_finalized_subscriptions().await })
    }

    pub fn status(&self) -> ContractFuture<'_, SmoldotProviderStatus> {
        Box::pin(async move {
            let running = self.running()?;
            let snapshot_future = {
                let client = running.client.lock();
                client
                    .chain_status_snapshot(running.chain_id)
                    .map_err(provider_error)?
            };
            let snapshot = snapshot_future.await.map_err(provider_error)?;
            Ok(SmoldotProviderStatus {
                lifecycle: ProviderLifecycle::Running,
                peer_count: snapshot.peer_count,
                is_syncing: snapshot.is_syncing,
                is_usable: snapshot.is_usable,
                best_block_number: snapshot.best_block_number,
                best_block_hash: snapshot.best_block_hash,
                verified_finalized_block_number: snapshot.current_verified_finalized_block_number,
                verified_finalized_block_hash: snapshot.current_verified_finalized_block_hash,
            })
        })
    }

    pub(crate) fn running(&self) -> ContractResult<Arc<RunningProvider>> {
        let state = self.lock_state()?;
        if state.lifecycle != ProviderLifecycle::Running {
            return Err(contract_error(
                ContractErrorCode::NotReady,
                "smoldot provider 尚未运行",
            ));
        }
        state.running.as_ref().cloned().ok_or_else(|| {
            contract_error(
                ContractErrorCode::Integrity,
                "Running provider 缺少 smoldot 实例",
            )
        })
    }

    pub(crate) fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    /// 在 provider 自有 Tokio runtime 上驱动 provider 或 Engine future。 / Drive provider or Engine future on provider's own Tokio runtime.
    ///
    /// C ABI 的固定 worker 是普通 `std::thread`；它必须通过本入口执行可能使用 / The fixed worker of C ABI is ordinary `std::thread`; it must be executed through this entrance that may be used
    /// `tokio::time` 的链 future，禁止改用 `futures::executor::block_on`。本入口只负责 / The chain future of `tokio::time` is prohibited from changing to `futures::executor::block_on`. This entrance is only responsible for
    /// executor，不暴露 JSON-RPC、Client 或 Tokio handle。为避免嵌套 runtime panic， / Executor, do not expose JSON-RPC, Client or Tokio handle. In order to avoid nesting runtime panic,
    /// 已处于任意 Tokio context 的调用会 fail closed。 / Calls that are already in any Tokio context will fail closed.
    pub fn drive<F>(&self, future: F) -> ContractResult<F::Output>
    where
        F: Future,
    {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(contract_error(
                ContractErrorCode::InvalidState,
                "provider.drive 只能从非 Tokio 宿主线程调用",
            ));
        }
        Ok(self.runtime.block_on(future))
    }

    pub(crate) fn import_before_start(
        &self,
        imported: ExportedChainState,
    ) -> ContractResult<FinalizedBlockRef> {
        validate_import(&self.config.network,&imported)?;
        let finalized = imported.finalized();
        let mut state = self.lock_state()?;
        if state.lifecycle != ProviderLifecycle::Created {
            return Err(contract_error(
                ContractErrorCode::InvalidState,
                "链状态只能在 provider 首次启动前导入",
            ));
        }
        if let Some(existing) = &state.pending_import {
            if existing == &imported {
                return Ok(finalized);
            }
            return Err(contract_error(
                ContractErrorCode::Conflict,
                "provider 已缓存另一份待导入链状态",
            ));
        }
        state.pending_import = Some(imported);
        Ok(finalized)
    }

    async fn start_inner(
        &self,
        pending_import: Option<&ExportedChainState>,
    ) -> ContractResult<Arc<RunningProvider>> {
        // 建议不具备信任权限；失败、超时或链身份不符时不采用建议，随包资产原值保留。 / It is recommended not to have trust permission; do not use suggestions when failure, timeout or chain identity does not match, and the original value of the package asset is retained.
        let suggested = if self.config.bootstrap {
            crate::chain::client::bootstrap::discover(&self.config.network,&self.config.chain_spec)
                .await
                .ok()
        } else {
            None
        };
        let platform = DefaultPlatform::new_with_wss_endpoint(
            self.config.system_name.clone(),
            self.config.system_version.clone(),
            self.config.endpoint.clone(),
        );
        let mut client = Client::new(WssPlatform(platform));
        let max_pending_requests = NonZeroU32::new(MAX_PENDING_REQUESTS).ok_or_else(|| {
            contract_error(
                ContractErrorCode::Internal,
                "smoldot pending request 上限配置无效",
            )
        })?;
        let database = match pending_import {
            Some(imported) => std::str::from_utf8(imported.database()).map_err(|error| {
                contract_error(
                    ContractErrorCode::Decode,
                    format!("导入数据库不是 UTF-8 JSON: {error}"),
                )
            })?,
            None => "",
        };
        let added = client
            .add_chain(AddChainConfig {
                specification: suggested.as_deref().unwrap_or(&self.config.chain_spec),
                json_rpc: AddChainConfigJsonRpc::Enabled {
                    max_pending_requests,
                    max_subscriptions: MAX_SUBSCRIPTIONS,
                },
                potential_relay_chains: std::iter::empty(),
                database_content: database,
                user_data: (),
            })
            .map_err(|error| {
                contract_error(
                    ContractErrorCode::Integrity,
                    format!("smoldot 拒绝 CitizenChain 配置: {error:?}"),
                )
            })?;
        let AddChainSuccess {
            chain_id,
            json_rpc_responses,
        } = added;
        let responses = json_rpc_responses.ok_or_else(|| {
            contract_error(
                ContractErrorCode::Internal,
                "smoldot 未创建内部 JSON-RPC 响应流",
            )
        })?;
        let client = Arc::new(ParkingMutex::new(client));
        let rpc = Rpc::new(
            Arc::clone(&client),
            chain_id,
            self.config.request_timeout,
            responses,
            self.runtime.handle(),
        );
        let running = Arc::new(RunningProvider {
            network:Arc::clone(&self.config.network),
            client,
            chain_id,
            rpc,
            runtime_contexts: ParkingMutex::new(RuntimeContexts::default()),
        });

        if let Err(error) = verify_started_identity(&running).await {
            Self::remove_running_chain(&running);
            return Err(error);
        }
        if let Some(imported) = pending_import {
            if let Err(error) = verify_import_startup(&running, imported.finalized()).await {
                Self::remove_running_chain(&running);
                return Err(error);
            }
        }
        Ok(running)
    }

    fn remove_running_chain(running: &RunningProvider) {
        let mut client = running.client.lock();
        #[allow(clippy::let_unit_value)]
        let _ = client.remove_chain(running.chain_id);
    }

    fn lock_state(&self) -> ContractResult<std::sync::MutexGuard<'_, ProviderState>> {
        self.state.lock().map_err(|_| {
            contract_error(
                ContractErrorCode::Internal,
                "smoldot provider lifecycle lock poisoned",
            )
        })
    }
}

fn validate_import(network:&crate::chain::assets::ChainConfig,imported: &ExportedChainState) -> ContractResult<()> {
    if imported.identity() != &network.identity {
        return Err(contract_error(
            ContractErrorCode::Integrity,
            "导入链状态不属于 CitizenChain",
        ));
    }
    if imported.format_version() != CHAIN_STATE_FORMAT_VERSION {
        return Err(contract_error(
            ContractErrorCode::Unsupported,
            "导入链状态格式版本不受支持",
        ));
    }
    if imported.database().is_empty() || imported.database().len() > MAX_CHAIN_DATABASE_BYTES {
        return Err(contract_error(
            ContractErrorCode::InvalidArgument,
            "导入数据库必须非空且不超过 256 KiB",
        ));
    }
    if imported.finalized().number() == 0
        && imported.finalized().hash() != network.identity.genesis_hash()
    {
        return Err(contract_error(
            ContractErrorCode::Integrity,
            "高度 #0 的导入锚必须是 CitizenChain genesis",
        ));
    }
    let database: Value = serde_json::from_slice(imported.database()).map_err(|error| {
        contract_error(
            ContractErrorCode::Decode,
            format!("导入数据库不是有效 JSON: {error}"),
        )
    })?;
    if !database.is_object() {
        return Err(contract_error(
            ContractErrorCode::Decode,
            "导入数据库根必须是 JSON object",
        ));
    }
    Ok(())
}

async fn verify_started_identity(running: &RunningProvider) -> ContractResult<()> {
    let result = running
        .rpc
        .request("chainSpec_v1_genesisHash", Value::Array(Vec::new()))
        .await?;
    let genesis = crate::chain::client::read::parse_hash_value(&result, "genesis hash")?;
    if genesis != running.network.identity.genesis_hash() {
        return Err(contract_error(
            ContractErrorCode::Integrity,
            "smoldot 解析出的 genesis hash 不是 CitizenChain",
        ));
    }
    Ok(())
}

async fn verify_import_startup(
    running: &RunningProvider,
    imported: FinalizedBlockRef,
) -> ContractResult<()> {
    let snapshot_future = {
        let client = running.client.lock();
        client
            .chain_status_snapshot(running.chain_id)
            .map_err(provider_error)?
    };
    let snapshot = snapshot_future.await.map_err(provider_error)?;
    if snapshot.startup_finalized_source != Some(StartupFinalizedSource::LocalDatabase)
        || snapshot.startup_finalized_block_number != Some(imported.number())
        || snapshot.startup_finalized_block_hash != Some(imported.hash().into_bytes())
        || snapshot.current_verified_finalized_block_number < imported.number()
    {
        return Err(contract_error(
            ContractErrorCode::Integrity,
            "smoldot 未从导入数据库的准确 finalized 锚启动",
        ));
    }
    Ok(())
}

pub(crate) fn contract_error(code: ContractErrorCode, message: impl Into<String>) -> ContractError {
    ContractError::new(code, message)
}

pub(crate) fn provider_error(message: impl Into<String>) -> ContractError {
    contract_error(ContractErrorCode::Network, message)
}

#[cfg(test)]
mod tests {
//! 验证节点选择、链身份、安全传输及启动panic的收敛。 / Verify the convergence of node selection, chain identity, secure transmission and start panic.

use super::*;

fn valid_spec() -> String {
    include_str!("../../../chains/citizenchain-cn.json").to_owned()
}

#[test]
fn selected_bootnode_keeps_identity_and_cannot_reenable_bootstrap() {
    let mut spec: Value =
        serde_json::from_str(include_str!("../../../chains/citizenchain-cn.json")).expect("spec");
    let original = spec.clone();
    let node = spec["bootNodes"][0].as_str().expect("bootnode").to_owned();
    let selected = SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, spec.to_string(), "test", "1")
        .expect("config")
        .with_bootstrap()
        .with_bootnode(&node)
        .expect("selected")
        .with_bootstrap();
    let projected: Value = serde_json::from_str(&selected.chain_spec).expect("projected");
    spec["bootNodes"] = serde_json::json!([node]);
    assert_eq!(projected, spec);
    assert_eq!(projected["genesis"], original["genesis"]);
    assert_eq!(projected["lightSyncState"], original["lightSyncState"]);
    assert_eq!(
        selected.endpoint,
        {
            let parts: Vec<_> = node.split('/').collect();
            Some((parts[2].to_owned(), parts[4].parse().expect("port")))
        }
    );
    assert!(!selected.bootstrap);
    assert_eq!(
        selected.clone().with_bootnode(&node).expect("repeat"),
        selected
    );
}

#[test]
fn selected_bootnode_rejects_unlisted_and_non_wss_addresses() {
    let mut spec: Value = serde_json::from_str(&valid_spec()).expect("spec");
    let config = SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, spec.to_string(), "test", "1").expect("config");
    assert!(config.endpoint.is_none());
    assert!(config.clone().with_bootstrap().bootstrap);
    assert!(config
        .with_bootnode("/dns4/node.invalid/tcp/30333/wss/p2p/public")
        .is_err());
    for node in [
        "/dns4/node.invalid/tcp/30333/ws/p2p/public",
        "/dns4/node.invalid/tcp/0/wss/p2p/public",
        "/dns4/node.invalid/tcp/65536/wss/p2p/public",
        "/dns4/node.invalid/tcp/30333/wss/p2p/",
        "/ip4/127.0.0.1/tcp/30333/wss/p2p/public",
        "/dns4/node.invalid/tcp/30333/wss/p2p/public/extra",
        "/dns4/user@node.invalid/tcp/30333/wss/p2p/public",
        "/dns4/node.invalid?query/tcp/30333/wss/p2p/public",
        "/dns4/node.invalid#fragment/tcp/30333/wss/p2p/public",
    ] {
        spec["bootNodes"] = serde_json::json!([node]);
        let error = SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, spec.to_string(), "test", "1")
            .expect("config")
            .with_bootnode(node)
            .expect_err("invalid endpoint");
        assert_eq!(error.code(), ContractErrorCode::InvalidArgument);
    }
}

#[test]
fn config_fixes_chain_and_protocol_identity() {
    assert!(SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, valid_spec(), "test", "1").is_ok());
    let wrong = {
        let mut spec: Value = serde_json::from_str(&valid_spec()).expect("spec");
        spec["protocolId"] = "other".into();
        spec.to_string()
    };
    let Err(error) = SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, wrong, "test", "1") else {
        panic!("wrong protocol must fail");
    };
    assert_eq!(error.code(), ContractErrorCode::Integrity);
}

#[test]
fn owned_runtime_drives_future_from_plain_std_thread() {
    let Ok(config) = SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, valid_spec(), "test", "1") else {
        panic!("valid provider config must parse");
    };
    let Ok(provider) = SmoldotVerifiedChainClient::new(config) else {
        panic!("provider runtime must start");
    };
    let worker = std::thread::spawn(move || provider.drive(async { 42_u64 }));
    let Ok(driven) = worker.join() else {
        panic!("worker must not panic");
    };
    let Ok(value) = driven else {
        panic!("provider runtime must drive the future");
    };
    assert_eq!(value, 42);
}

#[test]
fn start_future_panic_converges_once_without_changing_ordinary_results() {
    let state = Mutex::new(ProviderState {
        lifecycle: ProviderLifecycle::Starting,
        running: None,
        pending_import: None,
    });
    // 正常结果和普通失败均由调用方既有分支处理，不能被误判为 panic。 / Both normal results and ordinary failures are handled by the caller's existing branches and cannot be misjudged as panic.
    assert_eq!(
        futures::executor::block_on(converge_start_unwind(&state, async { 7_u8 })),
        7
    );
    assert_eq!(
        state.lock().expect("state lock").lifecycle,
        ProviderLifecycle::Starting
    );
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        futures::executor::block_on(converge_start_unwind(&state, async {
            panic!("injected HTTPS verifier panic")
        }))
    }));
    assert!(panic.is_err());
    assert_eq!(
        state.lock().expect("state lock").lifecycle,
        ProviderLifecycle::StartFailed
    );
}

// 定向节点选择仅供本包回归，不进入正式接入实现。 / The orientation node selection is only for this package regression testing, and does not enter the formal access implementation.
impl super::SmoldotProviderConfig {
    /// 只连接随包清单中明确选择的WSS节点；保留其PeerID及所有链信任资产。 / Only connect to the WSS nodes clearly selected in the package list; keep its PeerID and all chain trust assets.
    /// 限制在创建连接前生效，动态发现不能把本实例引向其他地址。 / The restriction takes effect before the connection is created, and the dynamic discovery cannot lead this instance to other addresses.
    #[cfg(test)]
    pub fn with_bootnode(mut self, node: &str) -> ContractResult<Self> {
        let invalid = || {
            contract_error(
                ContractErrorCode::InvalidArgument,
                "定向节点必须是既有清单中的WSS地址",
            )
        };
        let mut spec: Value = serde_json::from_str(&self.chain_spec).map_err(|_| invalid())?;
        let listed = spec
            .get("bootNodes")
            .and_then(Value::as_array)
            .is_some_and(|nodes| nodes.iter().any(|value| value.as_str() == Some(node)));
        if !listed {
            return Err(invalid());
        }
        let parts: Vec<_> = node.split('/').collect();
        let ["", "dns4", hostname, "tcp", port, "wss", "p2p", peer] = parts.as_slice() else {
            return Err(invalid());
        };
        let port: u16 = port.parse().map_err(|_| invalid())?;
        if port == 0 || peer.is_empty() {
            return Err(invalid());
        }
        let url = url::Url::parse(&format!("wss://{hostname}:{port}/")).map_err(|_| invalid())?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
            || url.port_or_known_default() != Some(port)
            || !url
                .host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case(hostname))
        {
            return Err(invalid());
        }
        let Some(url::Host::Domain(hostname)) = url.host() else {
            return Err(invalid());
        };
        self.endpoint = Some((hostname.to_owned(), port));
        spec["bootNodes"] = serde_json::json!([node]);
        self.chain_spec = serde_json::to_string(&spec).map_err(|_| invalid())?;
        self.bootstrap = false;
        Ok(self)
    }
}

// 默认生产配置和定向测试均不能绕过SDK的WSS连接边界。 / The default production configuration and directional testing cannot bypass the WSS connection boundary of the SDK.
#[test]
fn sdk_platform_rejects_insecure_connections_before_upstream_io() {
    let platform = WssPlatform(DefaultPlatform::new("test".into(), "1".into()));
    for kind in [
        ConnectionType::TcpIpv4,
        ConnectionType::TcpIpv6,
        ConnectionType::TcpDns,
        ConnectionType::WebSocketIpv4 {
            remote_is_localhost: false,
        },
        ConnectionType::WebSocketIpv6 {
            remote_is_localhost: false,
        },
        ConnectionType::WebSocketDns {
            secure: false,
            remote_is_localhost: false,
        },
        ConnectionType::WebRtcIpv4,
        ConnectionType::WebRtcIpv6,
    ] {
        assert!(!platform.supports_connection_type(kind));
    }
    assert!(
        platform.supports_connection_type(ConnectionType::WebSocketDns {
            secure: true,
            remote_is_localhost: false
        })
    );
    for address in [
        Address::TcpDns {
            hostname: "fixture.invalid",
            port: 443,
        },
        Address::WebSocketDns {
            hostname: "fixture.invalid",
            port: 443,
            secure: false,
        },
    ] {
        let mut stream = futures::executor::block_on(platform.connect_stream(address));
        let error = platform
            .read_write_access(Pin::new(&mut stream))
            .err()
            .expect("rejected without DNS");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
    // 构造连接句柄不执行网络；真正DNS/TLS握手仍由同一个smoldot实现完成。 / The construction connection handle does not execute the network; the real DNS/TLS handshake is still completed by the same smoldot implementation.
    for hostname in ["first.invalid", "second.invalid"] {
        let stream = futures::executor::block_on(platform.connect_stream(Address::WebSocketDns {
            hostname,
            port: 443,
            secure: true,
        }));
        assert!(matches!(stream, WssStream::Connected(_)));
    }
}

}

#[path = "bootstrap.rs"]
pub(crate) mod bootstrap;
#[path = "read.rs"]
pub(crate) mod read;
#[path = "rpc.rs"]
pub(crate) mod rpc;
