//! 通过公开C接口验证真实能力快照及回调重入的接纳边界。 / Verify the real capability snapshot and the acceptance boundary of callback re-entry through the public C interface.

#![allow(unsafe_code)]
#![cfg(all(feature = "chain", feature = "transactions"))]

mod resources;
use {citizensdk::abi, citizensdk::store};
use std::ffi::c_void;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicI32;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use citizensdk::abi::citizensdk_create;
use citizensdk::abi::citizensdk_destroy;
use citizensdk::abi::citizensdk_get_capabilities;
use citizensdk::abi::citizensdk_set_event_callback;
use citizensdk::abi::citizensdk_subscribe_capability_changes;
use citizensdk::abi::citizensdk_unsubscribe_capability_changes;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCapabilityName;
use citizensdk::abi::value::CitizenSdkCapabilityReason;
use citizensdk::abi::value::CitizenSdkCapabilitySnapshot;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkErrorCode;
use citizensdk::abi::value::CitizenSdkEvent;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;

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

unsafe extern "C" fn ignore_event(_context: *mut c_void, _event: *const CitizenSdkEvent) {}

static SUB_HANDLE: AtomicU64 = AtomicU64::new(0);
static SUB_ARMED: AtomicBool = AtomicBool::new(false);
static SUB_CODE: AtomicI32 = AtomicI32::new(-1);
static SUB_INITIAL_EVENTS: AtomicUsize = AtomicUsize::new(0);

static START_SUB_HANDLE: AtomicU64 = AtomicU64::new(0);
static START_SUB_ARMED: AtomicBool = AtomicBool::new(false);
static START_SUB_CODE: AtomicI32 = AtomicI32::new(-1);

unsafe extern "C" fn unsubscribe_from_callback(
    _context: *mut c_void,
    _event: *const CitizenSdkEvent,
) {
    SUB_INITIAL_EVENTS.fetch_add(1, Ordering::SeqCst);
    if SUB_ARMED.load(Ordering::SeqCst) && SUB_CODE.load(Ordering::SeqCst) == -1 {
        let handle = SUB_HANDLE.load(Ordering::SeqCst);
        // SAFETY：这是故意测试回调线程死锁预检的。 / SAFETY: this intentionally tests the callback-thread deadlock preflight.
        let code = unsafe { citizensdk_unsubscribe_capability_changes(handle) };
        SUB_CODE.store(code, Ordering::SeqCst);
    }
}

unsafe extern "C" fn subscribe_from_callback(
    _context: *mut c_void,
    _event: *const CitizenSdkEvent,
) {
    if START_SUB_ARMED.load(Ordering::SeqCst) && START_SUB_CODE.load(Ordering::SeqCst) == -1 {
        let handle = START_SUB_HANDLE.load(Ordering::SeqCst);
        // 安全要求：此处刻意测试有界发布的死锁预检。 / SAFETY: this intentionally tests bounded-publication deadlock preflight.
        let code = unsafe { citizensdk_subscribe_capability_changes(handle) };
        START_SUB_CODE.store(code, Ordering::SeqCst);
    }
}

