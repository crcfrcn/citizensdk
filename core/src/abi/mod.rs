//! 实现统一产品C ABI，协调模块接纳、生命周期和类型化链操作。 / Realize unified product C ABI and coordinate module acceptance, lifecycle and typified chain operation.

#[cfg(feature = "chain")]
use std::cell::Cell;
use std::panic::catch_unwind;
use std::panic::AssertUnwindSafe;
use std::ptr;

use crate::chain::AccountId32;
use crate::chain::BlockFinality;
use crate::transaction::ExecutionConclusion;
use crate::chain::ExportedChainState;
use crate::transaction::ExtrinsicWatchEvent;
use crate::chain::Hash32;
use crate::capability::Modules;
use crate::transaction::SignedExtrinsic;
use crate::transaction::UnverifiedReason;
use crate::chain::VerifiedBlockRef;
use crate::chain::MAX_RUNTIME_API_ARGUMENT_BYTES;
use crate::chain::MAX_RUNTIME_API_METHOD_BYTES;
use crate::chain::MAX_STORAGE_BATCH_KEY_BYTES;
use crate::chain::MAX_STORAGE_KEYS_PAGE_LIMIT;
use crate::chain::MAX_STORAGE_KEY_BYTES;
use futures_util::FutureExt;
use futures_util::StreamExt;

pub mod value;

// 同一产品内直接接入原smoldot；这些模块不提供第二套公开门面。 / Directly connected to the original smoldot in the same product; these modules do not provide a second set of public facades.
#[cfg(all(test, feature = "chain"))]
pub(crate) mod account_nonce_contract {
//! 验证类型化账户nonce读取的生命周期和准确best锚点要求。 / Verify the lifecycle and accurate best anchor requirements read by the typed account nonce.

use crate::chain::client::SmoldotProviderConfig;
use crate::chain::client::SmoldotVerifiedChainClient;
use crate::chain::AccountId32;
use crate::chain::AccountNonceSource;
use crate::error::ContractErrorCode;
use crate::chain::FinalizedBlockRef;
use crate::chain::Hash32;
use crate::chain::VerifiedBlockRef;

const CHAIN_SPEC: &str = chains::CN;

fn require_ok<T, E>(result: Result<T, E>, context: &str) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("{context}"),
    }
}

fn require_err<T, E>(result: Result<T, E>, context: &str) -> E {
    match result {
        Err(error) => error,
        Ok(_) => panic!("{context}"),
    }
}

fn assert_nonce_source<T: AccountNonceSource>() {}

#[test]
fn concrete_provider_and_arc_projection_implement_nonce_contract() {
    assert_nonce_source::<SmoldotVerifiedChainClient>();
    let config = require_ok(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, CHAIN_SPEC, "CitizenSDK nonce test", "1.0.0"),
        "bundled chainspec must be valid",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(config),
        "provider runtime must construct",
    );
    let _source = std::sync::Arc::clone(&provider) as std::sync::Arc<dyn AccountNonceSource>;
}

#[test]
fn nonce_reads_require_running_lifecycle_and_a_best_anchor() {
    let config = require_ok(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config, CHAIN_SPEC, "CitizenSDK nonce test", "1.0.0"),
        "bundled chainspec must be valid",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(config),
        "provider runtime must construct",
    );
    let account = AccountId32::from_bytes([0x11; 32]);
    let best = VerifiedBlockRef::best(Hash32::from_bytes([0x22; 32]), 9);
    let not_running = require_err(
        futures::executor::block_on(provider.account_next_index(account, best)),
        "created provider must not return nonce",
    );
    assert_eq!(not_running.code(), ContractErrorCode::NotReady);

    let finalized = FinalizedBlockRef::from_parts(Hash32::from_bytes([0x22; 32]), 9);
    let wrong_finality = require_err(
        futures::executor::block_on(provider.account_next_index(account, finalized.verified())),
        "finalized anchor must not be relabelled as best",
    );
    assert_eq!(wrong_finality.code(), ContractErrorCode::InvalidArgument);
}

}
#[cfg(all(test, feature = "chain"))]
pub(crate) mod lifecycle {
//! 通过真实smoldot验证离线启动、恢复、导出和停止的生命周期基线。 / Verify the offline start, recovery, export and stop lifecycle baseline through real smoldot.

use std::sync::Arc;
use std::time::Instant;

use crate::chain::client::ProviderLifecycle;
use crate::chain::client::SmoldotProviderConfig;
use crate::chain::client::SmoldotVerifiedChainClient;
use crate::chain::ExportedChainState;
use crate::chain::FinalizedBlockRef;
use crate::chain::Hash32;
use crate::transaction::SignedExtrinsic;
use crate::chain::VerifiedChainClient;
use futures::StreamExt;

const CHAIN_SPEC: &str = chains::CN;

const SAMPLE_ROUNDS: usize = 20;

fn offline_chain_spec() -> String {
    let mut spec: serde_json::Value = serde_json::from_str(CHAIN_SPEC).expect("baseline chainspec");
    spec["bootNodes"] = serde_json::json!([]);
    // 同步状态已经内嵌在同一国家文件中。 / The synchronization state is already embedded in the same country file.
    spec.to_string()
}

fn provider() -> Arc<SmoldotVerifiedChainClient> {
    SmoldotVerifiedChainClient::new(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,
            offline_chain_spec(),
            "CitizenSDK offline baseline",
            "1.0.0",
        )
        .expect("baseline provider config"),
    )
    .expect("baseline provider")
}

#[test]
fn offline_start_restore_export_stop_baseline() {
    let mut create_samples = Vec::with_capacity(SAMPLE_ROUNDS);
    let mut start_samples = Vec::with_capacity(SAMPLE_ROUNDS);
    let mut export_sizes = Vec::with_capacity(SAMPLE_ROUNDS);
    let mut stop_samples = Vec::with_capacity(SAMPLE_ROUNDS);
    let mut restore_samples = Vec::with_capacity(SAMPLE_ROUNDS);

    for _ in 0..SAMPLE_ROUNDS {
        let started = Instant::now();
        let provider = provider();
        create_samples.push(started.elapsed().as_nanos());
        assert_eq!(
            provider.lifecycle().expect("created lifecycle"),
            ProviderLifecycle::Created
        );

        let started = Instant::now();
        provider
            .drive(provider.start())
            .expect("baseline executor")
            .expect("offline provider start");
        start_samples.push(started.elapsed().as_nanos());
        assert_eq!(
            provider.lifecycle().expect("running lifecycle"),
            ProviderLifecycle::Running
        );

        let state = provider
            .drive(provider.export_state())
            .expect("baseline export executor")
            .expect("baseline export");
        export_sizes.push(state.database().len());
        assert_eq!(state.identity(), &crate::chain::assets::network("CN").unwrap().config.identity().clone());

        let started = Instant::now();
        provider.stop().expect("offline provider stop");
        stop_samples.push(started.elapsed().as_nanos());
        assert_eq!(
            provider.lifecycle().expect("stopped lifecycle"),
            ProviderLifecycle::Stopped
        );
        // 使用本轮真实导出的数据库恢复另一个真实smoldot实例，保持离线创世身份。 / Use the real exported database of this round to restore another real smoldot instance and maintain the offline creation identity.
        let restored = self::provider();
        let started = Instant::now();
        restored
            .drive(restored.import_state(state))
            .unwrap()
            .unwrap();
        restored.drive(restored.start()).unwrap().unwrap();
        restore_samples.push(started.elapsed().as_nanos());
        assert_eq!(restored.lifecycle().unwrap(), ProviderLifecycle::Running);
        restored.stop().unwrap();
    }

    for (name, samples) in [
        ("create", create_samples),
        ("start", start_samples),
        ("restore", restore_samples),
        ("stop", stop_samples),
    ] {
        let mut sorted = samples;
        sorted.sort_unstable();
        println!("sdk-baseline smoldot_offline operation={name} rounds={SAMPLE_ROUNDS} p50_ns={} p95_ns={} max_ns={} export_bytes={export_sizes:?}",
            sorted[SAMPLE_ROUNDS / 2 - 1], sorted[(SAMPLE_ROUNDS * 95).div_ceil(100) - 1], sorted[SAMPLE_ROUNDS - 1]);
    }
}

#[test]
fn import_and_prestart_watch_keep_existing_fail_closed_lifecycle() {
    let provider = provider();
    let finalized = FinalizedBlockRef::from_parts(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(), 0);
    let state = ExportedChainState::try_new(
        crate::chain::assets::network("CN").unwrap().config.identity().clone(),
        1,
        finalized,
        br#"{"genesisHash":"citizenchain"}"#.to_vec(),
    )
    .expect("baseline imported state");
    let first = futures::executor::block_on(provider.import_state(state.clone()))
        .expect("baseline first import");
    let second = futures::executor::block_on(provider.import_state(state))
        .expect("baseline idempotent import");
    assert_eq!(first.finalized(), finalized);
    assert_eq!(second.finalized(), finalized);

    let extrinsic = SignedExtrinsic::try_new(vec![0x04, 0x84]).expect("baseline extrinsic");
    let mut watch = provider.watch_extrinsic(extrinsic);
    let first = futures::executor::block_on(watch.next());
    assert!(first.is_some_and(|result| result.is_err()));
    assert!(futures::executor::block_on(watch.next()).is_none());

    assert_eq!(
        provider.lifecycle().expect("created lifecycle"),
        ProviderLifecycle::Created
    );
    assert_eq!(
        crate::chain::assets::network("CN").unwrap().config.identity().clone().genesis_hash(),
        Hash32::from_bytes(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash().into_bytes())
    );
}

}
#[cfg(all(test, feature = "chain"))]
#[path = "../../tests/abi/verified.rs"]
pub(crate) mod verified;

pub(crate) mod capability;
#[cfg(feature = "chain")]
pub(crate) mod monitor;
pub(crate) mod error;
pub(crate) mod events;
pub(crate) mod ownership;
pub mod qr;
pub(crate) mod requests;

use crate::abi::value::CitizenSdkStoresV1;
pub mod transaction;
pub mod wallet;

use crate::abi::value::*;

use crate::runtime::Runtime;
use error::clear_last_error;
use error::last_error;
use error::set_last_error;
use error::FfiError;
use error::FfiResult;
use ownership::ResultPayload;

const MAX_ABI_INPUT_BYTES: usize = 16 * 1024 * 1024;

/// Android JNI 创建链实例前初始化系统证书验证器；失败封闭，不允许退回弱化验证。 / Android JNI initializes the system certificate validator before creating a chain instance; the failure is closed, and the weak verification is not allowed to be returned.
#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn citizensdk_android_init_tls(
    raw_env: *mut std::ffi::c_void,
    raw_context: *mut std::ffi::c_void,
) -> i32 {
    ffi_status(|| {
        if raw_env.is_null() || raw_context.is_null() {
            return Err(FfiError::new(
                CitizenSdkErrorCode::InvalidArgument,
                "Android TLS verifier requires JNI environment and Context",
            ));
        }
        // JNI 栈帧与 Context 局部引用只借用于此调用；库内部保存自己的全局引用。 / JNI stack frames and Context local references are only borrowed for this call; save your own global references inside the library.
        let mut env = unsafe { jni::EnvUnowned::from_raw(raw_env.cast()) };
        let outcome = env.with_env(|env| {
            let context = unsafe { jni::objects::JObject::from_raw(env, raw_context.cast()) };
            rustls_platform_verifier::android::init_with_env(env, context)
        });
        match outcome.into_outcome() {
            jni::Outcome::Ok(()) => Ok(()),
            jni::Outcome::Err(_) | jni::Outcome::Panic(_) => Err(FfiError::new(
                CitizenSdkErrorCode::Unavailable,
                "Android TLS verifier initialization failed",
            )),
        }
    })
}

/// 启动诊断只保留固定步骤，不读取 panic 内容、宿主数据或链状态。 / Start the diagnosis only retains fixed steps and does not read panic content, host data or chain status.
#[cfg(feature = "chain")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StartStep {
    Restore,
    Begin,
    PublishBegin,
    ProviderStart,
    Refresh,
    Complete,
    Services,
    PublishComplete,
}

