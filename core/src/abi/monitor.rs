//! SDK 自有后台调度；只消费 provider 的现有 finalized 订阅并驱动 Engine 的有界批次。 / SDK has its own background scheduling; only consume the existing finalized subscription of provider and drive the bounded batch of Engine.
use crate::abi::error::FfiError;
use crate::abi::error::FfiResult;
use crate::runtime::Runtime;
use crate::chain::FinalizedBlockRef;
use crate::chain::VerifiedChainClient;
use futures_util::FutureExt;
use futures_util::StreamExt;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::Weak;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;
use std::time::Instant;

pub(crate) struct ChainMonitor {
    stop: Arc<(Mutex<bool>, Condvar)>,
    join: JoinHandle<()>,
}

/// 调度规则不解析链数据；准确块、防回滚和 CAS 仍由 Engine 的导出合同负责。 / Scheduling does not parse chain data; the Engine export contract still owns exact-block validation, rollback prevention, and CAS.
pub(crate) struct DatabaseRefresh {
    next: Instant,
    saved: Option<FinalizedBlockRef>,
}

/// 仅适配器的确定性重新订阅时间表。 网络和同行 重新连接完全保持在现有的smoldot提供商内部。
/// Deterministic adapter-only resubscription schedule. Networking and peer
/// reconnection remain entirely inside the existing smoldot provider.
pub(crate) struct FinalizedRetry {
    next: Instant,
    delay: Duration,
}
impl FinalizedRetry {
    const MAX_DELAY: Duration = Duration::from_secs(30);
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            next: now,
            delay: Duration::from_secs(1),
        }
    }
    pub(crate) fn due(&self, now: Instant) -> bool {
        now >= self.next
    }
    pub(crate) fn failed(&mut self, now: Instant) {
        self.next = now + self.delay;
        self.delay = (self.delay * 2).min(Self::MAX_DELAY);
    }
    pub(crate) fn succeeded(&mut self, now: Instant) {
        self.next = now;
        self.delay = Duration::from_secs(1);
    }
}
impl DatabaseRefresh {
    const INTERVAL: Duration = Duration::from_secs(60);
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            next: now + Self::INTERVAL,
            saved: None,
        }
    }
    pub(crate) fn due(&self, now: Instant) -> bool {
        now >= self.next
    }
    pub(crate) fn attempted(&mut self, now: Instant) {
        self.next = now + Self::INTERVAL;
    }
    pub(crate) fn should_save(&self, number: u64, hash: [u8; 32]) -> bool {
        self.saved.is_none_or(|saved| {
            number > saved.number()
                || (number == saved.number() && hash != *saved.hash().as_bytes())
        })
    }
    pub(crate) fn saved(&mut self, block: FinalizedBlockRef) {
        self.saved = Some(block);
    }
}
impl ChainMonitor {
    pub(crate) fn start(runtime: Weak<Runtime>, wallet: bool) -> FfiResult<Self> {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let signal = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("citizensdk-chain-monitor".into())
            .spawn(move || {
                let Some(owner) = runtime.upgrade() else {
                    return;
                };
                // 调度器仅属于实际启用的链模块；缺席时不创建替身或重试循环。 / The scheduler is only a chain module that is actually enabled; it does not create a alias or retry loop when it is absent.
                let Ok(provider) = owner.provider().map(Arc::clone) else {
                    return;
                };
                drop(owner);
                let mut subscription = Some(provider.subscribe_finalized_heads());
                let mut retry = FinalizedRetry::new(Instant::now());
                let mut history_dirty = false;
                let mut finalized_dirty = None;
                let mut database = DatabaseRefresh::new(Instant::now());
                loop {
                    if *signal
                        .0
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                    {
                        break;
                    }
                    let Some(owner) = runtime.upgrade() else {
                        break;
                    };
                    // 只消费已就绪的通知，不创建网络轮询；有界周期同时负责钱包变更和失败后重试。 / Only consume ready notifications, do not create network polls; the bounded cycle is also responsible for wallet changes and retry after failure.
                    if subscription.is_none() && retry.due(Instant::now()) {
                        subscription = Some(provider.subscribe_finalized_heads());
                    }
                    if let Some(stream) = subscription.as_mut() {
                        match stream.next().now_or_never() {
                            Some(Some(Ok(finalized))) => {
                                retry.succeeded(Instant::now());
                                let _ = owner.engine().invalidate_chain_read_cache();
                                finalized_dirty = Some(finalized);
                            }
                            Some(Some(Err(_))) | Some(None) => {
                                // 错误项和资源结束都使本条 stream 失效；仅重订阅 / Errors and the end of the resource invalidate this stream; only re-subscribe
                                // provider 已有 API，不复制 P2P 或网络重连器。 / The provider already has an API and does not copy P2P or network reconnectors.
                                subscription = None;
                                retry.failed(Instant::now());
                            }
                            None => {}
                        }
                    }
                    if let Some(finalized) = finalized_dirty {
                        if owner.publish_finalized_block_changed(finalized).is_ok() {
                            finalized_dirty = None;
                        }
                    }
                    if wallet {
                        // C 调用者无需另外订阅能力通知才能使后台历史在同步就绪后启动。 / The C caller does not need another subscription capability notification to start the background history after the synchronization is ready.
                        let _ = owner.refresh_provider_capabilities();
                        // 不对整个 future 做 select/drop；尤其 host CAS 必须真正返回后才能 join。 / Don't select/drop the whole future; especially host CAS must really return before joining.
                        if let Ok(Ok(update)) = provider.drive(owner.engine().poll_chain_monitor())
                        {
                            history_dirty |= update.history_changed();
                        }
                        // 队列满时保留脏位；安静链也会重试，最终通知不会永久丢失。 / Keep the dirty position when the queue is full; the quiet chain will also try again, and the final notification will not be permanently lost.
                        if history_dirty && owner.publish_history_changed().is_ok() {
                            history_dirty = false;
                        }
                    }
                    if owner.uses_host_services() && database.due(Instant::now()) {
                        database.attempted(Instant::now());
                        if let Ok(Ok(status)) = provider.drive(provider.status()) {
                            if status.is_usable
                                && database.should_save(
                                    status.verified_finalized_block_number,
                                    status.verified_finalized_block_hash,
                                )
                            {
                                // 最多两次稳定快照尝试；失败保留上次成功状态，下个周期重试。 / Up to two stable snapshot attempts; failure keeps the last successful status and tries again in the next cycle.
                                // 不能对整个 future 施加可丢弃的 timeout，进入 host CAS 后必须排空。 / Do not apply a timeout that can discard the entire future; once host CAS begins, it must drain to completion.
                                for _ in 0..2 {
                                    if let Ok(Ok(exported)) =
                                        provider.drive(owner.engine().export_and_persist_state())
                                    {
                                        database.saved(exported.finalized());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    drop(owner);
                    let guard = signal
                        .0
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if *guard {
                        break;
                    }
                    let _ = signal.1.wait_timeout(guard, Duration::from_millis(500));
                }
                drop(subscription);
            })
            .map_err(|error| {
                FfiError::internal(format!("failed to start chain monitor: {error}"))
            })?;
        Ok(Self { stop, join })
    }
    pub(crate) fn stop(self) -> FfiResult<()> {
        *self
            .stop
            .0
            .lock()
            .map_err(|_| FfiError::internal("chain monitor stop lock poisoned"))? = true;
        self.stop.1.notify_all();
        self.join
            .join()
            .map_err(|_| FfiError::internal("chain monitor worker panicked"))
    }
}

#[cfg(test)]
mod tests {
//! SDK 后台事件合同；不分配结果句柄，不把版本字段借作历史 revision。 / SDK background event contract; do not assign the result handle, and do not borrow the version field as a historical revision.
#![allow(unsafe_code, clippy::unwrap_used)]
use crate::abi::events::EventDispatcher;
use crate::abi::value::CitizenSdkEvent;
use crate::abi::value::CitizenSdkEventType;
use std::ffi::c_void;
use std::sync::mpsc;
use std::sync::Weak;
use std::time::Duration;

unsafe extern "C" fn collect(context: *mut c_void, event: *const CitizenSdkEvent) {
    // SAFETY：测试拥有发件人，直到调度器关闭；ABI在回调期间借出事件。 / SAFETY: test owns sender until dispatcher shutdown; ABI lends event during callback.
    let sender = unsafe { &*context.cast::<mpsc::Sender<CitizenSdkEvent>>() };
    let _ = sender.send(unsafe { *event });
}

#[test]
fn history_invalidation_has_zero_payload_and_ordered_sequence() {
    let dispatcher = EventDispatcher::new().unwrap();
    let (sender, receiver) = mpsc::channel::<CitizenSdkEvent>();
    dispatcher
        .set_callback(
            Some(collect),
            (&sender as *const mpsc::Sender<CitizenSdkEvent>)
                .cast_mut()
                .cast(),
        )
        .unwrap();
    for _ in 0..2 {
        dispatcher
            .send(CitizenSdkEventType::HistoryChanged, 0, 0, 0)
            .unwrap();
    }
    let first = receiver.recv_timeout(Duration::from_secs(3)).unwrap();
    let second = receiver.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(first.event_type, 5);
    assert_eq!(
        (
            first.request_id,
            first.result,
            first.capability_revision,
            first.reserved
        ),
        (0, 0, 0, 0)
    );
    assert!(second.sequence > first.sequence);
    dispatcher.shutdown().unwrap();
    assert!(dispatcher
        .send(CitizenSdkEventType::HistoryChanged, 0, 0, 0)
        .is_err());
}

#[test]
fn finalized_notification_owns_one_exact_block_result() {
    use crate::abi::ownership::{self, OwnedResult, ResultPayload};
    use {crate::chain::Hash32, crate::chain::VerifiedBlockRef};

    let dispatcher = EventDispatcher::new().unwrap();
    let (sender, receiver) = mpsc::channel::<CitizenSdkEvent>();
    dispatcher
        .set_callback(
            Some(collect),
            (&sender as *const mpsc::Sender<CitizenSdkEvent>)
                .cast_mut()
                .cast(),
        )
        .unwrap();
    let block = VerifiedBlockRef::finalized(Hash32::from_bytes([0x33; 32]), 44);
    let result = ownership::insert(OwnedResult::success(8, ResultPayload::Block(block))).unwrap();
    dispatcher
        .try_send(CitizenSdkEventType::FinalizedBlockChanged, 0, result, 0)
        .unwrap();
    let event = receiver.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(event.event_type, 6);
    assert_eq!(
        (event.request_id, event.result, event.capability_revision),
        (0, result, 0)
    );
    let owned = ownership::get(result).unwrap();
    assert!(matches!(owned.payload, ResultPayload::Block(value) if value == block));
    ownership::release(result).unwrap();
    dispatcher.shutdown().unwrap();
}

#[test]
fn worker_without_an_owner_stops_without_starting_a_provider() {
    crate::abi::monitor::ChainMonitor::start(Weak::new(), true)
        .unwrap()
        .stop()
        .unwrap();
}

#[test]
fn database_schedule_is_one_minute_and_retries_without_forgetting_success() {
    use crate::abi::monitor::DatabaseRefresh;
    use {crate::chain::FinalizedBlockRef, crate::chain::Hash32};
    let now = std::time::Instant::now();
    let mut schedule = DatabaseRefresh::new(now);
    assert!(!schedule.due(now + Duration::from_secs(59)));
    assert!(schedule.due(now + Duration::from_secs(60)));
    assert!(schedule.should_save(10, [1; 32]));
    schedule.attempted(now + Duration::from_secs(60));
    assert!(!schedule.due(now + Duration::from_secs(61)));
    // 未调用 saved 代表导出/写入失败，下一分钟必须允许重试同一块。 / Not called saved means that the export/write failed, and the same piece must be allowed to retry in the next minute.
    assert!(schedule.due(now + Duration::from_secs(120)));
    assert!(schedule.should_save(10, [1; 32]));
    schedule.saved(FinalizedBlockRef::from_parts(
        Hash32::from_bytes([1; 32]),
        10,
    ));
    assert!(!schedule.should_save(10, [1; 32]));
    assert!(!schedule.should_save(9, [2; 32]));
    assert!(schedule.should_save(11, [2; 32]));
    // 同高度冲突交给 Engine 的强制身份校验拒绝，不清库、不覆盖成功标记。 / The forced identity verification given to Engine with a high conflict is rejected, and the library is not clear and the success mark is not overwritten.
    assert!(schedule.should_save(10, [2; 32]));
    assert!(!schedule.should_save(10, [1; 32]));
}

#[test]
fn finalized_resubscription_backoff_caps_at_thirty_seconds_and_success_resets_it() {
    use crate::abi::monitor::FinalizedRetry;
    let started = std::time::Instant::now();
    let mut retry = FinalizedRetry::new(started);
    assert!(retry.due(started));
    for (elapsed, expected_delay) in [(0, 2), (1, 4), (3, 8), (7, 16), (15, 30), (31, 30)] {
        let now = started + Duration::from_secs(elapsed);
        retry.failed(now);
        assert_eq!(retry.delay(), Duration::from_secs(expected_delay));
        assert!(!retry.due(now));
    }
    let recovered = started + Duration::from_secs(100);
    retry.succeeded(recovered);
    assert_eq!(retry.delay(), Duration::from_secs(1));
    assert!(retry.due(recovered));
}

impl super::FinalizedRetry {
    #[cfg(test)]
    pub(crate) const fn delay(&self) -> Duration {
        self.delay
    }
}

}
