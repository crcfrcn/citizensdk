//! 接纳并执行异步Core请求，管理取消、资源专用队列及完成事件。 / Accept and execute asynchronous Core requests, manage cancellations, resource-specific queues and completion events.

use std::cell::Cell;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;

use crate::abi::error::FfiError;
use crate::abi::error::FfiResult;
use crate::abi::ownership::ResultPayload;
use crate::abi::value::CitizenSdkErrorCode;
use crate::abi::value::CitizenSdkRequestId;
use crate::runtime::Runtime;

pub type RequestCancellation = futures_channel::oneshot::Receiver<()>;

const SHORT_WORKER_COUNT: usize = 4;
const WATCH_WORKER_COUNT: usize = 4;
const QUEUE_CAPACITY: usize = 64;

type RequestOperation = Box<
    dyn FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
>;

struct StandardRequestJob {
    runtime: Arc<Runtime>,
    request_id: CitizenSdkRequestId,
    cancellation: Option<RequestCancellation>,
    operation: RequestOperation,
}

enum RequestJob {
    Standard(StandardRequestJob),
    /// 私有查看阶段自行收敛；不把阶段返回误作整个 UI 生命周期完成。 / The private viewing stage converges itself; do not mistakenly complete the stage return as the whole UI lifecycle.
    PrivateView(Box<dyn FnOnce() + Send + 'static>),
}

struct RequestExecutor {
    sender: mpsc::SyncSender<RequestJob>,
}

static SHORT_EXECUTOR: OnceLock<Result<RequestExecutor, String>> = OnceLock::new();
static CATALOG_EXECUTOR: OnceLock<Result<RequestExecutor, String>> = OnceLock::new();
static WATCH_EXECUTOR: OnceLock<Result<RequestExecutor, String>> = OnceLock::new();

pub fn accept<F>(
    runtime: Arc<Runtime>,
    cancellable: bool,
    operation: F,
) -> FfiResult<CitizenSdkRequestId>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    let executor = short_executor()?;
    accept_on(runtime, cancellable, false, false, operation, executor)
}

/// 仅当没有早期异步请求时，才接受生命周期操作 优秀，然后阻止每个新的异步请求，直到完成。
/// Accepts a lifecycle operation only when no earlier asynchronous request is
/// outstanding, then blocks every new asynchronous request until completion.
pub fn accept_exclusive<F>(
    runtime: Arc<Runtime>,
    operation: F,
) -> FfiResult<CitizenSdkRequestId>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    let executor = short_executor()?;
    accept_on(runtime, false, true, false, operation, executor)
}

/// 通过独立有界池受理长期链观察，确保原始观察和高层钱包终态观察无法耗尽生命周期、有限读取、状态变更或提交所需的全部 worker。
/// Accept a long-lived chain watch on a separate bounded pool so raw watches
/// and high-level wallet terminal observation can never consume every worker
/// needed by lifecycle, finite reads, state mutation, or submit.
pub fn accept_watch<F>(runtime: Arc<Runtime>, operation: F) -> FfiResult<CitizenSdkRequestId>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    let executor = watch_executor()?;
    accept_on(runtime, true, false, false, operation, executor)
}

/// 钱包目录独占两个有界worker，不与网络请求或用户认证共用可占满的队列。 / The wallet directory monopolizes two bounded workers and does not share full queues with network requests or user authentication.
pub(crate) fn accept_catalog<F>(
    runtime: Arc<Runtime>,
    operation: F,
) -> FfiResult<CitizenSdkRequestId>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    let executor = CATALOG_EXECUTOR
        .get_or_init(|| start_executor(2, "citizensdk-catalog"))
        .as_ref()
        .map_err(|message| FfiError::internal(message.clone()))?;
    accept_on(runtime, true, false, true, operation, executor)
}