#[cfg(feature = "chain")]
impl StartStep {
    const fn token(self) -> &'static str {
        match self {
            Self::Restore => "RESTORE",
            Self::Begin => "BEGIN",
            Self::PublishBegin => "PUBLISH_BEGIN",
            Self::ProviderStart => "PROVIDER_START",
            Self::Refresh => "REFRESH",
            Self::Complete => "COMPLETE",
            Self::Services => "SERVICES",
            Self::PublishComplete => "PUBLISH_COMPLETE",
        }
    }
}

/// 在原有异步请求 worker 的隔离之内记录最近一步；普通错误原样返回。 / Record the latest step within the isolation of the original asynchronous request worker; return the normal error as it is.
#[cfg(feature = "chain")]
pub(crate) fn diagnose_start<T>(
    step: &Cell<StartStep>,
    converge_panic: impl FnOnce(),
    operation: impl FnOnce() -> FfiResult<T>,
) -> FfiResult<T> {
    let result=catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| {
        // provider 已可能产生副作用；先单向收敛，再把固定阶段送出 JNI。 / The provider may have side effects; first converge in one direction, and then send JNI in the fixed stage.
        let _ = catch_unwind(AssertUnwindSafe(converge_panic));
        Err(FfiError::new(
            CitizenSdkErrorCode::Panic,
            format!("CitizenSDK start panicked at {}", step.get().token()),
        ))
    });
    #[cfg(any(target_os="android",target_os="windows"))]
    if let Err(error)=&result { emit_start_failure(step.get(),error); }
    result
}

// 校验原因只匹配Core固定模板，未知内容统一OTHER；原异常、标识和数据库正文从不进入日志。 / Match only fixed Core templates; never log original errors, identities or database content.
#[cfg(all(feature="chain",any(target_os="android",target_os="windows",test)))]
fn start_failure_line(step:StartStep,error:&FfiError)->String {
    let message=error.message.strip_prefix("integrity: ").unwrap_or(&error.message);
    let reason=match message {
        "public database schema version differs"=>"SCHEMA_VERSION",
        "public database object set differs"=>"SCHEMA_OBJECTS",
        "public database schema differs"=>"SCHEMA_DEFINITION",
        "public database auto-vacuum differs"=>"SCHEMA_VACUUM",
        "public database durability setting differs"=>"SCHEMA_DURABILITY",
        "public database trusted-schema setting differs"=>"SCHEMA_TRUST",
        "persisted chain identity is invalid"=>"STORED_IDENTITY",
        "persisted chain state is invalid"=>"STORED_STATE",
        "ChainIdentityMismatch"=>"CHAIN_IDENTITY",
        "GenesisAnchorMismatch"=>"GENESIS_ANCHOR",
        "FinalizedHeightRegression"=>"FINALIZED_HEIGHT",
        "FinalizedHashConflict"=>"FINALIZED_HASH",
        "StartupAnchorRegression"=>"STARTUP_ANCHOR",
        "ExportAnchorMoved"=>"EXPORT_ANCHOR",
        "ExportEnvelopeMismatch"=>"EXPORT_ENVELOPE",
        "provider identity does not match CitizenChain"=>"PROVIDER_IDENTITY",
        "provider identity changed away from CitizenChain during startup"=>"PROVIDER_IDENTITY",
        "smoldot 解析出的 genesis hash 不是 CitizenChain"=>"GENESIS_IDENTITY",
        "smoldot 未从导入数据库的准确 finalized 锚启动"=>"IMPORTED_ANCHOR",
        "state import receipt changed the finalized anchor"=>"IMPORT_RECEIPT",
        value if value.starts_with("smoldot 拒绝 CitizenChain 配置: ")=>"CHAIN_SPEC",
        _=>"OTHER",
    };
    format!("method=start phase=COMPLETE code={} stage={} point={} reason={reason}",error.code as i32,error.stage as i32,step.token())
}
#[cfg(all(feature="chain",target_os="android"))]
fn emit_start_failure(step:StartStep,error:&FfiError) {
    #[link(name="log")]
    extern "C" {fn __android_log_write(priority:std::ffi::c_int,tag:*const std::ffi::c_char,text:*const std::ffi::c_char)->std::ffi::c_int;}
    if let Ok(line)=std::ffi::CString::new(start_failure_line(step,error)) {
        // SAFETY: 固定标签和闭集记录均为本次调用期间有效、以NUL终止的只读字节。 / Both buffers are live NUL-terminated immutable bytes for this call.
        unsafe {__android_log_write(4,b"CitizenSDK\0".as_ptr().cast(),line.as_ptr());}
    }
}

// Windows原生消费者通过stderr接收同一闭集诊断，写入失败不改变原错误。
// Windows consumers receive the same closed diagnostic; logging cannot replace the original result.
#[cfg(all(feature="chain",target_os="windows"))]
fn emit_start_failure(step:StartStep,error:&FfiError) {
    use std::io::Write;
    let _=writeln!(std::io::stderr().lock(),"CitizenSDK {}",start_failure_line(step,error));
}

/// 平台通道在方法参数解码前接纳准确序号；无业务、设备或网络副作用。 / The platform channel accepts the accurate serial number before decoding the method parameters; there are no business, equipment or network side effects.
#[no_mangle]
pub extern "C" fn citizensdk_accept_request_sequence(
    handle: CitizenSdkHandle,
    request_sequence: u64,
) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.accept_request_sequence(request_sequence))
}

/// 有宿主仓储时先恢复稳定快照；失败先收敛，不进入begin或启动provider。 / When there is a host warehouse, restore the stable snapshot first; if it fails, it will converge first and do not enter begin or start provider.
/// 无宿主仓储时由同一策略直接启动，不执行存储动作。 / When there is no host storage, it is directly started by the same policy and does not perform the storage action.
pub(crate) fn run_start_lifecycle_policy<E>(
    uses_host_services: bool,
    restore: impl FnOnce() -> Result<(), E>,
    converge_restore_failure: impl FnOnce(),
    begin: impl FnOnce() -> Result<(), E>,
    publish_begin: impl FnOnce() -> Result<(), E>,
    provider_start: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    if uses_host_services {
        if let Err(error) = restore() {
            converge_restore_failure();
            return Err(error);
        }
    }
    begin()?;
    publish_begin()?;
    provider_start()
}

/// 按实例已有装配选择持久化导出或provider直接导出。 / Select persistent export or provider direct export according to the existing assembly of the instance.
/// 只执行被选闭包；存储失败不切换路径，不改变公开构造接口的行为。 / Execute only the selected closure; a storage failure must not switch paths or change the public constructor behavior.
pub(crate) fn select_state_export<T, E>(
    uses_host_services: bool,
    provider_export: impl FnOnce() -> Result<T, E>,
    persistent_export: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if uses_host_services {
        persistent_export()
    } else {
        provider_export()
    }
}

/// 按依赖顺序停止；有宿主仓储时先持久化，失败不退订或停止服务。 / Stop in the order of dependency; when there is a host storage, it will be persistent first, and if it fails, it will not unsubscribe or stop the service.
/// 无宿主仓储时只省去持久化，之后使用同一停止顺序。 / When there is no host storage, only persistence is omitted, and then the same stop order is used.
pub(crate) fn run_stop_lifecycle_policy<E>(
    uses_host_services: bool,
    persist: impl FnOnce() -> Result<(), E>,
    unsubscribe: impl FnOnce() -> Result<(), E>,
    stop_products: impl FnOnce() -> Result<(), E>,
    stop_provider: impl FnOnce() -> Result<(), E>,
    mark_stopped: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    if uses_host_services {
        persist()?;
    }
    unsubscribe()?;
    stop_products()?;
    stop_provider()?;
    mark_stopped()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LifecycleAdmissionPolicy {
    Shared,
    Exclusive,
}

/// 有宿主仓储的生命周期请求使用独占准入；无宿主仓储实例保持共享准入。 / Lifecycle with host storage requests to use exclusive access; non-host storage instances maintain shared access.
/// 两者均由实际装配决定，不因运行失败改变。 / Both are determined by the actual assembly and do not change due to operation failure.
const fn lifecycle_admission_policy(uses_host_services: bool) -> LifecycleAdmissionPolicy {
    if uses_host_services {
        LifecycleAdmissionPolicy::Exclusive
    } else {
        LifecycleAdmissionPolicy::Shared
    }
}

#[no_mangle]
pub extern "C" fn citizensdk_abi_version() -> u32 {
    CITIZENSDK_ABI_VERSION
}

/// 国家枚举只读编入目录，不分配实例或设备资源。 / Country enumeration reads only the compiled-in catalog and allocates no instance or device resources.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_networks(buffer:*mut u8,capacity:u64,out_required:*mut u64)->i32 {
    ffi_status(||copy_to_host(crate::chain::assets::countries()?.to_string(),buffer,capacity,out_required))
}
unsafe fn network_input(country:CitizenSdkBytesView,data:CitizenSdkBytesView)->FfiResult<crate::chain::assets::VerifiedAssets> {
    let code=copy_view(country,"country_code",2)?;
    let code=std::str::from_utf8(&code).map_err(|_|FfiError::invalid("国家代码非UTF8"))?;
    let bytes=copy_view(data,"network_config",MAX_ABI_INPUT_BYTES)?;
    crate::chain::assets::verify_network(code,&bytes)
}
/// 完整本地预检不创建provider、数据库、金库或请求句柄。 / Complete local preflight creates no provider, database, vault, or request handle.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_validate_network(country:CitizenSdkBytesView,data:CitizenSdkBytesView,modules:u32,
    buffer:*mut u8,capacity:u64,out_required:*mut u64)->i32 {
    ffi_status(||{
        crate::capability::validate_modules(modules)?;
        let code=copy_view(country,"country_code",2)?;
        let code=std::str::from_utf8(&code).map_err(|_|FfiError::invalid("国家代码非UTF8"))?;
        let bytes=copy_view(data,"network_config",MAX_ABI_INPUT_BYTES)?;
        let network=crate::chain::assets::validate_network(code,&bytes,modules)?;
        copy_to_host(network.config.info().to_string(),buffer,capacity,out_required)
    })
}
#[no_mangle]
pub unsafe extern "C" fn citizensdk_cc58_prefix(country:CitizenSdkBytesView,data:CitizenSdkBytesView,out:*mut u16)->i32 {
    ffi_status(||{require_output(out,"cc58 prefix")?;let n=network_input(country,data)?;ptr::write(out,n.config.cc58_prefix);Ok(())})
}
#[no_mangle]
pub unsafe extern "C" fn citizensdk_instance_scope(handle:CitizenSdkHandle,buffer:*mut u8,capacity:u64,out_required:*mut u64)->i32 {
    ffi_status(||{
        let runtime=ownership::get_instance(handle)?;
        copy_to_host(runtime.engine().storage_scope(),buffer,capacity,out_required)
    })
}

/// 校验账户文本；输出为 NULL 时只校验。 / Check the account text; only check when the output is NULL.
///
/// # # 安全要求 / Safety
/// 输入视图须可读，非空输出须可写。 / The input view must be readable, and the non-empty output must be writeable.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_account_id_decode(
    input: CitizenSdkBytesView,
    output: *mut CitizenSdkAccountId,
) -> i32 {
    decode_account(input, output, 66, str::parse::<AccountId32>)
}

/// # # 安全要求 / Safety
/// 输入视图须可读，输出须可写。 / The input view must be readable and the output must be written.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_cc58_decode(
    country: CitizenSdkBytesView, data: CitizenSdkBytesView,
    input: CitizenSdkBytesView, output: *mut CitizenSdkAccountId,
)->i32 {
    ffi_status(||{
        let network=network_input(country,data)?;
        let bytes=copy_view(input,"address",64)?;
        let text=std::str::from_utf8(&bytes).map_err(|_|FfiError::invalid("地址非UTF8"))?;
        let id=crate::wallet::model::parse_citizen_cc58_address(text,network.config.cc58_prefix)?;
        if !output.is_null(){ptr::write(output,CitizenSdkAccountId{bytes:id.into_bytes()});}
        Ok(())
    })
}

