//! 归并同功能ABI合同，保留原模块、测试函数及断言资源边界。 / The ABI contract is merged with the same function, and the original module, test function and assertions resource boundaries are retained.

use {citizensdk::abi, citizensdk::store};
mod resources;

mod error_contract {
//! 通过公开C接口验证错误码和线程本地诊断。 / Verify the error code and thread local diagnosis through the public C interface.

#![allow(unsafe_code)]

use citizensdk::abi::citizensdk_get_capabilities;
use citizensdk::abi::citizensdk_last_error_copy;
use citizensdk::abi::value::CitizenSdkCapabilitySnapshot;
use citizensdk::abi::value::CitizenSdkErrorCode;

#[test]
fn stable_error_code_and_thread_local_diagnostic_are_available() {
    let mut snapshot = CitizenSdkCapabilitySnapshot::default();
    // SAFETY：输出结构有效；处理0故意无效。 / SAFETY: output structure is valid; handle 0 is intentionally invalid.
    let code = unsafe { citizensdk_get_capabilities(0, &mut snapshot) };
    assert_eq!(code, CitizenSdkErrorCode::InvalidHandle.as_i32());

    let mut required = 0_u64;
    // SAFETY：查询模式使用空缓冲区和有效所需长度的指针。 / SAFETY: query mode uses a null buffer and valid required-length pointer.
    let query = unsafe { citizensdk_last_error_copy(std::ptr::null_mut(), 0, &mut required) };
    assert_eq!(query, CitizenSdkErrorCode::Ok.as_i32());
    assert!(required > 0);
    let mut buffer = vec![0_u8; required as usize];
    // SAFETY：分配的缓冲区与所需的字节数相匹配。 / SAFETY: the allocated buffer matches the required byte count.
    let copied = unsafe {
        citizensdk_last_error_copy(buffer.as_mut_ptr(), buffer.len() as u64, &mut required)
    };
    assert_eq!(copied, CitizenSdkErrorCode::Ok.as_i32());
    let text = String::from_utf8(buffer)
        .unwrap_or_else(|error| panic!("last error is not UTF-8: {error}"));
    assert!(text.contains("invalid"));
}

}

mod event_contract {
//! 通过公开C接口验证每个已接纳请求在分发线程完成一次。 / Verify that each accepted request is completed once in the distribution thread through the public C interface.

#![allow(unsafe_code)]
// 本文件用链读取请求验证事件合同；无链事件/查看排空由内部组合运行测试覆盖。 / This file verifies event contracts through chain-read requests; internal combined-runtime tests cover chainless events and reveal draining.
#![cfg(feature = "chain")]

use crate::resources;
use {citizensdk::abi, citizensdk::store};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

use citizensdk::abi::citizensdk_create;
use citizensdk::abi::citizensdk_destroy;
use citizensdk::abi::citizensdk_get_best_head;
use citizensdk::abi::citizensdk_result_get_info;
use citizensdk::abi::citizensdk_result_release;
use citizensdk::abi::citizensdk_set_event_callback;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkErrorCode;
use citizensdk::abi::value::CitizenSdkEvent;
use citizensdk::abi::value::CitizenSdkEventType;
use citizensdk::abi::value::CitizenSdkResultInfo;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;

const CHAIN_SPEC: &[u8] = include_bytes!("../../../chains/citizenchain-cn.json");
static EVENTS: OnceLock<Mutex<Vec<CitizenSdkEvent>>> = OnceLock::new();

unsafe extern "C" fn record_event(_context: *mut c_void, event: *const CitizenSdkEvent) {
    if event.is_null() {
        return;
    }
    // SAFETY：ABI保证回调持续时间的事件指针；立即复制。 / SAFETY: ABI guarantees the event pointer for callback duration; copy is immediate.
    let event = unsafe { *event };
    if let Ok(mut events) = EVENTS.get_or_init(|| Mutex::new(Vec::new())).lock() {
        events.push(event);
    }
}

fn view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}