#[test]
fn snapshot_always_contains_ten_truthful_capabilities() {
    let resources = resources::Resources::new(
        citizensdk::capability::Modules::CHAIN | citizensdk::capability::Modules::TRANSACTIONS,
    );
    let mut handle = 0;
    // SAFETY：打包输入和输出指针有效。 / SAFETY: packaged inputs and output pointer are valid.
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN | citizensdk::capability::Modules::TRANSACTIONS,
                &resources.config(),
                &mut handle,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let mut snapshot = CitizenSdkCapabilitySnapshot::default();
    // SAFETY：版本输出和实例句柄有效。 / SAFETY: versioned output and instance handle are valid.
    assert_eq!(
        unsafe { citizensdk_get_capabilities(handle, &mut snapshot) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(snapshot.count, 10);
    let names: Vec<_> = snapshot.statuses.iter().map(|value| value.name).collect();
    assert_eq!(names, (1_u32..=10).collect::<Vec<_>>());
    let chain = &snapshot.statuses[CitizenSdkCapabilityName::ChainRead as usize - 1];
    assert_eq!(chain.ready, 0);
    for (name, compiled) in [
        (
            CitizenSdkCapabilityName::TransactionBuild,
            cfg!(feature = "transactions"),
        ),
        (
            CitizenSdkCapabilityName::WalletProfile,
            cfg!(feature = "wallet"),
        ),
        (
            CitizenSdkCapabilityName::LocalSigning,
            cfg!(feature = "signing"),
        ),
        (
            CitizenSdkCapabilityName::HardwareVault,
            cfg!(feature = "wallet") || cfg!(feature = "signing"),
        ),
        (
            CitizenSdkCapabilityName::UserAuthentication,
            cfg!(feature = "wallet") || cfg!(feature = "signing"),
        ),
        (CitizenSdkCapabilityName::History, cfg!(feature = "history")),
        (
            CitizenSdkCapabilityName::BackgroundSync,
            cfg!(feature = "history"),
        ),
    ] {
        let status = &snapshot.statuses[name as usize - 1];
        // 纯链实例没有钱包/历史资源，不等于当前完整构建删掉了这些功能。 / The pure chain instance has no wallet/historical resources, which does not mean that the current complete construction has deleted these functions.
        assert_eq!(status.supported, u8::from(compiled));
        let selected = name == CitizenSdkCapabilityName::TransactionBuild;
        assert_eq!(status.enabled, u8::from(selected));
        assert_eq!(status.ready, 0);
        assert_eq!(
            status.reason,
            if compiled && selected {
                // 未启动的纯链实例没有同步事实；不再伪报缺少热钱包依赖。 / Unstarted pure chain instances do not have synchronization facts; no longer falsely report the lack of hot wallet dependence.
                CitizenSdkCapabilityReason::ChainUnsynced
            } else if compiled {
                CitizenSdkCapabilityReason::HostDisabled
            } else {
                CitizenSdkCapabilityReason::BuildUnsupported
            } as u32
        );
    }

    // SAFETY：回调没有上下文，对注册仍然有效。 / SAFETY: callback has no context and remains valid for the registration.
    assert_eq!(
        unsafe { citizensdk_set_event_callback(handle, Some(ignore_event), std::ptr::null_mut()) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    // SAFETY：注册回调接收初始和后期修订。 / SAFETY: registered callback receives the initial and later revisions.
    assert_eq!(
        unsafe { citizensdk_subscribe_capability_changes(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_unsubscribe_capability_changes(handle) },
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

#[test]
fn unsubscribe_from_callback_is_rejected_before_monitor_join() {
    let resources = resources::Resources::new(
        citizensdk::capability::Modules::CHAIN | citizensdk::capability::Modules::TRANSACTIONS,
    );
    let mut handle = 0;
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN | citizensdk::capability::Modules::TRANSACTIONS,
                &resources.config(),
                &mut handle,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    SUB_HANDLE.store(handle, Ordering::SeqCst);
    SUB_ARMED.store(false, Ordering::SeqCst);
    SUB_CODE.store(-1, Ordering::SeqCst);
    SUB_INITIAL_EVENTS.store(0, Ordering::SeqCst);
    assert_eq!(
        unsafe {
            citizensdk_set_event_callback(
                handle,
                Some(unsubscribe_from_callback),
                std::ptr::null_mut(),
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let initial_deadline = Instant::now() + Duration::from_secs(3);
    while SUB_INITIAL_EVENTS.load(Ordering::SeqCst) < 2 {
        assert!(
            Instant::now() < initial_deadline,
            "initial events timed out"
        );
        std::thread::yield_now();
    }
    SUB_ARMED.store(true, Ordering::SeqCst);
    assert_eq!(
        unsafe { citizensdk_subscribe_capability_changes(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while SUB_CODE.load(Ordering::SeqCst) == -1 {
        assert!(Instant::now() < deadline, "unsubscribe callback timed out");
        std::thread::yield_now();
    }
    assert_eq!(
        SUB_CODE.load(Ordering::SeqCst),
        CitizenSdkErrorCode::Busy.as_i32()
    );
    SUB_ARMED.store(false, Ordering::SeqCst);
    assert_eq!(
        unsafe { citizensdk_unsubscribe_capability_changes(handle) },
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

#[test]
fn subscribe_from_callback_is_rejected_before_monitor_start() {
    let resources = resources::Resources::new(
        citizensdk::capability::Modules::CHAIN | citizensdk::capability::Modules::TRANSACTIONS,
    );
    let mut handle = 0;
    assert_eq!(
        unsafe {
            citizensdk_create(
                &options(),
                citizensdk::capability::Modules::CHAIN | citizensdk::capability::Modules::TRANSACTIONS,
                &resources.config(),
                &mut handle,
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    START_SUB_HANDLE.store(handle, Ordering::SeqCst);
    START_SUB_CODE.store(-1, Ordering::SeqCst);
    START_SUB_ARMED.store(true, Ordering::SeqCst);
    assert_eq!(
        unsafe {
            citizensdk_set_event_callback(
                handle,
                Some(subscribe_from_callback),
                std::ptr::null_mut(),
            )
        },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while START_SUB_CODE.load(Ordering::SeqCst) == -1 {
        assert!(Instant::now() < deadline, "subscribe callback timed out");
        std::thread::yield_now();
    }
    assert_eq!(
        START_SUB_CODE.load(Ordering::SeqCst),
        CitizenSdkErrorCode::Busy.as_i32()
    );

    // BUSY是纯粹的预检：回调返回后，同样的 订阅仍然成功，并且可以干净利落地加入。
    // BUSY was a pure preflight: after the callback returns, the same
    // subscription still succeeds and can be cleanly joined.
    START_SUB_ARMED.store(false, Ordering::SeqCst);
    assert_eq!(
        unsafe { citizensdk_subscribe_capability_changes(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
    assert_eq!(
        unsafe { citizensdk_unsubscribe_capability_changes(handle) },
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