unsafe fn decode_account(
    input: CitizenSdkBytesView,
    output: *mut CitizenSdkAccountId,
    limit: usize,
    decode: impl FnOnce(&str) -> crate::error::ContractResult<AccountId32>,
) -> i32 {
    ffi_status(|| {
        let bytes = copy_view(input, "account", limit)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| FfiError::invalid("账户文本无效"))?;
        let account = decode(text)?;
        if !output.is_null() {
            ptr::write(
                output,
                CitizenSdkAccountId {
                    bytes: account.into_bytes(),
                },
            );
        }
        Ok(())
    })
}

/// # # 安全要求 / Safety
/// 账户须可读，输出缓冲及长度指针遵循公开 C 头的复制合同。 / The account must be readable, and the output buffer and length pointer follow the copy contract of the public C header.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_account_id_encode(
    account: *const CitizenSdkAccountId,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    encode_account(account, buffer, capacity, out_required, |value| {
        value.to_string()
    })
}

/// # # 安全要求 / Safety
/// 账户须可读，输出缓冲及长度指针遵循公开 C 头的复制合同。 / The account must be readable, and the output buffer and length pointer follow the copy contract of the public C header.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_cc58_encode(
    country: CitizenSdkBytesView, data: CitizenSdkBytesView,
    account:*const CitizenSdkAccountId, buffer:*mut u8,capacity:u64,out_required:*mut u64,
)->i32 {
    ffi_status(||{
        let network=network_input(country,data)?;
        let id=AccountId32::from_bytes(copy_fixed_32(account.cast(),"account_id")?);
        copy_to_host(crate::wallet::model::citizen_cc58_address(id,network.config.cc58_prefix),buffer,capacity,out_required)
    })
}

unsafe fn encode_account(
    account: *const CitizenSdkAccountId,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
    encode: impl FnOnce(AccountId32) -> String,
) -> i32 {
    ffi_status(|| {
        let bytes = copy_fixed_32(account.cast(), "account_id")?;
        copy_to_host(
            encode(AccountId32::from_bytes(bytes)),
            buffer,
            capacity,
            out_required,
        )
    })
}

#[no_mangle]
pub extern "C" fn citizensdk_create_options_size() -> u32 {
    std::mem::size_of::<CitizenSdkCreateOptions>() as u32
}

/// 模块校验是无状态操作，平台必须在读取链资产或创建安全资源之前调用。 / Module verification is a stateless operation, and the platform must be called before reading chain assets or creating security resources.
#[no_mangle]
pub extern "C" fn citizensdk_validate_modules(modules: u32) -> i32 {
    ffi_status(|| {
        crate::capability::validate_modules(modules)
            .map(|_| ())
            .map_err(FfiError::from)
    })
}

/// 按固定模块集合创建实例；完整使用与按模块使用共用唯一装配实现。 / Create instances by fixed module collection; complete use and share unique assembly implementation by module use.
///
/// # 安全要求 Options 及每个提供的宿主 vtable 必须可读，输出必须可写。已复制的宿主回调必须存活直到成功销毁。
/// # Safety
/// Options and every supplied host vtable must be readable; output must be
/// writable. Copied host callbacks must live through successful destruction.
/// Rust Store的唯一装配入口；资源调用留到已有请求工作线程。 / The only assembly entrance of Rust Store; the resource call is left to the existing request working thread.
/// # # 安全要求 / Safety
/// 配置及其回调上下文必须存活到成功destroy；所有数据库回调同步完成。 / The configuration and its callback context must survive to successful destroy; all database callbacks must be completed synchronously.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_create(
    options: *const CitizenSdkCreateOptions,
    modules: u32,
    config: *const CitizenSdkStoresV1,
    out_handle: *mut CitizenSdkHandle,
) -> i32 {
    ffi_status(|| {
        let modules = crate::capability::validate_modules(modules)?;
        require_output(out_handle, "out_handle")?;
        let options = read_versioned(options, "create options")?;
        let _ = prepare_network(&options,modules)?;
        let stores = crate::store::sqlite::Stores::new(config)?;
        create_instance(&options, modules, stores, out_handle)
    })
}

unsafe fn prepare_network(options:&CitizenSdkCreateOptions,modules:Modules)->FfiResult<Option<crate::chain::assets::VerifiedAssets>> {
    if modules.bits() & (Modules::CHAIN|Modules::WALLET|Modules::SIGNING)==0 {
        if options.country_code.len!=0 || options.network_config.len!=0 {return Err(FfiError::invalid("纯QR不接收网络配置"));}
        return Ok(None);
    }
    let code=copy_view(options.country_code,"country_code",2)?;
    let code=std::str::from_utf8(&code).map_err(|_|FfiError::invalid("国家代码无效"))?;
    let bytes=copy_view(options.network_config,"network_config",MAX_ABI_INPUT_BYTES)?;
    Ok(Some(crate::chain::assets::validate_network(code,&bytes,modules.bits())?))
}

/// 构造阶段仅复制和校验输入，不调用需要主线程完成的金库或存储回调。 / Construction only copies and validates input; do not invoke vault or storage callbacks that require completion on the main thread.
pub(crate) unsafe fn create_instance(
    options: &CitizenSdkCreateOptions,
    modules: Modules,
    store: crate::store::sqlite::Stores,
    out_handle: *mut CitizenSdkHandle,
) -> FfiResult<()> {
    require_output(out_handle, "out_handle")?;
    crate::capability::validate_modules(modules.bits())?;
    let network=prepare_network(options,modules)?;
    if let Some(network)=network.as_ref() {
        crate::chain::assets::validate_scope(&network.config,&store.scope)?;
    }
    let system_name = optional_utf8(options.system_name, "system_name", "CitizenSDK")?;
    let system_version = optional_utf8(options.system_version, "system_version", "1.0.0")?;
    let handle = crate::abi::ownership::reserve_instance()?;
    let runtime = Runtime::new_with_modules(
        handle,
        network,
        system_name,
        system_version,
        modules,
        store,
    )?;
    crate::abi::ownership::insert_instance(runtime)?;
    ptr::write(out_handle, handle);
    Ok(())
}

/// 纯验签复用既有 sr25519 实现，无实例、金库或链资源，也不开放原始签名密钥。 / Pure signature verification reuses the existing sr25519 implementation without instance, vault, or chain resources, and exposes no raw signing key.
///
/// # 安全 帐户视图和字节视图必须是可读的；out_valid必须是可写的。
/// # Safety
/// Account and byte views must be readable; out_valid must be writable.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_verify_signature(
    account_id: *const CitizenSdkAccountId,
    signature: CitizenSdkBytesView,
    message: CitizenSdkBytesView,
    out_valid: *mut u8,
) -> i32 {
    ffi_status(|| {
        require_output(out_valid, "out_valid")?;
        #[cfg(not(feature = "signing"))]
        {
            let _ = (account_id, signature, message);
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "signing is not compiled into this build",
            ))
        }
        #[cfg(feature = "signing")]
        {
            use {crate::chain::AccountId32, crate::sign::AccountSignature};
            if account_id.is_null() {
                return Err(FfiError::invalid("account_id is null"));
            }
            let signer_account_id = AccountId32::from_bytes(ptr::read(account_id).bytes);
            let signature = AccountSignature::from_wire(&copy_view(signature, "signature", 5261)?)?;
            let message = copy_view(message, "message", MAX_ABI_INPUT_BYTES)?;
            let valid = crate::sign::verify(signer_account_id, message, signature)?;
            ptr::write(out_valid, u8::from(valid));
            Ok(())
        }
    })
}

#[no_mangle]
/// 在实例的请求和结果全部排空之后销毁实例。 / Destroys an instance after its requests and results have been drained.
///
/// # 安全 `handle`必须是此库返回的值，并且不得是 被另一个主机线程同时销毁。
/// # Safety
/// `handle` must be a value returned by this library and must not be
/// concurrently destroyed by another host thread.
pub unsafe extern "C" fn citizensdk_destroy(handle: CitizenSdkHandle) -> i32 {
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.shutdown()?;
        // 关闭流程已经拒绝全部未完成请求或结果，并等待回调结束。只有经过该提交点，拆卸才可丢弃此实例拥有的未提交恢复词会话。
        // Shutdown has already rejected every outstanding request/result and
        // joined callbacks. Only after that commit point may teardown discard
        // uncommitted recovery-phrase sessions owned by this instance.
        wallet::drop_prepared_for_owner(handle);
        transaction::drop_prepared_for_owner(handle);
        #[cfg(feature = "qr")]
        qr::drop_sessions_for_owner(handle);
        crate::abi::ownership::remove_instance(handle, &runtime)
    })
}

#[no_mangle]
/// 安装、替换或清除每个实例事件回调。 / Installs, replaces, or clears the per-instance event callback.
///
/// # 安全要求 非空回调不得跨 C 边界展开栈。其 `context` 必须保持有效，直到回调替换或清除成功返回。
/// # Safety
/// A non-null callback must not unwind across the C boundary. Its `context`
/// must remain valid until callback replacement/clear returns successfully.
pub unsafe extern "C" fn citizensdk_set_event_callback(
    handle: CitizenSdkHandle,
    callback: CitizenSdkEventCallback,
    context: *mut std::ffi::c_void,
) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.set_event_callback(callback, context))
}

#[no_mangle]
/// 将当前十功能快照复制到主机内存中。 / Copies the current ten-capability snapshot to host memory.
///
/// # 安全 `out_snapshot`必须是可写的，并且最初必须包含记录的 `struct_size`和`abi_version`值。
/// # Safety
/// `out_snapshot` must be writable and must initially contain the documented
/// `struct_size` and `abi_version` values.
pub unsafe extern "C" fn citizensdk_get_capabilities(
    handle: CitizenSdkHandle,
    out_snapshot: *mut CitizenSdkCapabilitySnapshot,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_snapshot, "capability snapshot")?;
        let runtime = crate::abi::ownership::get_instance(handle)?;
        let snapshot = capability::snapshot_to_abi(&runtime.capability_snapshot()?);
        ptr::write(out_snapshot, snapshot);
        Ok(())
    })
}

#[no_mangle]
/// 将当前的引擎生命周期复制到主机内存。 / Copies the current Engine lifecycle discriminant to host memory.
///
/// # 安全 `out_lifecycle`必须是一个`u32`的可写的。
/// # Safety
/// `out_lifecycle` must be writable for one `u32`.
pub unsafe extern "C" fn citizensdk_get_lifecycle(
    handle: CitizenSdkHandle,
    out_lifecycle: *mut u32,
) -> i32 {
    ffi_status(|| {
        require_output(out_lifecycle, "out_lifecycle")?;
        let lifecycle = crate::abi::ownership::get_instance(handle)?.engine().lifecycle()?;
        ptr::write(
            out_lifecycle,
            capability::lifecycle_to_abi(lifecycle) as u32,
        );
        Ok(())
    })
}

#[no_mangle]
/// 启动提供商驱动的能力变化监控。 / Starts provider-driven capability change monitoring.
///
/// # 安全 `handle`必须是实时的，并且之前注册的回调/上下文 它必须保持有效，直到取消订阅成功。
/// # Safety
/// `handle` must be live, and the callback/context previously registered for
/// it must remain valid until unsubscription succeeds.
pub unsafe extern "C" fn citizensdk_subscribe_capability_changes(handle: CitizenSdkHandle) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.subscribe_capability_changes())
}

#[no_mangle]
/// 停止能力更改监控并加入其监控线程。 / Stops capability change monitoring and joins its monitor thread.
///
/// # 安全 `handle`必须是实时的，不得同时销毁。 一个电话来自 实例回调被`BUSY`安全拒绝。
/// # Safety
/// `handle` must be live and must not be concurrently destroyed. A call from
/// the instance callback is safely rejected with `BUSY`.
pub unsafe extern "C" fn citizensdk_unsubscribe_capability_changes(
    handle: CitizenSdkHandle,
) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.stop_capability_subscription())
}

