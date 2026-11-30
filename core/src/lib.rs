//! 公民SDK唯一Rust库入口；业务定义按真实功能模块公开。 / CitizenSDK is the only Rust library entrance; the business definition is published according to the real function module.
#![deny(unsafe_code)]
pub mod capability;
pub mod engine;
pub mod error;
pub mod sign;
pub mod chain;
pub mod transaction;
pub mod wallet;
pub mod store;
#[cfg(feature = "qr")]
pub mod qr;
#[allow(unsafe_code)]
pub mod abi;
#[allow(unsafe_code)]
pub(crate) mod runtime;

use std::future::Future;
use std::pin::Pin;
use futures_core::Stream;
use crate::error::ContractResult;



/// 对象安全合同使用的异步返回值；具体 executor 由调用者决定。 / The asynchronous return value used by the object security contract; the specific executor is determined by the caller.
pub type ContractFuture<'a, T> = Pin<Box<dyn Future<Output = ContractResult<T>> + Send + 'a>>;


/// 对象安全合同使用的事件流；每个事件都可以独立报告 provider 错误。 / The event flow used by the object security contract; each event can report provider errors independently.
pub type ContractStream<'a, T> = Pin<Box<dyn Stream<Item = ContractResult<T>> + Send + 'a>>;


#[cfg(all(test, feature = "qr", feature = "chain"))]
#[path = "../tests/review.rs"]
mod review_tests;

#[cfg(test)]
#[path = "../tests/derivation.rs"]
mod derivation_tests;

#[cfg(test)]
#[path = "../tests/input.rs"]
mod input_tests;