/// 只记录固定步骤；panic载荷、账户、秘密与请求参数永不进入诊断。 / Only record fixed steps; panic payload, account, secret and request parameters will never enter the diagnosis.
#[derive(Clone, Copy)]
pub(crate) enum RequestPoint {
    Admission,
    LocalRead,
    ResultReady,
}
impl RequestPoint {
    const fn token(self) -> &'static str {
        match self {
            Self::Admission => "ADMISSION",
            Self::LocalRead => "LOCAL_READ",
            Self::ResultReady => "RESULT_READY",
        }
    }
}
thread_local! { static REQUEST_POINT: Cell<RequestPoint> = const { Cell::new(RequestPoint::Admission) }; }
pub(crate) fn mark_request_point(point: RequestPoint) {
    REQUEST_POINT.with(|value| value.set(point));
}

fn accept_on<F>(
    runtime: Arc<Runtime>,
    cancellable: bool,
    exclusive: bool,
    catalog: bool,
    operation: F,
    executor: &RequestExecutor,
) -> FfiResult<CitizenSdkRequestId>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    let (request_id, cancellation) = if catalog {
        runtime.begin_catalog_request()?
    } else if exclusive {
        runtime.begin_exclusive_request()?
    } else {
        runtime.begin_request(cancellable)?
    };
    let job = RequestJob::Standard(StandardRequestJob {
        runtime: Arc::clone(&runtime),
        request_id,
        cancellation,
        operation: Box::new(operation),
    });
    if let Err(error) = executor.sender.try_send(job) {
        runtime.reject_request(request_id);
        let (code, message) = match error {
            mpsc::TrySendError::Full(_) => (
                CitizenSdkErrorCode::QueueFull,
                "CitizenSDK request queue is full",
            ),
            mpsc::TrySendError::Disconnected(_) => (
                CitizenSdkErrorCode::Internal,
                "CitizenSDK request executor is disconnected",
            ),
        };
        return Err(FfiError::new(code, message));
    }
    Ok(request_id)
}

fn short_executor() -> FfiResult<&'static RequestExecutor> {
    SHORT_EXECUTOR
        .get_or_init(|| start_executor(SHORT_WORKER_COUNT, "citizensdk-worker"))
        .as_ref()
        .map_err(|message| FfiError::internal(message.clone()))
}

/// 共用有界短队列，只执行准备或认证阶段，绝不在作业中等待用户点击或整个 UI 寿命。 / Share a bounded short queue, only carry out the preparation or authentication stage, and never wait for the user to click or the entire UI life in the job.
pub(crate) fn execute_private_view(operation: impl FnOnce() + Send + 'static) -> FfiResult<()> {
    short_executor()?
        .sender
        .try_send(RequestJob::PrivateView(Box::new(operation)))
        .map_err(|error| match error {
            mpsc::TrySendError::Full(_) => {
                FfiError::new(CitizenSdkErrorCode::QueueFull, "安全查看阶段队列已满")
            }
            mpsc::TrySendError::Disconnected(_) => FfiError::internal("安全查看阶段队列已关闭"),
        })
}

fn watch_executor() -> FfiResult<&'static RequestExecutor> {
    WATCH_EXECUTOR
        .get_or_init(|| start_executor(WATCH_WORKER_COUNT, "citizensdk-watch"))
        .as_ref()
        .map_err(|message| FfiError::internal(message.clone()))
}

fn start_executor(worker_count: usize, thread_prefix: &str) -> Result<RequestExecutor, String> {
    let (sender, receiver) = mpsc::sync_channel::<RequestJob>(QUEUE_CAPACITY);
    let receiver = Arc::new(Mutex::new(receiver));
    for index in 0..worker_count {
        let receiver = Arc::clone(&receiver);
        thread::Builder::new()
            .name(format!("{thread_prefix}-{index}"))
            .spawn(move || worker_loop(receiver))
            .map_err(|error| format!("failed to start request worker: {error}"))?;
    }
    Ok(RequestExecutor { sender })
}