#[no_mangle]
/// 接受异步提供程序/引擎启动。 / Accepts asynchronous provider/Engine startup.
///
/// # 安全要求 `out_request_id` 必须足以写入一个请求标识符；已登记回调及 context 必须保持有效直至完成。
/// # Safety
/// `out_request_id` must be writable for one request identifier. The
/// registered callback/context must remain valid through completion.
pub unsafe extern "C" fn citizensdk_start(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            accept_and_write_lifecycle(runtime, out_request_id, |runtime, _, _| {
                let step = Cell::new(if runtime.uses_host_services() {
                    StartStep::Restore
                } else {
                    StartStep::Begin
                });
                diagnose_start(
                    &step,
                    || runtime.converge_failed_start(),
                    || {
                        // 有宿主仓储时必须先恢复，再开始provider启动； / When there is a host storage, it must be restored first, and then start the provider startup;
                        // 无宿主仓储实例不执行存储动作。 / No host storage instance does not perform storage operations.
                        run_start_lifecycle_policy(
                            runtime.uses_host_services(),
                            || -> FfiResult<()> {
                                step.set(StartStep::Restore);
                                match runtime.drive(runtime.engine().restore_state_from_store()) {
                                    Ok(Ok(_)) => Ok(()),
                                    Ok(Err(error)) => Err(error.into()),
                                    Err(error) => Err(error),
                                }
                            },
                            // provider 导入后 CAS 失败时，实例已经进入不可逆的 StartFailed；provider 之前的校验错误仍保留 Created。发布准确生命周期，不替换其原始原因。
                            // A provider import followed by failed CAS is already one-way
                            // StartFailed; a pre-provider validation error remains Created.
                            // Publish either exact lifecycle without replacing its cause.
                            || runtime.converge_failed_start(),
                            || {
                                step.set(StartStep::Begin);
                                runtime
                                    .engine()
                                    .begin_provider_start()
                                    .map_err(FfiError::from)
                            },
                            || {
                                step.set(StartStep::PublishBegin);
                                runtime.publish_capabilities()?;
                                runtime.publish_lifecycle()
                            },
                            || -> FfiResult<()> {
                                step.set(StartStep::ProviderStart);
                                match runtime.provider()?.drive(runtime.provider()?.start()) {
                                    Ok(Ok(())) => Ok(()),
                                    Ok(Err(error)) | Err(error) => {
                                        runtime.converge_failed_start();
                                        Err(error.into())
                                    }
                                }
                            },
                        )?;

                        // 状态刷新是启动验证的一部分。 曾经的提供者 开始有副作用，每次以后的失败都会趋同于 停止提供商和单向引擎StartFailed状态。
                        // Status refresh is part of startup validation. Once provider
                        // start has had side effects, every later failure converges to a
                        // stopped provider and one-way Engine StartFailed state.
                        step.set(StartStep::Refresh);
                        if let Err(error) = runtime.refresh_provider_capabilities() {
                            runtime.converge_failed_start();
                            return Err(error);
                        }

                        step.set(StartStep::Complete);
                        match runtime.drive(runtime.engine().complete_provider_start()) {
                            Ok(Ok(_)) => {}
                            Ok(Err(error)) => {
                                runtime.converge_failed_start();
                                return Err(error.into());
                            }
                            Err(error) => {
                                runtime.converge_failed_start();
                                return Err(error);
                            }
                        }

                        // `complete_provider_start` 通过 Engine 生命周期准入门应用已采样的 provider 就绪状态。
                        // `complete_provider_start` applies the already sampled provider
                        // readiness through the Engine lifecycle gate.
                        step.set(StartStep::Services);
                        if let Err(error) = runtime.start_product_services() {
                            runtime.converge_failed_start();
                            return Err(error);
                        }
                        step.set(StartStep::PublishComplete);
                        if let Err(error) = runtime
                            .publish_capabilities()
                            .and_then(|_| runtime.publish_lifecycle())
                        {
                            // 自有 monitor 已启动；末尾事件入队失败也必须排空，不能留后台孤儿。 / The owned monitor has started; drain even if the final event cannot be queued, leaving no orphaned background task.
                            runtime.converge_failed_start();
                            return Err(error);
                        }
                        Ok(ResultPayload::Empty)
                    },
                )
            })
        })
    }
}

#[no_mangle]
/// 接受异步提供程序/引擎关闭。 / Accepts asynchronous provider/Engine shutdown.
///
/// # 安全要求 `out_request_id` 必须足以写入一个请求标识符；已登记回调及 context 必须保持有效直至完成。
/// # Safety
/// `out_request_id` must be writable for one request identifier. The
/// registered callback/context must remain valid through completion.
pub unsafe extern "C" fn citizensdk_stop(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            accept_and_write_lifecycle(runtime, out_request_id, |runtime, request_id, _| {
                // 宿主组合的正常停止在全部 provider 和服务依赖仍存活时，持久化一份准确导出快照。直接 destroy 刻意不是正常停止持久化 API。
                // A host-composed graceful stop persists one exact exported
                // snapshot while every provider/service dependency is still live.
                // Direct destroy is intentionally not a graceful persistence API.
                run_stop_lifecycle_policy(
                    runtime.uses_host_services(),
                    || -> FfiResult<()> {
                        runtime
                            .drive(runtime.engine().persist_state_before_stop())?
                            .map(|_| ())
                            .map_err(FfiError::from)
                    },
                    || {
                        if runtime.uses_host_services() {
                            runtime.stop_capability_subscription_for_exclusive_request(request_id)
                        } else {
                            runtime.stop_capability_subscription()
                        }
                    },
                    // 任何已组合的产品 history/background 服务必须先 stop + drain； / Any combined product history/background service must first stop + drain;
                    // provider 是依赖图中最后停止的一层。 / Provider is the last stop layer in the dependent diagram.
                    || runtime.stop_product_services(),
                    || runtime.provider()?.stop().map_err(FfiError::from),
                    || {
                        runtime
                            .engine()
                            .mark_provider_stopped()
                            .map_err(FfiError::from)
                    },
                )?;
                runtime.publish_capabilities()?;
                runtime.publish_lifecycle()?;
                Ok(ResultPayload::Empty)
            })
        })
    }
}

#[no_mangle]
/// 请求取消待处理的可取消操作。 / Requests cancellation of a pending cancellable operation.
///
/// # 安全 `handle`和`request_id`必须来自此库，不得 与销毁拥有实例同时使用。
/// # Safety
/// `handle` and `request_id` must originate from this library and must not be
/// used concurrently with destruction of the owning instance.
pub unsafe extern "C" fn citizensdk_cancel_request(
    handle: CitizenSdkHandle,
    request_id: CitizenSdkRequestId,
) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.request_cancel(request_id))
}

#[no_mangle]
/// 接受异步提供商准备刷新。 / Accepts an asynchronous provider readiness refresh.
///
/// # 安全要求 `out_request_id` 必须足以写入一个请求标识符；已登记回调及 context 必须保持有效直至完成。
/// # Safety
/// `out_request_id` must be writable for one request identifier. The
/// registered callback/context must remain valid through completion.
pub unsafe extern "C" fn citizensdk_refresh_capabilities(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        accept_and_write(runtime, out_request_id, |runtime, _, _| {
            let _ = runtime.refresh_provider_capabilities()?;
            Ok(ResultPayload::Empty)
        })
    })
}

#[no_mangle]
/// 接受非同步验证的最佳头查询。 / Accepts an asynchronous verified best-head query.
///
/// # 安全要求 `out_request_id` 必须足以写入一个请求标识符；已登记回调及 context 必须保持有效直至完成。
/// # Safety
/// `out_request_id` must be writable for one request identifier. The
/// registered callback/context must remain valid through completion.
pub unsafe extern "C" fn citizensdk_get_best_head(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            accept_and_write(runtime, out_request_id, |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let block = runtime.drive(runtime.engine().best_head())??;
                Ok(ResultPayload::Block(block))
            })
        })
    }
}

#[no_mangle]
/// 接受异步验证的最终标题查询。 / Accepts an asynchronous verified finalized-head query.
///
/// # 安全要求 `out_request_id` 必须足以写入一个请求标识符；已登记回调及 context 必须保持有效直至完成。
/// # Safety
/// `out_request_id` must be writable for one request identifier. The
/// registered callback/context must remain valid through completion.
pub unsafe extern "C" fn citizensdk_get_finalized_head(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            accept_and_write(runtime, out_request_id, |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let block = runtime.drive(runtime.engine().finalized_head())??;
                Ok(ResultPayload::Block(block.into()))
            })
        })
    }
}

#[no_mangle]
/// 接受一个相干类型的光节点同步快照。 / Accepts one coherent typed light-node synchronization snapshot.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_get_sync_status(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        accept_and_write(runtime, out_request_id, |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let status = runtime.drive(runtime.engine().chain_sync_status())??;
            Ok(ResultPayload::ChainSyncStatus(status))
        })
    })
}

#[no_mangle]
/// 通过经过验证的最终确定的规范祖先来解决一个高度。 / Resolves one height through the verified finalized canonical ancestry.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_get_finalized_block_at(
    handle: CitizenSdkHandle,
    number: u64,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let block = runtime.drive(runtime.engine().finalized_block_at(number))??;
            Ok(ResultPayload::Block(block.into()))
        })
    })
}

#[no_mangle]
/// 将一个呼叫者提供的哈希/高度验证为最终的规范块。 / Verifies one caller-supplied hash/height as a finalized canonical block.
///
/// # 安全 `hash_32`必须是可读的32字节，`out_request_id`必须是可写的。
/// # Safety
/// `hash_32` must be readable for 32 bytes and `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_resolve_finalized_block(
    handle: CitizenSdkHandle,
    hash_32: *const u8,
    number: u64,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        let hash = Hash32::from_bytes(copy_fixed_32(hash_32, "block hash")?);
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let block = runtime.drive(runtime.engine().resolve_finalized_block(hash, number))??;
            Ok(ResultPayload::Block(block.into()))
        })
    })
}

#[no_mangle]
/// 读取一个精确验证块的哈希绑定标头。 / Reads a hash-bound header for one exact verified block.
///
/// # 安全 `block`必须是可读和版本化的；`out_request_id`必须是可写的。
/// # Safety
/// `block` must be readable and versioned; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_get_block_header_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        let block = block_from_abi(read_versioned(block, "block")?)?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let header = runtime.drive(runtime.engine().block_header_at(block))??;
            Ok(ResultPayload::BlockHeader(header))
        })
    })
}

#[no_mangle]
/// 读取一个经过验证的精确块的有序不透明外在。 / Reads ordered opaque extrinsics for one exact verified block.
///
/// # 安全 `block`必须是可读和版本化的；`out_request_id`必须是可写的。
/// # Safety
/// `block` must be readable and versioned; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_get_block_body_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        let block = block_from_abi(read_versioned(block, "block")?)?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let body = runtime.drive(runtime.engine().block_body_at(block))??;
            Ok(ResultPayload::BlockBody(body))
        })
    })
}

#[no_mangle]
/// 在一个精确的最终块上读取原始`System.Events`字节。 / Reads raw `System.Events` bytes at one exact finalized block.
///
/// # 安全 `block`必须是可读和版本化的；`out_request_id`必须是可写的。
/// # Safety
/// `block` must be readable and versioned; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_get_system_events_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        let block = block_from_abi(read_versioned(block, "block")?)?
            .require_finalized()
            .map_err(FfiError::from)?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let events = runtime.drive(runtime.engine().finalized_system_events_at(block))??;
            Ok(ResultPayload::Storage(events))
        })
    })
}

#[no_mangle]
/// 解码完整 System.Events 字节；轻节点已验证锚点由调用此纯编解码入口的 SDK 读取层核对。 / Decode the complete System.Events byte; the light node has verified that the anchor point is checked by the SDK reading layer that calls this pure code and decoding entrance.
///
/// # # 安全要求 / Safety
/// 两个输入在本调用期间可读，out_required 和提供的输出缓冲区可写。 / Two inputs are readable during this call, out_required and the output buffer provided are writable.
pub unsafe extern "C" fn citizensdk_decode_system_events(
    metadata: CitizenSdkBytesView,
    events: CitizenSdkBytesView,
    output: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let metadata = copy_view(metadata, "runtime metadata", 8 * 1024 * 1024)?;
            let events = copy_view(events, "System.Events", MAX_ABI_INPUT_BYTES)?;
            let decoded = crate::chain::codec::decode_system_events(&metadata, &events)?;
            copy_to_host(decoded, output, capacity, out_required)
        })
    }
    #[cfg(not(feature = "chain"))]
    {
        let _ = (metadata, events, output, capacity, out_required);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含链事件",
            ))
        })
    }
}

