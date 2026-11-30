//! 验证取消信号唤醒正在等待provider的交易执行。 / Verify that the cancellation signal wakes up and is waiting for the provider's transaction to be executed.

use std::future::Future;
use std::task::Context;

use futures::task::noop_waker_ref;

use super::TransactionExecutionCancellation;
use crate::error::EngineError;

#[test]
fn cancellation_wakes_an_in_flight_provider_wait() {
    let cancellation = TransactionExecutionCancellation::default();
    let mut wait = std::pin::pin!(cancellation.provider(futures::future::pending::<()>()));
    let mut context = Context::from_waker(noop_waker_ref());
    assert!(wait.as_mut().poll(&mut context).is_pending());

    cancellation.cancel();

    assert!(matches!(
        wait.as_mut().poll(&mut context),
        std::task::Poll::Ready(Err(EngineError::Cancelled))
    ));
}