fn worker_loop(receiver: Arc<Mutex<mpsc::Receiver<RequestJob>>>) {
    loop {
        let job = {
            let Ok(receiver) = receiver.lock() else {
                return;
            };
            receiver.recv()
        };
        let Ok(job) = job else {
            return;
        };
        let job = match job {
            RequestJob::Standard(job) => job,
            RequestJob::PrivateView(operation) => {
                // 作业持有会话并自行把 panic 转为受控错误；外层隔离防止单个视图杀死共享 worker。 / The job holds the session and turns panic into a controlled error by itself; the outer isolation prevents a single view from killing the shared worker.
                let _ = crate::abi::error::catch_native_panic(operation);
                continue;
            }
        };
        mark_request_point(RequestPoint::Admission);
        let outcome = crate::abi::error::catch_native_panic(|| {
            (job.operation)(&job.runtime, job.request_id, job.cancellation)
        })
        .unwrap_or_else(|_| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Panic,
                REQUEST_POINT.with(|point| {
                    format!("CitizenSDK request panicked at {}", point.get().token())
                }),
            ))
        });
        job.runtime.complete_request(job.request_id, outcome);
    }
}

#[cfg(all(test, feature = "chain", feature = "transactions"))]
mod tests {
//! 验证请求执行器的资源隔离、共享独占接纳及panic安全返回。 / Verify the resource isolation, shared exclusive acceptance and panic safe return of the request executor.

use std::ffi::c_void;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use super::accept;
use super::accept_exclusive;
use super::accept_watch;
use super::WATCH_WORKER_COUNT;
use crate::abi::ownership;
use crate::abi::ownership::ResultPayload;
use crate::abi::value::CitizenSdkEvent;
use crate::abi::value::CitizenSdkEventType;
use crate::runtime::Runtime;

unsafe extern "C" fn completion_callback(context: *mut c_void, event: *const CitizenSdkEvent) {
    // SAFETY：此测试通过运行时关闭拥有两个指针。 / SAFETY: this test owns both pointers through runtime shutdown.
    let sender = unsafe { &*(context.cast::<mpsc::Sender<u64>>()) };
    let event = unsafe { &*event };
    if event.event_type == CitizenSdkEventType::RequestCompleted as u32 && event.result != 0 {
        let _ = sender.send(event.result);
    }
}

fn runtime() -> Arc<Runtime> {
    let assets = crate::chain::assets::network("CN")
    .unwrap_or_else(|error| panic!("asset verification failed: {error:?}"));
    Runtime::new(
        9011,
        assets.chain_spec,
        "CitizenSDK-executor-test".to_owned(),
        "1.0.0".to_owned(),
    )
    .unwrap_or_else(|error| panic!("runtime creation failed: {error:?}"))
}

/// 真实调度边界：网络worker被占满时，本地读取仍能返回安全panic并继续服务。 / Real scheduling boundary: When the network worker is occupied, the local reading can still return to the secure panic and continue the service.
#[test]
fn blocked_network_executor_cannot_starve_catalog_or_leak_panic_payload() {
    let runtime = runtime();
    let (results, received) = mpsc::channel();
    runtime
        .set_event_callback(
            Some(completion_callback),
            (&results as *const mpsc::Sender<u64>).cast_mut().cast(),
        )
        .unwrap();
    let blocked = super::start_executor(1, "citizensdk-test-network").unwrap();
    let (entered, wait_entered) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    super::accept_on(
        Arc::clone(&runtime),
        false,
        false,
        false,
        move |_, _, _| {
            entered.send(()).unwrap();
            gate.recv_timeout(Duration::from_secs(10)).unwrap();
            Ok(ResultPayload::Empty)
        },
        &blocked,
    )
    .unwrap();
    wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
    super::accept_catalog(Arc::clone(&runtime), |_, _, _| {
        super::mark_request_point(super::RequestPoint::LocalRead);
        panic!("synthetic private panic payload")
    })
    .unwrap();
    let result = received.recv_timeout(Duration::from_secs(2)).unwrap();
    let error = ownership::get(result).unwrap();
    assert_eq!(error.code, crate::abi::value::CitizenSdkErrorCode::Panic);
    assert_eq!(error.message, "CitizenSDK request panicked at LOCAL_READ");
    ownership::release(result).unwrap();
    runtime.result_released();
    super::accept_catalog(Arc::clone(&runtime), |_, _, _| Ok(ResultPayload::Empty)).unwrap();
    let result = received.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(
        ownership::get(result).unwrap().code,
        crate::abi::value::CitizenSdkErrorCode::Ok
    );
    ownership::release(result).unwrap();
    runtime.result_released();
    release.send(()).unwrap();
    let result = received.recv_timeout(Duration::from_secs(2)).unwrap();
    ownership::release(result).unwrap();
    runtime.result_released();
    drop(blocked);
    let deadline = Instant::now() + Duration::from_secs(2);
    while runtime
        .set_event_callback(None, std::ptr::null_mut())
        .is_err()
    {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    runtime.shutdown().unwrap();
}

#[test]
fn saturated_watch_pool_never_starves_short_atomic_requests() {
    let runtime = runtime();
    let (result_tx, result_rx) = mpsc::channel();
    runtime
        .set_event_callback(
            Some(completion_callback),
            (&result_tx as *const mpsc::Sender<u64>).cast_mut().cast(),
        )
        .unwrap_or_else(|error| panic!("callback registration failed: {error:?}"));

    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let (entered_tx, entered_rx) = mpsc::channel();
    for _ in 0..WATCH_WORKER_COUNT {
        let gate = Arc::clone(&gate);
        let entered = entered_tx.clone();
        accept_watch(Arc::clone(&runtime), move |_, _, _| {
            entered
                .send(())
                .map_err(|error| crate::abi::error::FfiError::internal(error.to_string()))?;
            let mut released = gate
                .0
                .lock()
                .map_err(|_| crate::abi::error::FfiError::internal("watch gate poisoned"))?;
            while !*released {
                released = gate
                    .1
                    .wait(released)
                    .map_err(|_| crate::abi::error::FfiError::internal("watch gate poisoned"))?;
            }
            Ok(ResultPayload::Empty)
        })
        .unwrap_or_else(|error| panic!("watch acceptance failed: {error:?}"));
    }
    for _ in 0..WATCH_WORKER_COUNT {
        entered_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap_or_else(|error| panic!("watch worker did not enter: {error}"));
    }

    let (short_tx, short_rx) = mpsc::channel();
    accept(Arc::clone(&runtime), false, move |_, _, _| {
        short_tx
            .send(())
            .map_err(|error| crate::abi::error::FfiError::internal(error.to_string()))?;
        Ok(ResultPayload::Empty)
    })
    .unwrap_or_else(|error| panic!("short request acceptance failed: {error:?}"));
    short_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|error| panic!("short request was starved by watches: {error}"));

    {
        let mut released = gate
            .0
            .lock()
            .unwrap_or_else(|_| panic!("watch gate poisoned"));
        *released = true;
        gate.1.notify_all();
    }

    for _ in 0..(WATCH_WORKER_COUNT + 1) {
        let result = result_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap_or_else(|error| panic!("completion result not observed: {error}"));
        ownership::release(result)
            .unwrap_or_else(|error| panic!("result release failed: {error:?}"));
        runtime.result_released();
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match runtime.set_event_callback(None, std::ptr::null_mut()) {
            Ok(()) => break,
            Err(error)
                if error.code == crate::abi::value::CitizenSdkErrorCode::Busy
                    && Instant::now() < deadline =>
            {
                std::thread::yield_now();
            }
            Err(error) => panic!("callback clear failed: {error:?}"),
        }
    }
    runtime
        .shutdown()
        .unwrap_or_else(|error| panic!("runtime shutdown failed: {error:?}"));
}

#[test]
fn executor_enforces_shared_then_exclusive_admission_barriers() {
    let runtime = runtime();
    let (result_tx, result_rx) = mpsc::channel();
    runtime
        .set_event_callback(
            Some(completion_callback),
            (&result_tx as *const mpsc::Sender<u64>).cast_mut().cast(),
        )
        .unwrap_or_else(|error| panic!("callback registration failed: {error:?}"));

    let (shared_entered_tx, shared_entered_rx) = mpsc::channel();
    let (shared_release_tx, shared_release_rx) = mpsc::channel();
    accept(Arc::clone(&runtime), false, move |_, _, _| {
        shared_entered_tx
            .send(())
            .map_err(|error| crate::abi::error::FfiError::internal(error.to_string()))?;
        shared_release_rx
            .recv()
            .map_err(|error| crate::abi::error::FfiError::internal(error.to_string()))?;
        Ok(ResultPayload::Empty)
    })
    .unwrap_or_else(|error| panic!("shared request acceptance failed: {error:?}"));
    shared_entered_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|error| panic!("shared worker did not enter: {error}"));