#[no_mangle]
/// 对完整 SCALE extrinsic 字节计算公民链交易哈希。 / CitizenChain transaction hash calculation for the complete SCALE extrinsic byte.
///
/// # # 安全要求 / Safety
/// extrinsic 在本调用期间可读，out_hash_32 至少可写 32 字节。 / Extrinsic is readable during this call, and out_hash_32 can write at least 32 bytes.
pub unsafe extern "C" fn citizensdk_hash_extrinsic(
    extrinsic: CitizenSdkBytesView,
    out_hash_32: *mut u8,
) -> i32 {
    ffi_status(|| {
        require_output(out_hash_32, "out_hash_32")?;
        let bytes = copy_view(extrinsic, "extrinsic", 64 * 1024 * 1024)?;
        if bytes.is_empty() {
            return Err(FfiError::invalid("extrinsic is empty"));
        }
        let hash = crate::chain::blake2b::<32>(&bytes);
        ptr::copy_nonoverlapping(hash.as_ptr(), out_hash_32, hash.len());
        Ok(())
    })
}

#[no_mangle]
/// 接受精确块验证的存储查询。 / Accepts an exact-block verified storage query.
///
/// # 安全要求 `block` 必须指向可读的带版本区块引用，`key` 在声明长度内必须可读，`out_request_id` 必须可写。
/// # Safety
/// `block` must point to a readable versioned block reference, `key` must be
/// readable for its declared length, and `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_get_storage_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    key: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let block = block_from_abi(read_versioned(block, "block")?)?;
            let key = copy_view(key, "storage key", MAX_STORAGE_KEY_BYTES)?;
            if key.is_empty() {
                return Err(FfiError::invalid("storage key must not be empty"));
            }
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let value = runtime.drive(runtime.engine().storage_at(block, key))??;
                Ok(ResultPayload::Storage(value))
            })
        })
    }
}

#[no_mangle]
/// 接受有界精确块验证的存储批处理查询。 / Accepts a bounded exact-block verified storage batch query.
///
/// # 安全要求 `block` 和 `keys[0..key_count]` 必须可读；每个 key 视图在声明长度内必须可读；`out_request_id` 必须可写。
/// # Safety
/// `block` and `keys[0..key_count]` must be readable; every key view must be
/// readable for its declared length; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_get_storage_batch_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    keys: *const CitizenSdkBytesView,
    key_count: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let block = block_from_abi(read_versioned(block, "block")?)?;
            if key_count == 0 || key_count > 1024 || keys.is_null() {
                return Err(FfiError::invalid(
                    "storage batch must contain between 1 and 1024 keys",
                ));
            }
            let views = std::slice::from_raw_parts(keys, key_count as usize);
            let mut copied = Vec::with_capacity(views.len());
            let mut total = 0_usize;
            for (index, view) in views.iter().copied().enumerate() {
                let key = copy_view(view, &format!("storage key {index}"), MAX_STORAGE_KEY_BYTES)?;
                if key.is_empty() {
                    return Err(FfiError::invalid("storage keys must not be empty"));
                }
                total = total
                    .checked_add(key.len())
                    .ok_or_else(|| FfiError::invalid("storage batch is too large"))?;
                if total > MAX_STORAGE_BATCH_KEY_BYTES {
                    return Err(FfiError::invalid("storage batch is too large"));
                }
                copied.push(key);
            }
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let values = runtime.drive(runtime.engine().storage_batch_at(block, copied))??;
                Ok(ResultPayload::StorageBatch(values))
            })
        })
    }
}

#[no_mangle]
/// 读取准确最终块上的一页有界不透明存储键。 / Reads one bounded page of opaque storage keys at an exact finalized block.
///
/// # 安全 `block`、前缀/开始视图和`out_request_id`必须满足他们的普通ABI合同。
/// # Safety
/// `block`, prefix/start views and `out_request_id` must satisfy their ordinary ABI contracts.
pub unsafe extern "C" fn citizensdk_get_storage_keys_paged(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    prefix: CitizenSdkBytesView,
    has_start_key: u8,
    start_key: CitizenSdkBytesView,
    limit: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        let block = block_from_abi(read_versioned(block, "block")?)?
            .require_finalized()
            .map_err(FfiError::from)?;
        let prefix = copy_view(prefix, "storage key prefix", MAX_STORAGE_KEY_BYTES)?;
        if prefix.is_empty() || limit == 0 || limit > MAX_STORAGE_KEYS_PAGE_LIMIT {
            return Err(FfiError::invalid(
                "storage keys page requires a non-empty prefix and limit 1..1000",
            ));
        }
        let start_key = match has_start_key {
            0 => {
                if start_key.len != 0 {
                    return Err(FfiError::invalid(
                        "absent storage start key must have zero length",
                    ));
                }
                None
            }
            1 => {
                let value = copy_view(start_key, "storage start key", MAX_STORAGE_KEY_BYTES)?;
                if value.is_empty() {
                    return Err(FfiError::invalid("storage start key must not be empty"));
                }
                Some(value)
            }
            _ => return Err(FfiError::invalid("has_start_key must be 0 or 1")),
        };
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let keys = runtime.drive(
                runtime
                    .engine()
                    .storage_keys_paged(block, prefix, start_key, limit),
            )??;
            Ok(ResultPayload::StorageBatch(
                keys.into_iter().map(Some).collect(),
            ))
        })
    })
}

#[no_mangle]
/// 在精确的验证块上执行一个有界的不透明运行时API呼叫。 / Executes one bounded opaque Runtime API call at an exact verified block.
///
/// # 安全 所有指针/观点必须满足其普通的ABI合同。
/// # Safety
/// All pointers/views must satisfy their ordinary ABI contracts.
pub unsafe extern "C" fn citizensdk_call_runtime_api(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    method: CitizenSdkBytesView,
    arguments: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    return ffi_status(|| {
        Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            "chain is not compiled into this build",
        ))
    });
    #[cfg(feature = "chain")]
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        let block = block_from_abi(read_versioned(block, "block")?)?;
        let method = String::from_utf8(copy_view(
            method,
            "runtime API method",
            MAX_RUNTIME_API_METHOD_BYTES,
        )?)
        .map_err(|_| FfiError::invalid("runtime API method must be UTF-8"))?;
        let arguments = copy_view(
            arguments,
            "runtime API arguments",
            MAX_RUNTIME_API_ARGUMENT_BYTES,
        )?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let output =
                runtime.drive(runtime.engine().call_runtime_api(block, method, arguments))??;
            Ok(ResultPayload::Storage(Some(output)))
        })
    })
}

#[no_mangle]
/// 接受精确块运行时版本和元数据查询。 / Accepts an exact-block runtime-version and metadata query.
///
/// # 安全 `block`必须指向可读版本化的块引用和 `out_request_id`必须为一个请求标识符写。
/// # Safety
/// `block` must point to a readable versioned block reference and
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_get_runtime_context_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let block = block_from_abi(read_versioned(block, "block")?)?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let context = runtime.drive(runtime.engine().runtime_context_at(block))??;
                Ok(ResultPayload::RuntimeContext(context))
            })
        })
    }
}

#[no_mangle]
/// 接受已签署的外在文件的提交。 / Accepts submission of an already signed extrinsic.
///
/// # 安全 `extrinsic`必须是可读的，其声明的长度和 `out_request_id`必须为一个请求标识符写。
/// # Safety
/// `extrinsic` must be readable for its declared length and
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_submit_extrinsic(
    handle: CitizenSdkHandle,
    extrinsic: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let extrinsic = signed_extrinsic(extrinsic)?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let submitted =
                    runtime.drive(runtime.engine().submit_signed_extrinsic(extrinsic))??;
                Ok(ResultPayload::Hash(submitted.hash()))
            })
        })
    }
}

#[no_mangle]
/// 接受观看已签名的外在。 / Accepts watching of an already signed extrinsic.
///
/// # 安全 `extrinsic`必须因其声明的长度而可读，`out_request_id` 必须是可写的，回调/上下文必须通过终端保持有效 完成或取消。
/// # Safety
/// `extrinsic` must be readable for its declared length, `out_request_id`
/// must be writable, and callback/context must remain valid through terminal
/// completion or cancellation.
pub unsafe extern "C" fn citizensdk_watch_extrinsic(
    handle: CitizenSdkHandle,
    extrinsic: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let extrinsic = signed_extrinsic(extrinsic)?;
            accept_and_write_watch(
                runtime,
                out_request_id,
                move |runtime, request_id, cancellation| {
                    runtime.refresh_provider_capabilities()?;
                    let mut stream = runtime.engine().watch_signed_extrinsic(extrinsic)?;
                    futures_executor::block_on(async {
                        let cancellation = cancellation
                            .ok_or_else(|| {
                                FfiError::internal("watch cancellation channel is missing")
                            })?
                            .fuse();
                        futures_util::pin_mut!(cancellation);
                        loop {
                            futures_util::select! {
                                event = stream.next().fuse() => match event {
                                    Some(Ok(event)) => {
                                        let terminal = watch_is_terminal(&event);
                                        runtime.publish_watch_update(request_id, event)?;
                                        if terminal {
                                            return Ok(ResultPayload::Empty);
                                        }
                                    }
                                    Some(Err(error)) => return Err(error.into()),
                                    None => return Err(FfiError::new(
                                        CitizenSdkErrorCode::Unavailable,
                                        "extrinsic watch ended without a terminal event",
                                    )),
                                },
                                _ = cancellation => return Err(FfiError::new(
                                    CitizenSdkErrorCode::Cancelled,
                                    "extrinsic watch was cancelled",
                                )),
                            }
                        }
                    })
                },
            )
        })
    }
}

#[no_mangle]
/// 在精确的区块上接受以证明为导向的执行结果验证。 / Accepts proof-oriented execution outcome verification at an exact block.
///
/// # 安全 `block`、`extrinsic`，以及`submitted_hash`的32字节必须是 可读；`out_request_id`必须是可写的。
/// # Safety
/// `block`, `extrinsic`, and exactly 32 bytes at `submitted_hash` must be
/// readable; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_verify_transaction_at(
    handle: CitizenSdkHandle,
    block: *const CitizenSdkBlockRef,
    extrinsic: CitizenSdkBytesView,
    submitted_hash: *const u8,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let block = block_from_abi(read_versioned(block, "block")?)?;
            let extrinsic = signed_extrinsic(extrinsic)?;
            let submitted_hash = copy_fixed_32(submitted_hash, "submitted_hash")?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let conclusion = runtime.drive(runtime.engine().verify_transaction_at(
                    block,
                    extrinsic,
                    Hash32::from_bytes(submitted_hash),
                ))??;
                Ok(ResultPayload::Execution(conclusion))
            })
        })
    }
}

#[no_mangle]
/// 接受锚定于验证最终性的提供商状态的导出。 / Accepts export of provider state anchored to verified finality.
///
/// # 安全要求 `out_request_id` 必须足以写入一个请求标识符；已登记回调及 context 必须保持有效直至完成。
/// # Safety
/// `out_request_id` must be writable for one request identifier. The
/// registered callback/context must remain valid through completion.
pub unsafe extern "C" fn citizensdk_export_state(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            accept_and_write(runtime, out_request_id, |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let state = select_state_export(
                    runtime.uses_host_services(),
                    || runtime.drive(runtime.engine().export_state()),
                    || runtime.drive(runtime.engine().export_and_persist_state()),
                )??;
                Ok(ResultPayload::ExportedState(state))
            })
        })
    }
}