fn options() -> CitizenSdkCreateOptions {
    CitizenSdkCreateOptions {
        struct_size: std::mem::size_of::<CitizenSdkCreateOptions>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        country_code: view(b"CN"),
        network_config: view(include_bytes!("../../../chains/citizenchain-cn.json")),
        system_name: view(b"CitizenSDK-test"),
        system_version: view(b"1.0.0"),
    }
}

#[test]
fn every_accepted_request_has_one_completion_on_the_dispatch_thread() {
    let resources = resources::Resources::new(citizensdk::capability::Modules::CHAIN);
    let mut handle = 0;
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN,
                &resources.config(),
                &mut handle,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_set_event_callback(handle, Some(record_event), std::ptr::null_mut()) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let mut request = 0;
    assert_eq!(
        unsafe { citizensdk_get_best_head(handle, &mut request) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_ne!(request, 0);

    let deadline = Instant::now() + Duration::from_secs(3);
    let completion = loop {
        let found = EVENTS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .ok()
            .and_then(|events| {
                events
                    .iter()
                    .find(|event| {
                        event.event_type == CitizenSdkEventType::RequestCompleted as u32
                            && event.request_id == request
                    })
                    .copied()
            });
        if let Some(event) = found {
            break event;
        }
        assert!(Instant::now() < deadline, "completion event timed out");
        std::thread::yield_now();
    };
    assert_ne!(completion.result, 0);
    let mut info = CitizenSdkResultInfo::default();
    assert_eq!(
        unsafe { citizensdk_result_get_info(completion.result, &mut info) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(info.error_code, CitizenSdkErrorCode::NotReady.as_i32());
    std::thread::sleep(Duration::from_millis(20));
    let completions = EVENTS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .map(|events| {
            events
                .iter()
                .filter(|event| {
                    event.event_type == CitizenSdkEventType::RequestCompleted as u32
                        && event.request_id == request
                })
                .count()
        })
        .unwrap_or(0);
    assert_eq!(completions, 1);
    assert_eq!(
        unsafe { citizensdk_result_release(completion.result) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_set_event_callback(handle, None, std::ptr::null_mut()) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_destroy(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
}

}

mod handle_contract {
//! 通过公开C接口验证实例句柄非零、单调且不复用。 / Verify that the instance handle is non-zero, monotonous and non-reusable through the public C interface.

#![allow(unsafe_code)]
// 本黑盒实例夹具只组合真实 chain；不隐式要求交易或本地金库。 / This black box instance fixtures only combines real chain; it does not implicitly require transactions or local vaults.
#![cfg(feature = "chain")]

use crate::resources;
use citizensdk::abi::citizensdk_create;
use citizensdk::abi::citizensdk_destroy;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkErrorCode;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;
use {citizensdk::abi, citizensdk::store};

const CHAIN_SPEC: &[u8] = include_bytes!("../../../chains/citizenchain-cn.json");

fn view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}

fn options() -> CitizenSdkCreateOptions {
    CitizenSdkCreateOptions {
        struct_size: std::mem::size_of::<CitizenSdkCreateOptions>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        country_code: view(b"CN"),
        network_config: view(include_bytes!("../../../chains/citizenchain-cn.json")),
        system_name: view(b"CitizenSDK-test"),
        system_version: view(b"1.0.0"),
    }
}

#[test]
fn instance_handles_are_nonzero_monotonic_and_never_reused() {
    let resources = resources::Resources::new(citizensdk::capability::Modules::CHAIN);
    let mut first = 0;
    let mut second = 0;
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN,
                &resources.config(),
                &mut first,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN,
                &resources.config(),
                &mut second,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_ne!(first, 0);
    assert!(second > first);
    assert_eq!(
        unsafe { citizensdk_destroy(first) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_destroy(first) },
        CitizenSdkErrorCode::InvalidHandle.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_destroy(second) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
}

}

mod ownership_contract {
//! 通过公开C接口验证持有结果阻止销毁且只能释放一次。 / Through the public C interface verification, the holding result prevents destruction and can only be released once.

#![allow(unsafe_code)]
// 此所有权用例使用真实 chain 读取；无链查看结果在组合测试单独覆盖。 / This ownership use case is read by real chain; the results of the chainless view are overwritten separately in the combination test.
#![cfg(feature = "chain")]

use crate::resources;
use {citizensdk::abi, citizensdk::store};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

use citizensdk::abi::citizensdk_create;
use citizensdk::abi::citizensdk_destroy;
use citizensdk::abi::citizensdk_get_best_head;
use citizensdk::abi::citizensdk_result_release;
use citizensdk::abi::citizensdk_set_event_callback;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkErrorCode;
use citizensdk::abi::value::CitizenSdkEvent;
use citizensdk::abi::value::CitizenSdkEventType;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;

const CHAIN_SPEC: &[u8] = include_bytes!("../../../chains/citizenchain-cn.json");
static RESULT: OnceLock<Mutex<Option<u64>>> = OnceLock::new();

unsafe extern "C" fn capture_result(_context: *mut c_void, event: *const CitizenSdkEvent) {
    if event.is_null() {
        return;
    }
    let event = unsafe { *event };
    if event.event_type == CitizenSdkEventType::RequestCompleted as u32 {
        if let Ok(mut result) = RESULT.get_or_init(|| Mutex::new(None)).lock() {
            *result = Some(event.result);
        }
    }
}

fn view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}

fn options() -> CitizenSdkCreateOptions {
    CitizenSdkCreateOptions {
        struct_size: std::mem::size_of::<CitizenSdkCreateOptions>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        country_code: view(b"CN"),
        network_config: view(include_bytes!("../../../chains/citizenchain-cn.json")),
        system_name: view(b"CitizenSDK-test"),
        system_version: view(b"1.0.0"),
    }
}

#[test]
fn owned_result_blocks_destroy_and_releases_exactly_once() {
    let resources = resources::Resources::new(citizensdk::capability::Modules::CHAIN);
    let mut handle = 0;
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN,
                &resources.config(),
                &mut handle,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe {
            citizensdk_set_event_callback(handle, Some(capture_result), std::ptr::null_mut())
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let mut request = 0;
    assert_eq!(
        unsafe { citizensdk_get_best_head(handle, &mut request) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    let result = loop {
        if let Some(result) = RESULT
            .get_or_init(|| Mutex::new(None))
            .lock()
            .ok()
            .and_then(|value| *value)
        {
            break result;
        }
        assert!(Instant::now() < deadline, "result event timed out");
        std::thread::yield_now();
    };
    assert_eq!(
        unsafe { citizensdk_destroy(handle) },
        CitizenSdkErrorCode::Busy.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_result_release(result) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_result_release(result) },
        CitizenSdkErrorCode::InvalidHandle.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_set_event_callback(handle, None, std::ptr::null_mut()) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_destroy(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
}

}

mod request_contract {
//! 通过公开C接口验证通道序号及回调内销毁的忙碌拒绝。 / Through the public C interface to verify the channel serial number and the busy rejection of destruction within the callback.

#![allow(unsafe_code)]
// 此黑盒控制夹具组合 chain；无链查看回调反调和关闭排空在组合测试覆盖。 / This black-box control fixture includes chain capability; combined tests cover reentrant chainless reveal callbacks and close-time draining.
#![cfg(feature = "chain")]

use crate::resources;
use {citizensdk::abi, citizensdk::store};
use std::ffi::c_void;
use std::sync::atomic::AtomicI32;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use citizensdk::abi::citizensdk_accept_request_sequence;
use citizensdk::abi::citizensdk_create;
use citizensdk::abi::citizensdk_destroy;
use citizensdk::abi::citizensdk_get_lifecycle;
use citizensdk::abi::citizensdk_set_event_callback;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkErrorCode;
use citizensdk::abi::value::CitizenSdkEvent;
use citizensdk::abi::value::CitizenSdkLifecycle;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;

const CHAIN_SPEC: &[u8] = include_bytes!("../../../chains/citizenchain-cn.json");
static HANDLE: AtomicU64 = AtomicU64::new(0);
static DESTROY_CODE: AtomicI32 = AtomicI32::new(-1);

unsafe extern "C" fn destroy_from_callback(_context: *mut c_void, _event: *const CitizenSdkEvent) {
    let handle = HANDLE.load(Ordering::SeqCst);
    if handle != 0 && DESTROY_CODE.load(Ordering::SeqCst) == -1 {
        // SAFETY：这是故意锻炼ABI的回调预飞。 / SAFETY: this intentionally exercises the ABI's callback preflight.
        let code = unsafe { citizensdk_destroy(handle) };
        DESTROY_CODE.store(code, Ordering::SeqCst);
    }
}

fn view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}

fn options() -> CitizenSdkCreateOptions {
    CitizenSdkCreateOptions {
        struct_size: std::mem::size_of::<CitizenSdkCreateOptions>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        country_code: view(b"CN"),
        network_config: view(include_bytes!("../../../chains/citizenchain-cn.json")),
        system_name: view(b"CitizenSDK-test"),
        system_version: view(b"1.0.0"),
    }
}

#[test]
fn channel_sequence_crosses_public_abi_without_creating_native_requests() {
    let resources = resources::Resources::new(citizensdk::capability::Modules::CHAIN);
    let mut handles = [0_u64; 2];
    for handle in &mut handles {
        // 只创建未启动的链实例；不使用用户状态、密钥或网络。 / Only create unstarted chain instances; do not use user status, key or network.
        assert_eq!(
            unsafe {
                citizensdk_create(
                    &options(),
                    citizensdk::capability::Modules::CHAIN,
                    &resources.config(),
                    handle,
                )
            },
            CitizenSdkErrorCode::Ok.as_i32()
        );
    }
    for handle in handles {
        assert_eq!(
            citizensdk_accept_request_sequence(handle, 1),
            CitizenSdkErrorCode::Ok.as_i32()
        );
        assert_eq!(
            citizensdk_accept_request_sequence(handle, 1),
            CitizenSdkErrorCode::Conflict.as_i32()
        );
        assert_eq!(
            citizensdk_accept_request_sequence(handle, 3),
            CitizenSdkErrorCode::Conflict.as_i32()
        );
        assert_eq!(
            citizensdk_accept_request_sequence(handle, 2),
            CitizenSdkErrorCode::Ok.as_i32()
        );
        assert_eq!(
            unsafe { citizensdk_destroy(handle) },
            CitizenSdkErrorCode::Ok.as_i32()
        );
        assert_eq!(
            citizensdk_accept_request_sequence(handle, 3),
            CitizenSdkErrorCode::InvalidHandle.as_i32()
        );
    }
    assert_eq!(
        citizensdk_accept_request_sequence(0, 1),
        CitizenSdkErrorCode::InvalidHandle.as_i32()
    );
}

#[test]
fn destroy_from_callback_is_busy_before_any_lifecycle_side_effect() {
    let resources = resources::Resources::new(citizensdk::capability::Modules::CHAIN);
    let mut handle = 0;
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN,
                &resources.config(),
                &mut handle,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    HANDLE.store(handle, Ordering::SeqCst);
    assert_eq!(
        unsafe {
            citizensdk_set_event_callback(handle, Some(destroy_from_callback), std::ptr::null_mut())
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while DESTROY_CODE.load(Ordering::SeqCst) == -1 {
        assert!(Instant::now() < deadline, "callback destroy timed out");
        std::thread::yield_now();
    }
    assert_eq!(
        DESTROY_CODE.load(Ordering::SeqCst),
        CitizenSdkErrorCode::Busy.as_i32()
    );
    let mut lifecycle = 0;
    assert_eq!(
        unsafe { citizensdk_get_lifecycle(handle, &mut lifecycle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(lifecycle, CitizenSdkLifecycle::Created as u32);
    assert_eq!(
        unsafe { citizensdk_set_event_callback(handle, None, std::ptr::null_mut()) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_destroy(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
}

}