    // 无宿主仓储实例的生命周期调用使用同一共享准入，不占用独占槽。 / Lifecycle calls without host storage instances use the same shared access and do not occupy the exclusive slot.
    accept(Arc::clone(&runtime), false, |_, _, _| {
        Ok(ResultPayload::Empty)
    })
    .unwrap_or_else(|error| panic!("second shared request was rejected: {error:?}"));
    let shared_result = result_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|error| panic!("second shared result not observed: {error}"));
    ownership::release(shared_result)
        .unwrap_or_else(|error| panic!("shared result release failed: {error:?}"));
    runtime.result_released();

    let blocked_exclusive =
        accept_exclusive(Arc::clone(&runtime), |_, _, _| Ok(ResultPayload::Empty))
            .err()
            .unwrap_or_else(|| panic!("earlier shared request must block exclusive admission"));
    assert_eq!(
        blocked_exclusive.code,
        crate::abi::value::CitizenSdkErrorCode::Busy
    );
    shared_release_tx
        .send(())
        .unwrap_or_else(|error| panic!("shared worker release failed: {error}"));
    let first_result = result_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|error| panic!("first shared result not observed: {error}"));
    ownership::release(first_result)
        .unwrap_or_else(|error| panic!("shared result release failed: {error:?}"));
    runtime.result_released();

    let (exclusive_entered_tx, exclusive_entered_rx) = mpsc::channel();
    let (exclusive_release_tx, exclusive_release_rx) = mpsc::channel();
    accept_exclusive(Arc::clone(&runtime), move |_, _, _| {
        exclusive_entered_tx
            .send(())
            .map_err(|error| crate::abi::error::FfiError::internal(error.to_string()))?;
        exclusive_release_rx
            .recv()
            .map_err(|error| crate::abi::error::FfiError::internal(error.to_string()))?;
        Ok(ResultPayload::Empty)
    })
    .unwrap_or_else(|error| panic!("exclusive request acceptance failed: {error:?}"));
    exclusive_entered_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|error| panic!("exclusive worker did not enter: {error}"));
    let blocked_shared = accept(Arc::clone(&runtime), false, |_, _, _| {
        Ok(ResultPayload::Empty)
    })
    .err()
    .unwrap_or_else(|| panic!("exclusive request must block later shared admission"));
    assert_eq!(
        blocked_shared.code,
        crate::abi::value::CitizenSdkErrorCode::Busy
    );
    exclusive_release_tx
        .send(())
        .unwrap_or_else(|error| panic!("exclusive worker release failed: {error}"));
    let exclusive_result = result_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|error| panic!("exclusive result not observed: {error}"));
    ownership::release(exclusive_result)
        .unwrap_or_else(|error| panic!("exclusive result release failed: {error:?}"));
    runtime.result_released();

    runtime
        .set_event_callback(None, std::ptr::null_mut())
        .unwrap_or_else(|error| panic!("callback clear failed: {error:?}"));
    runtime
        .shutdown()
        .unwrap_or_else(|error| panic!("runtime shutdown failed: {error:?}"));
}

}