#[no_mangle]
/// 接受有界链数据库快照的启动前导入。 / Accepts a pre-start import of a bounded chain database snapshot.
///
/// # 安全 `finalized`必须指向可读版本化的最终引用， `database`必须以其声明的长度是可读的，并且 `out_request_id`必须是可写的。
/// # Safety
/// `finalized` must point to a readable versioned finalized reference,
/// `database` must be readable for its declared length, and
/// `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_import_state(
    handle: CitizenSdkHandle,
    finalized: *const CitizenSdkBlockRef,
    format_version: u32,
    database: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "chain is not compiled into this build",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            runtime.provider()?;
            let finalized = block_from_abi(read_versioned(finalized, "finalized block")?)?
                .require_finalized()?;
            let database = copy_view(database, "chain database", 256 * 1024)?;
            let state = ExportedChainState::try_new(
                runtime.engine().network_identity()?,
                format_version,
                finalized,
                database,
            )?;
            accept_and_write_lifecycle(runtime, out_request_id, move |runtime, _, _| {
                let receipt = runtime.drive(runtime.engine().import_state(state))??;
                Ok(ResultPayload::Block(receipt.finalized().into()))
            })
        })
    }
}

#[no_mangle]
/// 将稳定的结果元数据复制到版本化的输出结构中。 / Copies stable result metadata to a versioned output structure.
///
/// # 安全 `out_info`必须是可写的，并且最初必须包含记录的 `struct_size`和`abi_version`值。
/// # Safety
/// `out_info` must be writable and must initially contain the documented
/// `struct_size` and `abi_version` values.
pub unsafe extern "C" fn citizensdk_result_get_info(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkResultInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "result info")?;
        ptr::write(out_info, ownership::get(result)?.info());
        Ok(())
    })
}

#[no_mangle]
/// 复制由现成失败结果保留的独立于产品的阶段。 / Copies the product-independent stage retained by a ready failed result.
///
/// # 安全 `out_stage`必须是可写的。 成功的结果没有失败的阶段。
/// # Safety
/// `out_stage` must be writable. Successful results do not have a failure stage.
pub unsafe extern "C" fn citizensdk_result_get_failure_stage(
    result: CitizenSdkResultHandle,
    out_stage: *mut CitizenSdkFailureStage,
) -> i32 {
    ffi_status(|| {
        if out_stage.is_null() {
            return Err(FfiError::invalid("failure stage output is null"));
        }
        let owned = ownership::get(result)?;
        let stage = owned.failure_stage.ok_or_else(|| {
            FfiError::new(
                CitizenSdkErrorCode::InvalidState,
                "successful result does not have a failure stage",
            )
        })?;
        ptr::write(out_stage, stage);
        Ok(())
    })
}

#[no_mangle]
/// 复制或大小-查询由结果拥有的UTF-8诊断程序。 / Copies or size-queries the UTF-8 diagnostic owned by a result.
///
/// # 安全 `out_required`必须是可写的。 对于副本，`buffer`必须是可写的 至少`capacity`字节；对于大小查询，使用零容量的空值。
/// # Safety
/// `out_required` must be writable. For a copy, `buffer` must be writable for
/// at least `capacity` bytes; for a size query use null with zero capacity.
pub unsafe extern "C" fn citizensdk_result_copy_error_message(
    result: CitizenSdkResultHandle,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        copy_to_host(
            &ownership::get(result)?.message,
            buffer,
            capacity,
            out_required,
        )
    })
}

#[no_mangle]
/// 将块引用结果复制到版本化的输出结构中。 / Copies a block-reference result into a versioned output structure.
///
/// # 安全 `out_block`必须是可写的，并且最初必须包含记录的 `struct_size`和`abi_version`值。
/// # Safety
/// `out_block` must be writable and must initially contain the documented
/// `struct_size` and `abi_version` values.
pub unsafe extern "C" fn citizensdk_result_get_block_ref(
    result: CitizenSdkResultHandle,
    out_block: *mut CitizenSdkBlockRef,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_block, "block result")?;
        let owned = ownership::get(result)?;
        let ResultPayload::Block(block) = owned.payload else {
            return Err(wrong_result("block reference"));
        };
        ptr::write(out_block, block_to_abi(block));
        Ok(())
    })
}

#[no_mangle]
/// 复制一个相干光节点同步快照。 / Copies one coherent light-node synchronization snapshot.
///
/// # 安全 `out_info`必须是可写的，并且使用支持的ABI前缀初始化。
/// # Safety
/// `out_info` must be writable and initialized with the supported ABI prefix.
pub unsafe extern "C" fn citizensdk_result_get_sync_status(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkChainSyncStatusInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "chain sync status info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::ChainSyncStatus(status) = owned.payload else {
            return Err(wrong_result("chain sync status"));
        };
        ptr::write(
            out_info,
            CitizenSdkChainSyncStatusInfo {
                struct_size: std::mem::size_of::<CitizenSdkChainSyncStatusInfo>() as u32,
                abi_version: CITIZENSDK_ABI_VERSION,
                peer_count: status.peer_count(),
                is_syncing: u8::from(status.is_syncing()),
                is_usable: u8::from(status.is_usable()),
                reserved: [0; 6],
                best: block_to_abi(status.best()),
                finalized: block_to_abi(status.finalized().into()),
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 复制经过验证的标题描述符及其完整的SCALE摘要字节。 / Copies a verified header descriptor and its complete SCALE Digest bytes.
///
/// # 安全 `out_info`和`out_required`必须是可写的。 对于副本，`digest_buffer`必须是可写的 至少`digest_capacity`字节。
/// # Safety
/// `out_info` and `out_required` must be writable. For a copy, `digest_buffer` must be writable
/// for at least `digest_capacity` bytes.
pub unsafe extern "C" fn citizensdk_result_get_block_header(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkBlockHeaderInfo,
    digest_buffer: *mut u8,
    digest_capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "block header info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::BlockHeader(header) = owned.payload else {
            return Err(wrong_result("block header"));
        };
        copy_to_host(
            header.digest(),
            digest_buffer,
            digest_capacity,
            out_required,
        )?;
        ptr::write(
            out_info,
            CitizenSdkBlockHeaderInfo {
                struct_size: std::mem::size_of::<CitizenSdkBlockHeaderInfo>() as u32,
                abi_version: CITIZENSDK_ABI_VERSION,
                block: block_to_abi(header.block()),
                parent_hash: header.parent_hash().into_bytes(),
                state_root: header.state_root().into_bytes(),
                extrinsics_root: header.extrinsics_root().into_bytes(),
                digest_len: header.digest().len() as u64,
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 复制有序不透明块体的固定宽度信息。 / Copies fixed-width information for an ordered opaque block body.
///
/// # 安全 `out_info`必须是可写的，并且使用支持的ABI前缀初始化。
/// # Safety
/// `out_info` must be writable and initialized with the supported ABI prefix.
pub unsafe extern "C" fn citizensdk_result_get_block_body_info(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkBlockBodyInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "block body info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::BlockBody(body) = owned.payload else {
            return Err(wrong_result("block body"));
        };
        let extrinsic_count = u32::try_from(body.extrinsics().len())
            .map_err(|_| FfiError::internal("block body extrinsic count exceeds u32"))?;
        let total_bytes = body
            .extrinsics()
            .iter()
            .try_fold(0_u64, |total, extrinsic| {
                let length = u64::try_from(extrinsic.len())
                    .map_err(|_| FfiError::internal("block body extrinsic length exceeds u64"))?;
                total
                    .checked_add(length)
                    .ok_or_else(|| FfiError::internal("block body length exceeds u64"))
            })?;
        ptr::write(
            out_info,
            CitizenSdkBlockBodyInfo {
                struct_size: std::mem::size_of::<CitizenSdkBlockBodyInfo>() as u32,
                abi_version: CITIZENSDK_ABI_VERSION,
                block: block_to_abi(body.block()),
                extrinsic_count,
                reserved: 0,
                total_bytes,
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 副本或尺寸查询一个从块体订购的不透明外在物。 / Copies or size-queries one ordered opaque extrinsic from a block body.
///
/// # 安全 `out_required`必须是可写的。 对于副本，`buffer`必须是`capacity`字节的可写的。
/// # Safety
/// `out_required` must be writable. For a copy, `buffer` must be writable for `capacity` bytes.
pub unsafe extern "C" fn citizensdk_result_copy_block_body_extrinsic(
    result: CitizenSdkResultHandle,
    index: u32,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        let owned = ownership::get(result)?;
        let ResultPayload::BlockBody(body) = owned.payload else {
            return Err(wrong_result("block body"));
        };
        let extrinsic = body
            .extrinsics()
            .get(index as usize)
            .ok_or_else(|| FfiError::invalid("block body extrinsic index is out of range"))?;
        copy_to_host(extrinsic, buffer, capacity, out_required)
    })
}

#[no_mangle]
/// 复制或大小-查询可选的存储值结果。 / Copies or size-queries an optional storage-value result.
///
/// # 安全 `out_present`和`out_required`必须是可写的。 一份副本，`buffer` 必须至少可以写`capacity`字节。
/// # Safety
/// `out_present` and `out_required` must be writable. For a copy, `buffer`
/// must be writable for at least `capacity` bytes.
pub unsafe extern "C" fn citizensdk_result_copy_storage(
    result: CitizenSdkResultHandle,
    out_present: *mut u8,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        require_output(out_present, "out_present")?;
        let owned = ownership::get(result)?;
        let ResultPayload::Storage(value) = owned.payload else {
            return Err(wrong_result("storage value"));
        };
        ptr::write(out_present, u8::from(value.is_some()));
        copy_to_host(
            value.as_deref().unwrap_or_default(),
            buffer,
            capacity,
            out_required,
        )
    })
}

#[no_mangle]
/// 复制存储批次结果中的项目数量。 / Copies the number of items in a storage-batch result.
///
/// # 安全 `out_count`必须是一个`u32`的可写的。
/// # Safety
/// `out_count` must be writable for one `u32`.
pub unsafe extern "C" fn citizensdk_result_get_storage_batch_count(
    result: CitizenSdkResultHandle,
    out_count: *mut u32,
) -> i32 {
    ffi_status(|| {
        require_output(out_count, "out_count")?;
        let owned = ownership::get(result)?;
        let ResultPayload::StorageBatch(values) = owned.payload else {
            return Err(wrong_result("storage batch"));
        };
        let count = u32::try_from(values.len())
            .map_err(|_| FfiError::internal("storage batch result is too large"))?;
        ptr::write(out_count, count);
        Ok(())
    })
}

#[no_mangle]
/// 复制或大小-询问一个可选的存储批次项目。 / Copies or size-queries one optional storage-batch item.
///
/// # 安全 `out_present`和`out_required`必须是可写的。 一份副本，`buffer` 必须至少可以写`capacity`字节。
/// # Safety
/// `out_present` and `out_required` must be writable. For a copy, `buffer`
/// must be writable for at least `capacity` bytes.
pub unsafe extern "C" fn citizensdk_result_copy_storage_batch_item(
    result: CitizenSdkResultHandle,
    index: u32,
    out_present: *mut u8,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        require_output(out_present, "out_present")?;
        let owned = ownership::get(result)?;
        let ResultPayload::StorageBatch(values) = owned.payload else {
            return Err(wrong_result("storage batch"));
        };
        let value = values
            .get(index as usize)
            .ok_or_else(|| FfiError::invalid("storage batch index is out of range"))?;
        ptr::write(out_present, u8::from(value.is_some()));
        copy_to_host(
            value.as_deref().unwrap_or_default(),
            buffer,
            capacity,
            out_required,
        )
    })
}

#[no_mangle]
/// 复制运行时上下文元数据及其版本化的固定宽度描述符。 / Copies runtime context metadata and its versioned fixed-width descriptor.
///
/// # 安全 `out_info`和`out_required`必须是可写的；`out_info`必须包含一个 支持的前缀。 对于副本，`metadata_buffer`必须符合其容量。
/// # Safety
/// `out_info` and `out_required` must be writable; `out_info` must contain a
/// supported prefix. For a copy, `metadata_buffer` must fit its capacity.
pub unsafe extern "C" fn citizensdk_result_get_runtime_context(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkRuntimeContextInfo,
    metadata_buffer: *mut u8,
    metadata_capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "runtime context info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::RuntimeContext(context) = owned.payload else {
            return Err(wrong_result("runtime context"));
        };
        copy_to_host(
            context.metadata(),
            metadata_buffer,
            metadata_capacity,
            out_required,
        )?;
        ptr::write(
            out_info,
            CitizenSdkRuntimeContextInfo {
                struct_size: std::mem::size_of::<CitizenSdkRuntimeContextInfo>() as u32,
                abi_version: CITIZENSDK_ABI_VERSION,
                block: block_to_abi(context.block()),
                spec_version: context.version().spec_version(),
                transaction_version: context.version().transaction_version(),
                metadata_len: context.metadata().len() as u64,
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 复制32字节哈希结果。 / Copies a 32-byte hash result.
///
/// # 安全 `out_hash`必须精确写32字节。
/// # Safety
/// `out_hash` must be writable for exactly 32 bytes.
pub unsafe extern "C" fn citizensdk_result_get_hash(
    result: CitizenSdkResultHandle,
    out_hash: *mut u8,
) -> i32 {
    ffi_status(|| {
        require_output(out_hash, "out_hash")?;
        let owned = ownership::get(result)?;
        let ResultPayload::Hash(hash) = owned.payload else {
            return Err(wrong_result("hash"));
        };
        ptr::copy_nonoverlapping(hash.as_bytes().as_ptr(), out_hash, 32);
        Ok(())
    })
}

#[no_mangle]
/// 复制一个以证明为导向的执行结论。 / Copies a proof-oriented execution conclusion.
///
/// # 安全 `out_info`必须是可写的，并且最初必须包含记录的 `struct_size`和`abi_version`值。
/// # Safety
/// `out_info` must be writable and must initially contain the documented
/// `struct_size` and `abi_version` values.
pub unsafe extern "C" fn citizensdk_result_get_execution(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkExecutionInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "execution info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::Execution(conclusion) = owned.payload else {
            return Err(wrong_result("execution conclusion"));
        };
        ptr::write(out_info, execution_to_abi(&conclusion));
        Ok(())
    })
}

#[no_mangle]
/// 复制一个外在观察事件结果。 / Copies one extrinsic-watch event result.
///
/// # 安全 `out_info`必须是可写的，并且最初必须包含记录的 `struct_size`和`abi_version`值。
/// # Safety
/// `out_info` must be writable and must initially contain the documented
/// `struct_size` and `abi_version` values.
pub unsafe extern "C" fn citizensdk_result_get_watch_event(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkWatchEventInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "watch event info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::Watch(event) = owned.payload else {
            return Err(wrong_result("watch event"));
        };
        ptr::write(out_info, watch_to_abi(&event));
        Ok(())
    })
}

#[no_mangle]
/// 复制或大小查询导出的提供商数据库和描述符。 / Copies or size-queries an exported provider database and descriptor.
///
/// # 安全 `out_info`和`out_required`必须是可写的；`out_info`必须包含一个 支持的前缀。 对于副本，`database_buffer`必须符合其容量。
/// # Safety
/// `out_info` and `out_required` must be writable; `out_info` must contain a
/// supported prefix. For a copy, `database_buffer` must fit its capacity.
pub unsafe extern "C" fn citizensdk_result_get_exported_state(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkExportedStateInfo,
    database_buffer: *mut u8,
    database_capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "exported state info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::ExportedState(state) = owned.payload else {
            return Err(wrong_result("exported state"));
        };
        copy_to_host(
            state.database(),
            database_buffer,
            database_capacity,
            out_required,
        )?;
        ptr::write(
            out_info,
            CitizenSdkExportedStateInfo {
                struct_size: std::mem::size_of::<CitizenSdkExportedStateInfo>() as u32,
                abi_version: CITIZENSDK_ABI_VERSION,
                format_version: state.format_version(),
                reserved: 0,
                finalized: block_to_abi(state.finalized().into()),
                database_len: state.database().len() as u64,
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 将一个拥有所有权的结果恰好释放一次。 / Releases one owned result exactly once.
///
/// # 安全 `result`必须是此库发出的非零结果句柄。 使命感 同一句柄允许同时使用此功能，但只有一个 呼叫者成功。
/// # Safety
/// `result` must be a nonzero result handle emitted by this library. Calling
/// this function concurrently for the same handle is permitted, but only one
/// caller succeeds.
pub unsafe extern "C" fn citizensdk_result_release(result: CitizenSdkResultHandle) -> i32 {
    ffi_status(|| {
        let owned = ownership::get(result)?;
        let runtime = crate::abi::ownership::get_instance(owned.owner)?;
        let _released = ownership::release(result)?;
        runtime.result_released();
        Ok(())
    })
}

#[no_mangle]
/// 复制或大小查询此线程的最后一个同步 ABI 诊断程序。 / Copies or size-queries this thread's last synchronous ABI diagnostic.
///
/// # 安全 `out_required`必须是可写的。 对于副本，`buffer`必须是可写的 至少`capacity`字节；对于大小查询，使用零容量的空值。
/// # Safety
/// `out_required` must be writable. For a copy, `buffer` must be writable for
/// at least `capacity` bytes; for a size query use null with zero capacity.
pub unsafe extern "C" fn citizensdk_last_error_copy(
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| {
        let value = last_error();
        copy_to_host(value.as_bytes(), buffer, capacity, out_required)
    })) {
        Ok(Ok(())) => CitizenSdkErrorCode::Ok.as_i32(),
        Ok(Err(error)) => error.code.as_i32(),
        Err(_) => CitizenSdkErrorCode::Panic.as_i32(),
    }
}

pub(crate) fn ffi_status(operation: impl FnOnce() -> FfiResult<()>) -> i32 {
    match crate::abi::error::catch_native_panic(operation) {
        Ok(Ok(())) => {
            clear_last_error();
            CitizenSdkErrorCode::Ok.as_i32()
        }
        Ok(Err(error)) => {
            set_last_error(&error);
            error.code.as_i32()
        }
        Err(_) => {
            let error = FfiError::new(CitizenSdkErrorCode::Panic, "CitizenSDK ABI panicked");
            set_last_error(&error);
            error.code.as_i32()
        }
    }
}

pub(crate) unsafe fn accept_and_write<F>(
    runtime: std::sync::Arc<Runtime>,
    out_request_id: *mut CitizenSdkRequestId,
    operation: F,
) -> FfiResult<()>
where
    F: FnOnce(
            &std::sync::Arc<Runtime>,
            CitizenSdkRequestId,
            Option<requests::RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    require_output(out_request_id, "out_request_id")?;
    let request_id = requests::accept(runtime, false, operation)?;
    ptr::write(out_request_id, request_id);
    Ok(())
}

pub(crate) unsafe fn accept_and_write_exclusive<F>(
    runtime: std::sync::Arc<Runtime>,
    out_request_id: *mut CitizenSdkRequestId,
    operation: F,
) -> FfiResult<()>
where
    F: FnOnce(
            &std::sync::Arc<Runtime>,
            CitizenSdkRequestId,
            Option<requests::RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    require_output(out_request_id, "out_request_id")?;
    let request_id = requests::accept_exclusive(runtime, operation)?;
    ptr::write(out_request_id, request_id);
    Ok(())
}

pub(crate) unsafe fn accept_and_write_lifecycle<F>(
    runtime: std::sync::Arc<Runtime>,
    out_request_id: *mut CitizenSdkRequestId,
    operation: F,
) -> FfiResult<()>
where
    F: FnOnce(
            &std::sync::Arc<Runtime>,
            CitizenSdkRequestId,
            Option<requests::RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    match lifecycle_admission_policy(runtime.uses_host_services()) {
        LifecycleAdmissionPolicy::Shared => {
            // SAFETY：从这个助手的呼叫者合同转发。 / SAFETY: forwarded from this helper's caller contract.
            unsafe { accept_and_write(runtime, out_request_id, operation) }
        }
        LifecycleAdmissionPolicy::Exclusive => {
            // SAFETY：从这个助手的呼叫者合同转发。 / SAFETY: forwarded from this helper's caller contract.
            unsafe { accept_and_write_exclusive(runtime, out_request_id, operation) }
        }
    }
}

pub(crate) unsafe fn accept_and_write_watch<F>(
    runtime: std::sync::Arc<Runtime>,
    out_request_id: *mut CitizenSdkRequestId,
    operation: F,
) -> FfiResult<()>
where
    F: FnOnce(
            &std::sync::Arc<Runtime>,
            CitizenSdkRequestId,
            Option<requests::RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    require_output(out_request_id, "out_request_id")?;
    let request_id = requests::accept_watch(runtime, operation)?;
    ptr::write(out_request_id, request_id);
    Ok(())
}

pub(crate) unsafe fn read_versioned<T: Copy>(pointer: *const T, name: &str) -> FfiResult<T> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} is null")));
    }
    validate_versioned_prefix(pointer.cast::<u8>(), std::mem::size_of::<T>(), name)?;
    Ok(ptr::read(pointer))
}

pub(crate) unsafe fn validate_output_versioned<T>(pointer: *mut T, name: &str) -> FfiResult<()> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} output is null")));
    }
    validate_versioned_prefix(pointer.cast::<u8>(), std::mem::size_of::<T>(), name)
}

pub(crate) unsafe fn validate_versioned_prefix(
    pointer: *const u8,
    expected_size: usize,
    name: &str,
) -> FfiResult<()> {
    let struct_size = ptr::read_unaligned(pointer.cast::<u32>()) as usize;
    let abi_version = ptr::read_unaligned(pointer.add(4).cast::<u32>());
    if struct_size < expected_size {
        return Err(FfiError::invalid(format!(
            "{name} struct_size is too small"
        )));
    }
    if abi_version != CITIZENSDK_ABI_VERSION {
        return Err(FfiError::new(
            CitizenSdkErrorCode::Unsupported,
            format!("{name} ABI version is unsupported"),
        ));
    }
    Ok(())
}

pub(crate) unsafe fn require_output<T>(pointer: *mut T, name: &str) -> FfiResult<()> {
    if pointer.is_null() {
        Err(FfiError::invalid(format!("{name} is null")))
    } else {
        Ok(())
    }
}

pub(crate) unsafe fn copy_view(
    view: CitizenSdkBytesView,
    name: &str,
    maximum: usize,
) -> FfiResult<Vec<u8>> {
    let len = usize::try_from(view.len)
        .map_err(|_| FfiError::invalid(format!("{name} length is too large")))?;
    if len > maximum {
        return Err(FfiError::invalid(format!("{name} exceeds its size limit")));
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if view.data.is_null() {
        return Err(FfiError::invalid(format!("{name} data is null")));
    }
    Ok(std::slice::from_raw_parts(view.data, len).to_vec())
}

pub(crate) unsafe fn optional_utf8(
    view: CitizenSdkBytesView,
    name: &str,
    default: &str,
) -> FfiResult<String> {
    let bytes = copy_view(view, name, 1024)?;
    if bytes.is_empty() {
        return Ok(default.to_owned());
    }
    String::from_utf8(bytes).map_err(|_| FfiError::invalid(format!("{name} is not UTF-8")))
}

pub(crate) unsafe fn copy_fixed_32(pointer: *const u8, name: &str) -> FfiResult<[u8; 32]> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} is null")));
    }
    let mut output = [0_u8; 32];
    ptr::copy_nonoverlapping(pointer, output.as_mut_ptr(), output.len());
    Ok(output)
}

pub(crate) unsafe fn copy_to_host(
    bytes: impl AsRef<[u8]>,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> FfiResult<()> {
    require_output(out_required, "out_required")?;
    let bytes = bytes.as_ref();
    ptr::write(out_required, bytes.len() as u64);
    let capacity =
        usize::try_from(capacity).map_err(|_| FfiError::invalid("output capacity is too large"))?;
    if bytes.is_empty() {
        return Ok(());
    }
    if buffer.is_null() && capacity == 0 {
        return Ok(());
    }
    if buffer.is_null() || capacity < bytes.len() {
        return Err(FfiError::invalid("output buffer is null or too small"));
    }
    ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    Ok(())
}

pub(crate) fn signed_extrinsic(view: CitizenSdkBytesView) -> FfiResult<SignedExtrinsic> {
    // SAFETY：每个导出的呼叫者已经对视图负责 指针有效性；此助手在异步执行前复制它。
    // SAFETY: every exported caller is already responsible for the view's
    // pointer validity; this helper copies it before asynchronous execution.
    let bytes = unsafe { copy_view(view, "signed extrinsic", MAX_ABI_INPUT_BYTES)? };
    SignedExtrinsic::try_new(bytes).map_err(Into::into)
}

pub(crate) fn block_from_abi(block: CitizenSdkBlockRef) -> FfiResult<VerifiedBlockRef> {
    let hash = Hash32::from_bytes(block.hash);
    match block.finality {
        value if value == CitizenSdkFinality::Best as u32 => {
            Ok(VerifiedBlockRef::best(hash, block.number))
        }
        value if value == CitizenSdkFinality::Finalized as u32 => {
            Ok(VerifiedBlockRef::finalized(hash, block.number))
        }
        _ => Err(FfiError::invalid("block finality is invalid")),
    }
}

pub(crate) fn block_to_abi(block: VerifiedBlockRef) -> CitizenSdkBlockRef {
    CitizenSdkBlockRef {
        struct_size: std::mem::size_of::<CitizenSdkBlockRef>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        hash: block.hash().into_bytes(),
        number: block.number(),
        finality: match block.finality() {
            BlockFinality::Best => CitizenSdkFinality::Best,
            BlockFinality::Finalized => CitizenSdkFinality::Finalized,
        } as u32,
        reserved: 0,
    }
}

pub(crate) fn watch_is_terminal(event: &ExtrinsicWatchEvent) -> bool {
    matches!(
        event,
        ExtrinsicWatchEvent::Finalized { .. }
            | ExtrinsicWatchEvent::Invalid
            | ExtrinsicWatchEvent::Usurped { .. }
    )
}

pub(crate) fn watch_to_abi(event: &ExtrinsicWatchEvent) -> CitizenSdkWatchEventInfo {
    let mut output = CitizenSdkWatchEventInfo {
        struct_size: std::mem::size_of::<CitizenSdkWatchEventInfo>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        status: 0,
        peer_count: 0,
        has_block: 0,
        has_replacement_hash: 0,
        reserved: [0; 6],
        block: CitizenSdkBlockRef::default(),
        replacement_hash: [0; 32],
    };
    match event {
        ExtrinsicWatchEvent::Ready => output.status = CitizenSdkWatchStatus::Ready as u32,
        ExtrinsicWatchEvent::Broadcast { peer_count } => {
            output.status = CitizenSdkWatchStatus::Broadcast as u32;
            output.peer_count = *peer_count;
        }
        ExtrinsicWatchEvent::Future => output.status = CitizenSdkWatchStatus::Future as u32,
        ExtrinsicWatchEvent::InBlock { block } => {
            output.status = CitizenSdkWatchStatus::InBlock as u32;
            output.has_block = 1;
            output.block = block_to_abi(*block);
        }
        ExtrinsicWatchEvent::Finalized { block } => {
            output.status = CitizenSdkWatchStatus::Finalized as u32;
            output.has_block = 1;
            output.block = block_to_abi((*block).into());
        }
        ExtrinsicWatchEvent::Retracted { block } => {
            output.status = CitizenSdkWatchStatus::Retracted as u32;
            output.has_block = 1;
            output.block = block_to_abi(*block);
        }
        ExtrinsicWatchEvent::FinalityTimeout { block } => {
            output.status = CitizenSdkWatchStatus::FinalityTimeout as u32;
            if let Some(block) = block {
                output.has_block = 1;
                output.block = block_to_abi(*block);
            }
        }
        ExtrinsicWatchEvent::Dropped => output.status = CitizenSdkWatchStatus::Dropped as u32,
        ExtrinsicWatchEvent::Invalid => output.status = CitizenSdkWatchStatus::Invalid as u32,
        ExtrinsicWatchEvent::Usurped { replacement_hash } => {
            output.status = CitizenSdkWatchStatus::Usurped as u32;
            output.has_replacement_hash = 1;
            output.replacement_hash = replacement_hash.into_bytes();
        }
    }
    output
}

pub(crate) fn execution_to_abi(conclusion: &ExecutionConclusion) -> CitizenSdkExecutionInfo {
    let mut output = CitizenSdkExecutionInfo {
        struct_size: std::mem::size_of::<CitizenSdkExecutionInfo>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        status: 0,
        reason_or_dispatch_variant: 0,
        has_block: 0,
        has_extrinsic_index: 0,
        has_module: 0,
        reserved: [0; 5],
        block: CitizenSdkBlockRef::default(),
        extrinsic_index: 0,
        pallet_index: 0,
        error_index: 0,
        reserved_tail: [0; 2],
    };
    match conclusion {
        ExecutionConclusion::Success {
            block,
            extrinsic_index,
        } => {
            output.status = CitizenSdkExecutionStatus::Success as u32;
            output.has_block = 1;
            output.has_extrinsic_index = 1;
            output.block = block_to_abi(*block);
            output.extrinsic_index = *extrinsic_index;
        }
        ExecutionConclusion::Failed {
            block,
            extrinsic_index,
            failure,
        } => {
            output.status = CitizenSdkExecutionStatus::Failed as u32;
            output.reason_or_dispatch_variant = failure.variant() as u32;
            output.has_block = 1;
            output.has_extrinsic_index = 1;
            output.block = block_to_abi(*block);
            output.extrinsic_index = *extrinsic_index;
            if let Some(module) = failure.module() {
                output.has_module = 1;
                output.pallet_index = module.pallet_index();
                output.error_index = module.error_index();
            }
        }
        ExecutionConclusion::Unverified {
            block,
            extrinsic_index,
            reason,
        } => {
            output.status = CitizenSdkExecutionStatus::Unverified as u32;
            output.reason_or_dispatch_variant = unverified_reason(*reason);
            if let Some(block) = block {
                output.has_block = 1;
                output.block = block_to_abi(*block);
            }
            if let Some(index) = extrinsic_index {
                output.has_extrinsic_index = 1;
                output.extrinsic_index = *index;
            }
        }
    }
    output
}

const fn unverified_reason(reason: UnverifiedReason) -> u32 {
    match reason {
        UnverifiedReason::TargetBlockUnavailable => 1,
        UnverifiedReason::RuntimeContextUnavailable => 2,
        UnverifiedReason::MetadataDecodeFailed => 3,
        UnverifiedReason::BlockBodyUnavailable => 4,
        UnverifiedReason::ExtrinsicHashMismatch => 5,
        UnverifiedReason::ExtrinsicNotFound => 6,
        UnverifiedReason::MultipleExtrinsicMatches => 7,
        UnverifiedReason::SystemEventsUnavailable => 8,
        UnverifiedReason::SystemEventsMalformed => 9,
        UnverifiedReason::OutcomeEventMissing => 10,
        UnverifiedReason::OutcomeEventAmbiguous => 11,
        UnverifiedReason::ProviderFailure => 12,
    }
}

pub(crate) fn wrong_result(expected: &str) -> FfiError {
    FfiError::invalid(format!("result does not contain {expected}"))
}

#[cfg(test)]
#[path = "../../tests/abi/lifecycle.rs"]
pub(crate) mod tests;

/// 按值发送函数固定存活至detach或destroy完成；事件通过VM全局post复制，不借用栈指针。 / Send functions by value and survive to detach or destroy to complete; events are copied through VM global post without borrowing stack pointers.
/// # # 安全要求 / Safety
/// callback和post必须是有效函数并存活至接收端真实卸载；port必须属于该VM。 / Callback and post must be valid functions and survive to the real unloading of the receiver; port must belong to the VM.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_attach(
    handle: CitizenSdkHandle,
    callback: crate::abi::value::ValueCallback,
    post: crate::abi::value::Post,
    port: i64,
) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.attach_value_callback(callback, post, port))
}
/// job只在当前调用线程同步执行；内部仍调用原有类型化C ABI，不另行解释业务。 / Job is only executed synchronously in the current call thread; the original typed C ABI is still called internally, and the business is not explained separately.
/// # # 安全要求 / Safety
/// job及context必须在本次同步调用期间有效，回调不能抛异常或保留借用输入。 / Job and context must be valid during this synchronous call, and callbacks cannot throw exceptions or retain borrowed input.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_invoke(
    handle: CitizenSdkHandle,
    job: Option<unsafe extern "C" fn(*mut std::ffi::c_void) -> i32>,
    context: *mut std::ffi::c_void,
) -> i32 {
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.ensure_value_callback()?;
        let job = job.ok_or_else(|| FfiError::invalid("foreign request job missing"))?;
        crate::abi::events::scope(handle, || {
            let code = job(context);
            if code == 0 {
                Ok(())
            } else {
                Err(FfiError::new(
                    crate::abi::value::decode_host_error_code(code)
                        .unwrap_or(crate::abi::value::CitizenSdkErrorCode::Internal),
                    "native request rejected",
                ))
            }
        })
    })
}

/// 撤销接收端并请求取消其真实在途操作；不提前释放认证借用，不触发回退。 / Revoke the receiving end and request to cancel its real in-way operation; do not release the authentication loan in advance, and do not trigger the return.
/// # # 安全要求 / Safety
/// 绑定须在此调用成功前保有登记的发送函数和VM，不得先卸载其代码。 / Binding must retain the registered sending function and VM before this call is successful, and its code must not be uninstalled first.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_detach(handle: CitizenSdkHandle) -> i32 {
    ffi_status(|| crate::abi::ownership::get_instance(handle)?.detach_value_callback())
}

#[no_mangle]
pub unsafe extern "C" fn citizensdk_storage_open(country:CitizenSdkBytesView,data:CitizenSdkBytesView,root:CitizenSdkBytesView,
    isolated:u8,modules:u32,out_handle:*mut u64)->i32 {
    ffi_status(||{
        require_output(out_handle,"storage handle")?;
        if isolated>1 {return Err(FfiError::invalid("存储隔离标记无效"));}
        crate::capability::validate_modules(modules)?;
        if modules & (Modules::CHAIN|Modules::WALLET|Modules::SIGNING)==0 {return Err(FfiError::invalid("纯QR不创建存储空间"));}
        let code=copy_view(country,"country_code",2)?;
        let code=std::str::from_utf8(&code).map_err(|_|FfiError::invalid("国家代码无效"))?;
        let bytes=copy_view(data,"network_config",MAX_ABI_INPUT_BYTES)?;
        let network=crate::chain::assets::validate_network(code,&bytes,modules)?;
        let path=copy_view(root,"storage_root",16384)?;
        let path=std::str::from_utf8(&path).map_err(|_|FfiError::invalid("存储路径非UTF8"))?;
        let id=crate::store::sqlite::open_storage(&network.config,path,isolated!=0)?;
        ptr::write(out_handle,id);Ok(())
    })
}
#[no_mangle]
pub unsafe extern "C" fn citizensdk_storage_info(handle:u64,buffer:*mut u8,capacity:u64,out_required:*mut u64)->i32 {
    ffi_status(||copy_to_host(crate::store::sqlite::storage_info(handle)?.to_string(),buffer,capacity,out_required))
}
#[no_mangle]
pub extern "C" fn citizensdk_storage_close(handle:u64)->i32 {ffi_status(||crate::store::sqlite::close_storage(handle))}

#[no_mangle]
pub unsafe extern "C" fn citizensdk_storage_field(handle:u64,field:u32,buffer:*mut u8,capacity:u64,out_required:*mut u64)->i32 {
    ffi_status(||{let info=crate::store::sqlite::storage_info(handle)?;let value=match field {
        1=>info["path"].as_str().unwrap_or("").to_owned(),
        2=>info["scope"].as_str().unwrap_or("").to_owned(),
        3=>if info["legacy"]==true {String::new()} else {info["scope"].as_str().unwrap_or("").replace('/',"_")},
        _=>return Err(FfiError::invalid("空间字段无效")),
    };copy_to_host(value,buffer,capacity,out_required)})
}
