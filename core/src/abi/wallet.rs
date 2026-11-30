//! 提供账户和钱包C接口，同步接收敏感输入并管理受控私钥查看资源。 / Provide account and wallet C interface, receive sensitive input synchronously and manage controlled private key to view resources.

use std::collections::HashMap;
use std::panic::catch_unwind;
use std::panic::AssertUnwindSafe;
use std::ptr;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;

use crate::chain::AccountId32;
use crate::chain::FinalizedAccountBalance;
use crate::capability::Modules;
use crate::wallet::vault::SecretBuffer;
use crate::sign::SigningIntent;
use crate::sign::SigningTransform;
use crate::wallet::model::WalletAccount;
use crate::wallet::model::WalletOrigin;
use crate::wallet::model::WalletProfile;
use crate::wallet::model::WalletRecord;
use crate::wallet::model::WalletSignMode;
#[cfg(feature = "chain")]
use crate::chain::account::BestFeeSnapshot;
use crate::error::EngineError;
use crate::wallet::PreparedWalletCreation;
use crate::wallet::input::WalletWordCount;
use zeroize::Zeroizing;

use crate::abi::accept_and_write;
use crate::abi::block_to_abi;
use crate::abi::copy_to_host;
use crate::abi::copy_view;
use crate::abi::error::FfiError;
use crate::abi::error::FfiResult;
use crate::abi::ffi_status;

use crate::abi::ownership;
use crate::abi::ownership::DefaultAccountChangePayload;
use crate::abi::ownership::ResultPayload;
use crate::abi::ownership::SigningOutcomePayload;
use crate::abi::read_versioned;
use crate::abi::require_output;
use crate::abi::value::*;
use crate::abi::validate_output_versioned;
use crate::abi::wrong_result;
use crate::abi::MAX_ABI_INPUT_BYTES;
use crate::runtime::Runtime;

/// 载荷字段采用明确struct而不是Value覆盖：serde自动拒绝重复键、缺字段和未知字段。 / The load field is covered with explicit struct instead of Value: serde automatically rejects duplicate keys, missing fields and unknown fields.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PayloadTagFields {
    op_tag: u8,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PayloadRoleAccessFields {
    cid_number: String,
    institution_code: String,
    kind: u8,
    signer_public_key: String,
    timestamp: String,
    nonce: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PayloadClearingDecryptFields {
    cid_number: String,
    signer_public_key: String,
    timestamp: String,
    nonce: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PayloadEmptyFields {}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PayloadU64Fields {
    value: String,
}

fn payload_fields<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> FfiResult<T> {
    serde_json::from_slice(bytes).map_err(|_| FfiError::invalid("载荷字段结构无效"))
}
fn payload_hex<const N: usize>(text: &str) -> FfiResult<[u8; N]> {
    let raw = text
        .strip_prefix("0x")
        .ok_or_else(|| FfiError::invalid("载荷字节前缀无效"))?;
    if raw.len() != N * 2
        || !raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(FfiError::invalid("载荷字节长度或编码无效"));
    }
    let mut result = [0; N];
    for (index, pair) in raw.as_bytes().chunks_exact(2).enumerate() {
        let digit = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
        result[index] = (digit(pair[0]) << 4) | digit(pair[1]);
    }
    Ok(result)
}
fn payload_u64(text: &str) -> FfiResult<u64> {
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(FfiError::invalid("载荷整数必须是规范u64十进制"));
    }
    text.parse()
        .map_err(|_| FfiError::invalid("载荷整数超出u64"))
}

fn encode_payload(kind: u32, fields: &[u8], payload: &[u8]) -> FfiResult<Vec<u8>> {
    use {crate::sign::encode_signing_payload, crate::sign::SigningPayload};
    if !matches!(kind, 1 | 5) && !payload.is_empty() {
        return Err(FfiError::invalid("此载荷种类不接收附加字节"));
    }
    Ok(match kind {
        1 => {
            let f: PayloadTagFields = payload_fields(fields)?;
            encode_signing_payload(SigningPayload::Message {
                op_tag: f.op_tag,
                scale_payload: payload,
            })?
        }
        2 => {
            let f: PayloadTagFields = payload_fields(fields)?;
            encode_signing_payload(SigningPayload::BinaryPrefix { op_tag: f.op_tag })?
        }
        3 => {
            let f: PayloadRoleAccessFields = payload_fields(fields)?;
            encode_signing_payload(SigningPayload::RoleAccess {
                cid_number: &f.cid_number,
                institution_code: payload_hex(&f.institution_code)?,
                kind: f.kind,
                signer_public_key: payload_hex(&f.signer_public_key)?,
                timestamp: payload_u64(&f.timestamp)?,
                nonce: payload_hex(&f.nonce)?,
            })?
        }
        4 => {
            let f: PayloadClearingDecryptFields = payload_fields(fields)?;
            encode_signing_payload(SigningPayload::ClearingDecrypt {
                cid_number: &f.cid_number,
                signer_public_key: payload_hex(&f.signer_public_key)?,
                timestamp: payload_u64(&f.timestamp)?,
                nonce: payload_hex(&f.nonce)?,
            })?
        }
        5 => {
            let _: PayloadEmptyFields = payload_fields(fields)?;
            let text = std::str::from_utf8(payload)
                .map_err(|_| FfiError::invalid("SCALE字符串必须是UTF8"))?;
            encode_signing_payload(SigningPayload::ScaleString(text))?
        }
        6 => {
            let f: PayloadU64Fields = payload_fields(fields)?;
            encode_signing_payload(SigningPayload::U64Le(payload_u64(&f.value)?))?
        }
        _ => return Err(FfiError::invalid("未知签名载荷原语")),
    })
}

/// 无实例、无金库的纯编码；大载荷与小型字段分开传入，避免JSON十六进制放大。 / Pure encoding without an instance or vault; pass large payloads separately from small fields to avoid JSON hexadecimal expansion.
/// # # 安全要求 / Safety
/// 输入必须在同步调用期间可读；输出按capacity提供，out_required必须可写。 / The input must be readable during the synchronous call; the output must be provided by capacity, and out_required must be wrable.
#[no_mangle]
/// 读取连续、已验证的 finalized 区块范围。 / Read the continuous and verified finalized block range.
/// # # 安全要求 / Safety
/// out_request_id 可写。 / out_request_id can be written.
pub unsafe extern "C" fn citizensdk_get_finalized_block_range(
    handle: CitizenSdkHandle, start: u64, end: u64, out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(feature = "chain")]
    { ffi_status(|| {
        crate::chain::validated_finalized_block_range_len(start, end)?;
        let runtime = crate::abi::ownership::get_instance(handle)?;
        runtime.provider()?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_provider_capabilities()?;
            let blocks = runtime.drive(runtime.engine().finalized_block_range(start, end))??;
            Ok(ResultPayload::BlockRange(blocks))
        })
    }) }
    #[cfg(not(feature = "chain"))]
    { let _ = (handle, start, end, out_request_id);
      ffi_status(|| Err(module_unsupported("chain"))) }
}

#[no_mangle]
/// 只复制本次范围的数量及指定块；out_block 为 NULL 时只读数量。 / Only copy the number of this range and the specified block; when out_block is NULL, the read-only quantity.
/// # # 安全要求 / Safety
/// out_count 必须可写，非 NULL 的 out_block 必须是受支持的可写 ABI 值。 / out_count must be writable, and non-NULL out_block must be a supported writable ABI value.
pub unsafe extern "C" fn citizensdk_result_get_block_range(
    result: CitizenSdkResultHandle, index: u32, out_count: *mut u32,
    out_block: *mut CitizenSdkBlockRef,
) -> i32 {
    ffi_status(|| {
        require_output(out_count, "block range count")?;
        let (count, block) = ownership::with_result(result, |owned| {
            let ResultPayload::BlockRange(blocks) = &owned.payload else {
                return Err(wrong_result("block range"));
            };
            let count = checked_count(blocks.len(), "block range")?;
            let block = if out_block.is_null() { None } else {
                let value = blocks.get(index as usize).ok_or_else(|| FfiError::invalid("block range index"))?;
                Some(block_to_abi((*value).into()))
            };
            Ok((count, block))
        })?;
        if let Some(block) = block {
            validate_output_versioned(out_block, "block range item")?;
            ptr::write(out_block, block);
        }
        ptr::write(out_count, count);
        Ok(())
    })
}

#[no_mangle]
/// 同步处理公开链协议字节；调用方不传入节点或宿主回调。 / Synchronously process the public chain protocol bytes; the caller does not pass the node or host callback.
/// # # 安全要求 / Safety
/// 输入在本调用期间可读；out_required 及提供的输出缓冲区可写。 / The input is readable during this call; out_required and the output buffer provided can be written.
pub unsafe extern "C" fn citizensdk_chain_codec(
    metadata: CitizenSdkBytesView,
    request: CitizenSdkBytesView,
    output: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    #[cfg(feature = "chain")]
    { ffi_status(|| {
        let metadata = copy_view(metadata, "runtime metadata", 8 * 1024 * 1024)?;
        let request = copy_view(request, "chain codec request", 1024 * 1024)?;
        let value = crate::chain::codec::chain_codec(&metadata, &request)?;
        copy_to_host(value, output, capacity, out_required)
    }) }
    #[cfg(not(feature = "chain"))]
    { let _ = (metadata, request, output, capacity, out_required);
      ffi_status(|| Err(module_unsupported("chain"))) }
}

#[no_mangle]
pub unsafe extern "C" fn citizensdk_encode_signing_payload(
    payload_kind: u32,
    fields_json: CitizenSdkBytesView,
    payload_bytes: CitizenSdkBytesView,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        let fields = copy_view(fields_json, "payload fields", 4096)?;
        let payload = copy_view(payload_bytes, "payload", MAX_ABI_INPUT_BYTES)?;
        let output = encode_payload(payload_kind, &fields, &payload)?;
        copy_to_host(&output, buffer, capacity, out_required)
    })
}
const MAX_WALLET_SECRET_INPUT_BYTES: usize = 1024;
const MAX_NAME_INPUT_BYTES: usize = 1024;
// 传入批次与热账户可选序号独立；保留现有C接口批次数量边界。 / The input batch is independent of the optional serial number of the hot account; the existing C interface batch quantity boundary is retained.
const MAX_ACCOUNT_BATCH: usize = 1990;
const MAX_WALLET_CATALOG_ACCOUNTS: usize =
    crate::wallet::model::MAX_WALLET_ACCOUNTS + crate::wallet::model::MAX_COLD_WALLET_ACCOUNTS;

/// 钱包写入沿同一请求调度器执行；额外预留失效事件，不复制请求/取消状态机。 / Wallet writing is executed along the same request dispatcher; additional invalidation events are reserved, and the request/cancellation status machine is not copied.
/// 即使清理在持久提交后失败也必须通知回读，不能把“返回错误”等同“目录未改变”。 / Request a reread even if cleanup fails after a persistent commit; an error return does not imply an unchanged directory.
unsafe fn accept_wallet_change_and_write<F>(
    runtime: Arc<Runtime>,
    out_request_id: *mut CitizenSdkRequestId,
    cancellable: bool,
    operation: F,
) -> FfiResult<()>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<crate::abi::requests::RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    require_output(out_request_id, "out_request_id")?;
    let notification = runtime.reserve_wallet_changed()?;
    let request_id = crate::abi::requests::accept(
        runtime,
        cancellable,
        move |runtime, request_id, cancellation| {
            let outcome = operation(runtime, request_id, cancellation);
            // 槽已预留，正常发送不会QueueFull；dispatcher损坏由既有生命周期处理。 / The slot has been reserved, and the normal transmission will not QueueFull; dispatcher damage is handled by the existing lifecycle.
            // 通知错误不得把已经提交的业务结果改写成“未提交”，诱导宿主重复操作。 / Notification errors shall not rewrite the submitted business results to "not submitted" to induce the host to repeat the operation.
            let _ = runtime.publish_wallet_changed(notification);
            outcome
        },
    )?;
    ptr::write(out_request_id, request_id);
    Ok(())
}

/// 取消必须排空已受理的金库回调；Core在认证后、保存边界重新检查，不能丢弃借用。 / Cancellation must drain accepted vault callbacks; Core rechecks after authentication and at the save boundary, without abandoning a borrow.
/// 已经完成持久提交时保留成功结果，避免误报取消导致重复添加。 / Keep the successful result when the persistent submission has been completed to avoid repeated additions caused by false alarm cancellation.
async fn add_accounts_or_cancellation<F, T>(
    operation: F,
    cancellation: Option<crate::abi::requests::RequestCancellation>,
    cancelled: Arc<AtomicBool>,
) -> Result<T, EngineError>
where
    F: std::future::Future<Output = Result<T, EngineError>>,
{
    use futures_util::FutureExt;
    let Some(cancellation) = cancellation else {
        return operation.await;
    };
    let operation = operation.fuse();
    let cancellation = cancellation.fuse();
    futures_util::pin_mut!(operation, cancellation);
    futures_util::select_biased! {
        _ = cancellation => { cancelled.store(true, Ordering::Release); operation.await },
        result = operation => result,
    }
}

struct PrivateKeyViewSlot {
    view_id: u64,
    request_id: CitizenSdkRequestId,
    runtime: Arc<Runtime>,
    core: Arc<crate::engine::InternalPrivateKeyView>,
    callbacks: CitizenSdkPrivateKeyReceiverV1,
}

static NEXT_PRIVATE_KEY_VIEW: AtomicU64 = AtomicU64::new(1);
static PRIVATE_KEY_VIEWS: OnceLock<Mutex<HashMap<u64, Arc<PrivateKeyViewSlot>>>> = OnceLock::new();

fn private_key_views() -> &'static Mutex<HashMap<u64, Arc<PrivateKeyViewSlot>>> {
    PRIVATE_KEY_VIEWS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn module_unsupported(module: &str) -> FfiError {
    FfiError::new(
        CitizenSdkErrorCode::Unsupported,
        format!("{module} module is not compiled"),
    )
}

fn private_key_view_slot(
    handle: CitizenSdkHandle,
    view_id: u64,
) -> FfiResult<Arc<PrivateKeyViewSlot>> {
    crate::abi::ownership::get_instance(handle)?;
    private_key_views()
        .lock()
        .map_err(|_| FfiError::internal("安全查看注册表已损坏"))?
        .get(&view_id)
        .filter(|slot| slot.runtime.handle() == handle)
        .cloned()
        .ok_or_else(|| {
            FfiError::new(
                CitizenSdkErrorCode::NotFound,
                "查看不属于此 SDK 实例或已结束",
            )
        })
}

fn private_key_view_error(code: CitizenSdkErrorCode) -> EngineError {
    if code == CitizenSdkErrorCode::Cancelled {
        EngineError::Cancelled
    } else {
        crate::wallet::host::host_error(code, "SDK 内部安全查看阶段失败").into()
    }
}

/// 所有回调都在注册表和 Core 通知锁之外执行；通知本身算在生命周期排空中。 / Execute every callback outside registry and Core notification locks; notification itself counts toward lifecycle draining.
fn pump_private_key_view(slot: &Arc<PrivateKeyViewSlot>) -> FfiResult<()> {
    if let Some(outcome) = slot.core.take_notification()? {
        let code = outcome.map_or_else(
            |error| FfiError::from(error).code,
            |_| CitizenSdkErrorCode::Ok,
        );
        let settled = slot
            .callbacks
            .settled
            .ok_or_else(|| FfiError::internal("安全查看 settled 回调缺失"))?;
        // SAFETY: open 已验证函数存在；Core notifying 租约阻止反调 finish 提前释放 context。 / SAFETY: open verified function exists; Core notifying lease prevents reverse finish to release context in advance.
        unsafe { settled(slot.callbacks.context, slot.view_id, code as i32) };
        slot.core.finish_notification()?;
    }
    if let Some(outcome) = slot.core.take_completion()? {
        private_key_views()
            .lock()
            .map_err(|_| FfiError::internal("安全查看注册表已损坏"))?
            .remove(&slot.view_id);
        slot.runtime.complete_request(
            slot.request_id,
            outcome
                .map(|()| ResultPayload::Empty)
                .map_err(FfiError::from),
        );
    }
    Ok(())
}

fn enqueue_private_key_view(slot: &Arc<PrivateKeyViewSlot>) -> FfiResult<()> {
    let display = slot
        .callbacks
        .receive
        .ok_or_else(|| FfiError::internal("安全查看 display 回调缺失"))?;
    let job = Arc::clone(slot);
    crate::abi::requests::execute_private_view(move || {
        // 捕获整个阶段的 Rust panic，不打印秘密或 panic payload；授权 future 不做取消竞速。 / Capture the whole stage of Rust panic, do not print secret or panic payload; authorize future do not cancel the race.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            job.runtime
                .drive(job.core.run_work(|bytes| {
                    // SAFETY: Core 已复核账户/代际/公钥/取消状态，bytes 仅在本次同步调用内有效。 / SAFETY: Core has reviewed the account/generational/public key/cancellation status, and bytes is only valid in this synchronization call.
                    let code = unsafe {
                        display(
                            job.callbacks.context,
                            job.view_id,
                            CitizenSdkBytesView {
                                data: bytes.as_ptr(),
                                len: bytes.len() as u64,
                            },
                        )
                    };
                    match crate::abi::value::decode_host_error_code(code) {
                        Ok(CitizenSdkErrorCode::Ok) => Ok(()),
                        Ok(code) => Err(private_key_view_error(code)),
                        Err(_) => Err(private_key_view_error(CitizenSdkErrorCode::Internal)),
                    }
                }))
                .map_err(|error| private_key_view_error(error.code))?
        }))
        .unwrap_or_else(|_| Err(private_key_view_error(CitizenSdkErrorCode::Panic)));
        if let Err(error) = outcome {
            let _ = job.core.fail(error);
        }
        // working 仍为真时先发阶段通知，settled 内 finish 也不能提前结束此作业。 / When working is still true, the advance stage notification is issued, and the finish in the settled cannot end this homework in advance.
        let _ = pump_private_key_view(&job);
        let _ = job.core.release_work();
        if matches!(job.core.reserve_work(), Ok(true)) {
            if let Err(error) = enqueue_private_key_view(&job) {
                let _ = job.core.fail(private_key_view_error(error.code));
                let _ = job.core.release_work();
            }
        }
        let _ = pump_private_key_view(&job);
    })
}

/// # # 安全要求 / Safety
/// 接收表和输出必须有效，context必须存续到唯一最终request；receive不得反调Core，settled可调用finish。 / The receiving table and output must be valid, and the context must survive to the only final request; receive must not reverse Core, and settled can call finish.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_private_key_open(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    view: *const CitizenSdkPrivateKeyReceiverV1,
    out_view_id: *mut u64,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    ffi_status(|| {
        if !cfg!(feature = "wallet") {
            return Err(module_unsupported("wallet"));
        }
        require_output(out_view_id, "view id")?;
        require_output(out_request_id, "request id")?;
        if account_id.is_null() {
            return Err(FfiError::invalid("account_id is null"));
        }
        let callbacks = read_versioned(view, "private-key receiver")?;
        if callbacks.context.is_null()
            || callbacks.receive.is_none()
            || callbacks.settled.is_none()
            || callbacks.authorizing.is_none()
        {
            return Err(FfiError::invalid(
                "私钥交付必须提供非空接收上下文和完整回调",
            ));
        }
        let runtime = crate::abi::ownership::get_instance(handle)?;
        let view_id = NEXT_PRIVATE_KEY_VIEW
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                value.checked_add(1).filter(|next| *next != 0)
            })
            .map_err(|_| FfiError::internal("安全查看编号已耗尽"))?;
        let private_key_view_vault =
            runtime.private_key_view_vault(Arc::new(move |operation_id| {
                let status = callbacks.authorize(view_id, operation_id);
                if status != CitizenSdkErrorCode::Ok as i32 {
                    // 在实际 unwrap 派发前保留查看的精确取消语义；普通金库仍独立映射认证取消10。 / Preserve the exact reveal-cancellation semantics until unwrap is actually dispatched; ordinary vault operations still independently map authentication cancellation to 10.
                    if let Ok(slot) = private_key_view_slot(handle, view_id) {
                        let code = crate::abi::value::decode_host_error_code(status)
                            .unwrap_or(CitizenSdkErrorCode::Internal);
                        let _ = slot.core.fail(private_key_view_error(code));
                    }
                }
                status
            }));
        let core = runtime.engine().internal_private_key_view(
            AccountId32::from_bytes(ptr::read(account_id).bytes),
            private_key_view_vault,
        )?;
        let (request_id, _) = runtime.begin_request(false)?;
        let slot = Arc::new(PrivateKeyViewSlot {
            view_id,
            request_id,
            runtime,
            core,
            callbacks,
        });
        let accepted = (|| {
            private_key_views()
                .lock()
                .map_err(|_| FfiError::internal("安全查看注册表已损坏"))?
                .insert(view_id, Arc::clone(&slot));
            if !slot.core.reserve_work()? {
                return Err(FfiError::internal("安全查看准备未登记"));
            }
            enqueue_private_key_view(&slot)
        })();
        if let Err(error) = accepted {
            if let Ok(mut registry) = private_key_views().lock() {
                registry.remove(&view_id);
            }
            slot.runtime.reject_request(request_id);
            return Err(error);
        }
        // 已接受阶段可以先于此处完成；原生必须按 context/view_id 处理早到通知。 / The accepted stage can be completed before here; the native must process the early arrival notification according to context/view_id.
        ptr::write(out_view_id, view_id);
        ptr::write(out_request_id, request_id);
        Ok(())
    })
}

/// # # 安全要求 / Safety
/// 宿主明确确认后调用；成功只代表登记，不表示设备授权或秘密交付已完成。 / Call after explicit host confirmation; success indicates registration only, not completed device authorization or secret delivery.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_private_key_reveal(
    handle: CitizenSdkHandle,
    view_id: u64,
) -> i32 {
    ffi_status(|| {
        if !cfg!(feature = "wallet") {
            return Err(module_unsupported("wallet"));
        }
        let slot = private_key_view_slot(handle, view_id)?;
        slot.core.confirm()?;
        if slot.core.reserve_work()? {
            if let Err(error) = enqueue_private_key_view(&slot) {
                slot.core.fail(private_key_view_error(error.code))?;
                slot.core.release_work()?;
                pump_private_key_view(&slot)?;
                return Err(error);
            }
        }
        Ok(())
    })
}

/// # # 安全要求 / Safety
/// 撤销只能阻止显示，不能释放仍在授权中的宿主上下文或代替 finish。 / Undo can only prevent the display, but cannot release the host context that is still under authorization or replace finish.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_private_key_cancel(
    handle: CitizenSdkHandle,
    view_id: u64,
) -> i32 {
    ffi_status(|| {
        if !cfg!(feature = "wallet") {
            return Err(module_unsupported("wallet"));
        }
        let slot = private_key_view_slot(handle, view_id)?;
        slot.core.cancel()?;
        pump_private_key_view(&slot)
    })
}

/// # # 安全要求 / Safety
/// SDK接收副本已清零后调用；宿主负责清屏，context仍须保有至真实request终态。 / The SDK receives the call after it is cleared; the host is responsible for clearing the screen, and the context must still be kept to the real request end state.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_private_key_finish(
    handle: CitizenSdkHandle,
    view_id: u64,
) -> i32 {
    ffi_status(|| {
        if !cfg!(feature = "wallet") {
            return Err(module_unsupported("wallet"));
        }
        let slot = private_key_view_slot(handle, view_id)?;
        slot.core.finish()?;
        pump_private_key_view(&slot)
    })
}

struct PreparedWalletEntry {
    owner: CitizenSdkHandle,
    prepared: PreparedWalletCreation,
}

enum PreparedWalletSlot {
    Available(PreparedWalletEntry),
    Claimed { owner: CitizenSdkHandle },
}

struct PreparedWalletClaim {
    handle: CitizenSdkPreparedWalletHandle,
    owner: CitizenSdkHandle,
    prepared: Option<PreparedWalletCreation>,
    consumed: bool,
}

impl PreparedWalletClaim {
    fn consume(mut self) -> FfiResult<PreparedWalletCreation> {
        let mut registry = lock_prepared_wallets()?;
        match registry.remove(&self.handle) {
            Some(PreparedWalletSlot::Claimed { owner }) if owner == self.owner => {}
            Some(slot) => {
                registry.insert(self.handle, slot);
                return Err(FfiError::internal(
                    "prepared wallet claim changed before request execution",
                ));
            }
            None => {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::InvalidHandle,
                    "prepared wallet was released before request execution",
                ));
            }
        }
        self.consumed = true;
        self.prepared
            .take()
            .ok_or_else(|| FfiError::internal("prepared wallet claim is empty"))
    }
}

impl Drop for PreparedWalletClaim {
    fn drop(&mut self) {
        if self.consumed {
            return;
        }
        let Some(prepared) = self.prepared.take() else {
            return;
        };
        let mut registry = prepared_wallets()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(
            registry.get(&self.handle),
            Some(PreparedWalletSlot::Claimed { owner }) if *owner == self.owner
        ) {
            registry.insert(
                self.handle,
                PreparedWalletSlot::Available(PreparedWalletEntry {
                    owner: self.owner,
                    prepared,
                }),
            );
        }
        // 若拆卸已移除标记，在此丢弃 `prepared` 会清零恢复词，而不是复活已失效句柄。
        // If teardown already removed the marker, dropping `prepared` here
        // zeroizes the recovery phrase instead of resurrecting a dead handle.
    }
}

static NEXT_PREPARED_WALLET: AtomicU64 = AtomicU64::new(1);
static PREPARED_WALLETS: OnceLock<
    Mutex<HashMap<CitizenSdkPreparedWalletHandle, PreparedWalletSlot>>,
> = OnceLock::new();

fn prepared_wallets() -> &'static Mutex<HashMap<CitizenSdkPreparedWalletHandle, PreparedWalletSlot>>
{
    PREPARED_WALLETS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_prepared_wallets(
) -> FfiResult<MutexGuard<'static, HashMap<CitizenSdkPreparedWalletHandle, PreparedWalletSlot>>> {
    prepared_wallets()
        .lock()
        .map_err(|_| FfiError::internal("prepared wallet registry is poisoned"))
}

fn next_prepared_wallet_handle() -> FfiResult<CitizenSdkPreparedWalletHandle> {
    NEXT_PREPARED_WALLET
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1).filter(|next| *next != 0)
        })
        .map_err(|_| FfiError::internal("prepared wallet handle space is exhausted"))
}

fn insert_prepared_wallet(
    owner: CitizenSdkHandle,
    prepared: PreparedWalletCreation,
) -> FfiResult<CitizenSdkPreparedWalletHandle> {
    let handle = next_prepared_wallet_handle()?;
    let replaced = lock_prepared_wallets()?.insert(
        handle,
        PreparedWalletSlot::Available(PreparedWalletEntry { owner, prepared }),
    );
    if replaced.is_some() {
        return Err(FfiError::internal(
            "monotonic prepared wallet handle collided with an existing slot",
        ));
    }
    Ok(handle)
}

fn claim_prepared_wallet(
    handle: CitizenSdkPreparedWalletHandle,
    owner: CitizenSdkHandle,
) -> FfiResult<PreparedWalletClaim> {
    if handle == 0 {
        return Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "prepared wallet handle 0 is invalid",
        ));
    }
    let mut registry = lock_prepared_wallets()?;
    let slot = registry.remove(&handle).ok_or_else(|| {
        FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "prepared wallet is unknown or already consumed",
        )
    })?;
    match slot {
        PreparedWalletSlot::Available(entry) if entry.owner == owner => {
            registry.insert(handle, PreparedWalletSlot::Claimed { owner });
            Ok(PreparedWalletClaim {
                handle,
                owner,
                prepared: Some(entry.prepared),
                consumed: false,
            })
        }
        PreparedWalletSlot::Available(entry) => {
            registry.insert(handle, PreparedWalletSlot::Available(entry));
            Err(FfiError::new(
                CitizenSdkErrorCode::InvalidHandle,
                "prepared wallet belongs to another CitizenSDK instance",
            ))
        }
        PreparedWalletSlot::Claimed { owner: actual } => {
            registry.insert(handle, PreparedWalletSlot::Claimed { owner: actual });
            require_prepared_owner(actual, owner)?;
            Err(FfiError::new(
                CitizenSdkErrorCode::Busy,
                "prepared wallet is already being committed",
            ))
        }
    }
}

/// `Runtime`使用的拆解钩：所有未提交的恢复短语 这个实例被丢弃并归零。 宣告的条目只能共存 有一个未完成的请求，现有的销毁预飞拒绝了。
/// Teardown hook used by `Runtime`: all uncommitted recovery phrases for
/// this instance are dropped and zeroized. A claimed entry can only coexist
/// with an outstanding request, which the existing destroy preflight rejects.
pub(crate) fn drop_prepared_for_owner(owner: CitizenSdkHandle) {
    let mut registry = prepared_wallets()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    registry.retain(|_, slot| match slot {
        PreparedWalletSlot::Available(entry) => entry.owner != owner,
        PreparedWalletSlot::Claimed { owner: entry_owner } => *entry_owner != owner,
    });
}

#[no_mangle]
/// 同步复制 SDK 发行包链身份的 genesis_hash，不要求启动或联网。 / Synchronously copy the genesis_hash of the SDK distribution package chain identity, and does not require startup or networking.
///
/// # # 安全要求 / Safety
/// `out_genesis_hash` 必须可写 32 字节；调用期间不得并发销毁实例。 / `out_genesis_hash` must be able to write 32 bytes; the destruction instance must not be sent at the same time during the call.
pub unsafe extern "C" fn citizensdk_get_genesis_hash(
    handle: CitizenSdkHandle,
    out_genesis_hash: *mut u8,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (handle, out_genesis_hash);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含 chain 模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            require_output(out_genesis_hash, "out_genesis_hash")?;
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let genesis_hash = runtime.engine().genesis_hash()?;
            ptr::copy_nonoverlapping(genesis_hash.as_bytes().as_ptr(), out_genesis_hash, 32);
            Ok(())
        })
    }
}

#[no_mangle]
/// 批量读取同一 finalized 块的余额，保留输入顺序和重复项。 / Read the balance of the same finalized block in batches, and keep the input order and duplicates.
///
/// 空输入允许 NULL，仍执行 Engine 模块/生命周期门但不读取链或钱包存储。 / Empty input allows NULL, still executing the Engine module/lifecycle gate but not reading the chain or wallet storage.
/// 与其他有限链读取共用请求排空合同；受理后不支持取消。 / Share the request-draining contract with other bounded chain reads; cancellation is unsupported after acceptance.
///
/// # # 安全要求 / Safety
/// 非空 `account_ids` 必须可读 `account_count` 项，`out_request_id` 必须可写。 / Non-empty `account_ids` must be readable `account_count`, and `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_get_finalized_account_balances(
    handle: CitizenSdkHandle,
    account_ids: *const CitizenSdkAccountId,
    account_count: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (handle, account_ids, account_count, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含 chain 模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let accounts = if account_count == 0 {
                Vec::new()
            } else {
                copy_account_ids(account_ids, account_count)?
            };
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                // 非空查询独立刷新真实链就绪，不要求宿主先订阅或刷新能力。 / The non-empty query is ready to refresh the real chain independently, and does not require the host to subscribe or refresh the ability first.
                // 空查询保持零 provider/仓储访问，仍由 Engine 校验模块与生命周期。 / The empty query maintains zero provider/warehouse access, and is still verified by the Engine module and lifecycle.
                if !accounts.is_empty() {
                    runtime.refresh_chain_readiness()?;
                }
                let balances =
                    runtime.drive(runtime.engine().finalized_account_balances(accounts))??;
                Ok(ResultPayload::AccountBalances(balances))
            })
        })
    }
}

#[no_mangle]
/// 读取一个最终的CitizenChain账户余额。 / Reads one finalized CitizenChain account balance.
///
/// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
/// # Safety
/// `account_id` and `out_request_id` must be readable/writable respectively.
pub unsafe extern "C" fn citizensdk_get_finalized_account_balance(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (handle, account_id, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let balance =
                    runtime.drive(runtime.engine().finalized_account_balance(account_id))??;
                Ok(ResultPayload::AccountBalance(balance))
            })
        })
    }
}

#[no_mangle]
/// 读取准确 best 块的 Runtime nonce；这不是交易池租约。 / Reads the exact-best Runtime nonce; this is not a transaction-pool lease.
///
/// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
/// # Safety
/// `account_id` and `out_request_id` must be readable/writable respectively.
pub unsafe extern "C" fn citizensdk_get_account_nonce(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (handle, account_id, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let nonce = runtime.drive(runtime.engine().account_next_index(account_id))??;
                Ok(ResultPayload::AccountNonce(nonce))
            })
        })
    }
}

#[no_mangle]
/// 阅读一个精确的最佳费用政策和存在存款快照。 / Reads one exact-best fee policy and existential deposit snapshot.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_get_best_fee_snapshot(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (handle, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_provider_capabilities()?;
                let snapshot = runtime.drive(runtime.engine().best_fee_snapshot())??;
                Ok(ResultPayload::FeeSnapshot(snapshot))
            })
        })
    }
}

#[no_mangle]
/// 无UI校验：原因/位置与核心派生复用同一解析器，不从文案反推错误类型。 / No UI check: the reason/position and core derivation reuse the same parser, do not reverse the error type from the copy.
/// 超长输入不复制；其余输入同步复制进可清零缓冲，调用结束释放。 / Ultra-long input is not copied; the rest of the input can be copied synchronously to zero buffering, and the call is released at the end.
///
/// # # 安全要求 / Safety
/// 非空input须在声明长度内可读；out_validation须带有效ABI前缀且可写。 / Non-empty input must be readable within the declared length; out_validation must have a valid ABI prefix and be wrable.
pub unsafe extern "C" fn citizensdk_validate_wallet_input(
    input_kind: u32,
    input: CitizenSdkBytesView,
    word_count: u32,
    out_validation: *mut CitizenSdkWalletInputValidationV1,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (input_kind, input, word_count, out_validation);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含钱包模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            use crate::wallet::input::WalletInputReason;
            use crate::wallet::input::WalletInputValidation;
            validate_output_versioned(out_validation, "wallet input validation")?;
            let selected = match input_kind {
                1 if word_count == 0 => None,
                2 => Some(wallet_word_count(word_count)?),
                _ => return Err(FfiError::invalid("钱包输入类型或词数参数无效")),
            };
            if input.len != 0 && input.data.is_null() {
                return Err(FfiError::invalid("非空钱包输入的指针不能为空"));
            }
            let validation = if input.len > MAX_WALLET_SECRET_INPUT_BYTES as u64 {
                WalletInputValidation::new(WalletInputReason::InputTooLong)
            } else {
                let bytes = Zeroizing::new(copy_view(
                    input,
                    "wallet input",
                    MAX_WALLET_SECRET_INPUT_BYTES,
                )?);
                match (std::str::from_utf8(&bytes), selected) {
                    (Ok(text), Some(count)) => crate::wallet::input::wallet_mnemonic_validation(text, count),
                    (Ok(text), None) => crate::wallet::input::wallet_password_validation(text),
                    (Err(_), Some(_)) => {
                        WalletInputValidation::new(WalletInputReason::MnemonicFormat)
                    }
                    (Err(_), None) => WalletInputValidation::new(WalletInputReason::PasswordFormat),
                }
            };
            ptr::write(
                out_validation,
                CitizenSdkWalletInputValidationV1 {
                    reason: validation.reason as u32,
                    position: validation.position.map_or(u32::MAX, |index| index as u32),
                    ..CitizenSdkWalletInputValidationV1::default()
                },
            );
            Ok(())
        })
    }
}

#[no_mangle]
/// 同步查询本地官方词表，最多六词，以 LF 分隔且无尾随 LF/NUL。 / Synchronously query the local official word list, up to six words, separated by LF and without tailing LF/NUL.
/// 容量不足时不部分写入；查询所需长度不要求提供输出缓冲区。 / When the capacity is insufficient, it is not partially written; the length required for the query does not require an output buffer.
///
/// # # 安全要求 / Safety
/// `prefix` 必须可读；`out_required` 必须可写；非空输出缓冲按容量可写。 / `prefix` must be readable; `out_required` must be wrable; non-empty output buffers can be written by capacity.
pub unsafe extern "C" fn citizensdk_wallet_word_suggestions(
    prefix: CitizenSdkBytesView,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (prefix, buffer, capacity, out_required);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            require_output(out_required, "out_required")?;
            ptr::write(out_required, 0);
            let prefix = secret_utf8(prefix, "wallet word prefix", MAX_WALLET_SECRET_INPUT_BYTES)?;
            let words = crate::wallet::input::wallet_word_suggestions(&prefix)?;
            copy_to_host(words.join("\n"), buffer, capacity, out_required)
        })
    }
}

/// 仅本地公开目录使用此接纳入口；所有者、结果预留和关闭门仍归Runtime。 / Only the local public directory uses this reception entrance; the owner, result reservation and closed door still belong to Runtime.
unsafe fn accept_catalog_and_write<F>(
    runtime: Arc<Runtime>,
    out: *mut CitizenSdkRequestId,
    operation: F,
) -> FfiResult<()>
where
    F: FnOnce(
            &Arc<Runtime>,
            CitizenSdkRequestId,
            Option<crate::abi::requests::RequestCancellation>,
        ) -> FfiResult<ResultPayload>
        + Send
        + 'static,
{
    require_output(out, "out_request_id")?;
    let request = crate::abi::requests::accept_catalog(runtime, operation)?;
    ptr::write(out, request);
    Ok(())
}

#[no_mangle]
/// 加载当前公开钱包资料，不导出任何秘密。 / Loads the current public wallet profile without exporting any secret.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_get_wallet_profile(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_catalog_and_write(runtime, out_request_id, move |runtime, _, _| {
                crate::abi::requests::mark_request_point(
                    crate::abi::requests::RequestPoint::LocalRead,
                );
                let profile = runtime.drive_local(runtime.engine().wallet_profile())??;
                crate::abi::requests::mark_request_point(
                    crate::abi::requests::RequestPoint::ResultReady,
                );
                Ok(ResultPayload::WalletProfile(profile))
            })
        })
    }
}

#[no_mangle]
/// 按全局顺序加载稳定且不含秘密的冷热账户目录。 / Loads the stable, secret-free hot/cold account catalog in its global order.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_get_wallet_state(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_catalog_and_write(runtime, out_request_id, move |runtime, _, _| {
                crate::abi::requests::mark_request_point(
                    crate::abi::requests::RequestPoint::LocalRead,
                );
                let state = runtime.drive_local(runtime.engine().wallet_state())??;
                crate::abi::requests::mark_request_point(
                    crate::abi::requests::RequestPoint::ResultReady,
                );
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 从精确的AccountId32导入一个仅限公开的冷帐户。 / Imports a public-only cold account from an exact AccountId32.
///
/// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
/// # Safety
/// Inputs are borrowed only for this call and `out_request_id` is writable.
pub unsafe extern "C" fn citizensdk_import_cold_account_id(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    name: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, account_id, name, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            let name = utf8(name, "cold account name", MAX_NAME_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                runtime.drive_local(
                    runtime
                        .engine()
                        .import_cold_wallet_account(account_id, name),
                )??;
                let state = runtime.drive_local(runtime.engine().wallet_state())??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 从一个规范的CitizenChain CC58地址导入一个仅限公开的冷账户。 / Imports a public-only cold account from one canonical CitizenChain CC58 address.
///
/// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
/// # Safety
/// Inputs are borrowed only for this call and `out_request_id` is writable.
pub unsafe extern "C" fn citizensdk_import_cold_account_cc58(
    handle: CitizenSdkHandle,
    cc58_address: CitizenSdkBytesView,
    name: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, cc58_address, name, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let cc58_address = utf8(cc58_address, "cold account CC58", 64)?;
            let name = utf8(name, "cold account name", MAX_NAME_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                runtime
                    .drive_local(runtime.engine().import_cold_wallet_cc58(cc58_address, name))??;
                let state = runtime.drive_local(runtime.engine().wallet_state())??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 重新排序完整的帐户目录，而不更改其第一个/默认项目。 / Reorders the complete account catalog without changing its first/default item.
///
/// # 安全 `account_ids`包含`account_count`可读条目，输出是可写的。
/// # Safety
/// `account_ids` contains `account_count` readable entries and the output is writable.
pub unsafe extern "C" fn citizensdk_reorder_wallet_accounts_without_default_change(
    handle: CitizenSdkHandle,
    expected_revision: u64,
    account_ids: *const CitizenSdkAccountId,
    account_count: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (
            handle,
            expected_revision,
            account_ids,
            account_count,
            out_request_id,
        );
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_ids = copy_wallet_catalog_account_ids(account_ids, account_count)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime.drive_local(
                    runtime
                        .engine()
                        .reorder_wallet_accounts_without_default_change(
                            expected_revision,
                            account_ids,
                        ),
                )??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 同修订切换付款钱包；不改默认账户、不签名、不重排。 / Switch the payment wallet with the revision; do not change the default account, do not sign, do not rearrange.
///
/// # # 安全要求 / Safety
/// out_request_id必须可写；返回接纳结果后由正常请求回调交付同次提交快照。 / out_request_id must be writable; after returning the admission result, deliver the snapshot of the same submission through the normal request callback.
pub unsafe extern "C" fn citizensdk_set_active_wallet(
    handle: CitizenSdkHandle,
    expected_revision: u64,
    wallet_index: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, expected_revision, wallet_index, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime.drive_local(
                    runtime
                        .engine()
                        .set_active_wallet(expected_revision, wallet_index),
                )??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

/// 只接受同实例真实成功快照；原记录在接纳前复制，后续释放不悬垂。 / Only real and successful snapshots of the same instance are accepted; the original record is copied before acceptance, and the subsequent release will not hang.
fn inspected_record(
    owner: CitizenSdkHandle,
    result: CitizenSdkResultHandle,
    wallet_index: u32,
) -> FfiResult<(u64, WalletRecord)> {
    let owned = ownership::get(result)?;
    if owned.owner != owner || owned.code != CitizenSdkErrorCode::Ok {
        return Err(FfiError::invalid("检查资源不属于当前实例的成功快照"));
    }
    let ResultPayload::WalletState(state) = owned.payload else {
        return Err(wrong_result("wallet state"));
    };
    let record = state
        .diagnostic(wallet_index)
        .ok_or_else(|| FfiError::new(CitizenSdkErrorCode::NotFound, "检查快照中没有该异常钱包"))?;
    Ok((state.revision(), record.clone()))
}

#[no_mangle]
/// 从真实快照核本机控制权；没有独立签名或清理实现。 / Check the control of the machine from the real snapshot; there is no independent signature or cleanup implementation.
/// # # 安全要求 / Safety
/// out_request_id必须可写，inspection须是仍未释放的同实例结果。 / Out_request_id must be writable, and inspection must be the result of the same instance that has not been released.
pub unsafe extern "C" fn citizensdk_repair_hot_wallet(
    handle: CitizenSdkHandle,
    inspection: CitizenSdkResultHandle,
    wallet_index: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, inspection, wallet_index, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let (revision, record) = inspected_record(handle, inspection, wallet_index)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state =
                    runtime.drive_local(runtime.engine().repair_hot_wallet(revision, record))??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 异常改名仅委托既有Core同修订操作，不信任宿主回传记录字段。 / Abnormal renaming only entrusts the existing Core and revision operations, and does not trust the host to return the record field.
/// # # 安全要求 / Safety
/// name同步可读，out_request_id可写；inspection须在接纳期间有效。 / Name can be read synchronously, and out_request_id can be written; inspection must be valid during the acceptance period.
pub unsafe extern "C" fn citizensdk_rename_diagnostic_wallet(
    handle: CitizenSdkHandle,
    inspection: CitizenSdkResultHandle,
    wallet_index: u32,
    name: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, inspection, wallet_index, name, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let (revision, record) = inspected_record(handle, inspection, wallet_index)?;
            let name = utf8(name, "wallet name", MAX_NAME_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime.drive_local(
                    runtime
                        .engine()
                        .rename_diagnostic_wallet(revision, record, name),
                )??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 异常删除沿原精确cleanup；接纳后独立拥有原记录，释放快照不取消请求。 / Abnormal deletion follows the original precise cleanup; after acceptance, the original record is independently owned, and the snapshot is released without canceling the request.
/// # # 安全要求 / Safety
/// out_request_id可写，inspection在接纳期间有效。 / Out_request_id can be written, and inspection is valid during the acceptance period.
pub unsafe extern "C" fn citizensdk_delete_diagnostic_wallet(
    handle: CitizenSdkHandle,
    inspection: CitizenSdkResultHandle,
    wallet_index: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, inspection, wallet_index, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let (revision, record) = inspected_record(handle, inspection, wallet_index)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime
                    .drive_local(runtime.engine().delete_diagnostic_wallet(revision, record))??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 独立钱包级改名，名称借用仅限接纳期间；Core负责唯一校验及原子提交。 / The name is changed at the independent wallet level, and the name borrowing is limited to the acceptance period; Core is responsible for unique verification and atomic submission.
///
/// # # 安全要求 / Safety
/// name指向可读UTF8字节，out_request_id必须可写。 / Name points to readable UTF8 bytes, and out_request_id must be writable.
pub unsafe extern "C" fn citizensdk_rename_wallet(
    handle: CitizenSdkHandle,
    expected_revision: u64,
    wallet_index: u32,
    name: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (
            handle,
            expected_revision,
            wallet_index,
            name,
            out_request_id,
        );
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let name = utf8(name, "wallet name", MAX_NAME_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime.drive_local(runtime.engine().rename_wallet(
                    expected_revision,
                    wallet_index,
                    name,
                ))??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 通过一次公共操作重命名热或冷帐户。 / Renames either a hot or cold account through one public operation.
///
/// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
/// # Safety
/// Inputs are borrowed only for this call and `out_request_id` is writable.
pub unsafe extern "C" fn citizensdk_rename_account(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    name: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, account_id, name, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            let name = utf8(name, "wallet account name", MAX_NAME_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime
                    .drive_local(runtime.engine().rename_wallet_account_any(account_id, name))??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 删除热或冷帐户，同时保留每种模式的安全规则。 / Deletes either a hot or cold account while preserving each mode's safety rules.
///
/// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
/// # Safety
/// `account_id` and `out_request_id` must be readable/writable respectively.
pub unsafe extern "C" fn citizensdk_delete_account(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, account_id, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime
                    .drive_local(runtime.engine().delete_wallet_account_any(account_id))??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 创建由SDK持有、尚未持久化的助记词会话。 / Create a mnemonic phrase session held by SDK that has not been persisted.
///
/// # # 安全要求 / Safety
/// 密码只在调用期间借用，请求编号输出指针必须可写。 / The password is only borrowed during the call, and the request number output pointer must be writeable.
pub unsafe extern "C" fn citizensdk_prepare_wallet_creation(
    handle: CitizenSdkHandle,
    word_count: u32,
    password: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, word_count, password, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let word_count = wallet_word_count(word_count)?;
            let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let prepared = runtime.drive_local(
                    runtime
                        .engine()
                        .prepare_wallet_creation(word_count, password),
                )??;
                let prepared_handle = insert_prepared_wallet(runtime.handle(), prepared)?;
                Ok(ResultPayload::PreparedWallet(prepared_handle))
            })
        })
    }
}

#[no_mangle]
/// 准备句柄存活期间，复制恢复词或查询其所需容量。 / Copies or size-queries the recovery phrase while its prepared handle lives.
///
/// # 安全 输出指针必须满足通常的CitizenSDK复制函数合同。
/// # Safety
/// Output pointers must satisfy the usual CitizenSDK copy-function contract.
pub unsafe extern "C" fn citizensdk_prepared_wallet_copy_mnemonic(
    handle: CitizenSdkHandle,
    prepared_wallet: CitizenSdkPreparedWalletHandle,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, prepared_wallet, buffer, capacity, out_required);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let _runtime = crate::abi::ownership::get_instance(handle)?;
            let registry = lock_prepared_wallets()?;
            let slot = registry.get(&prepared_wallet).ok_or_else(|| {
                FfiError::new(
                    CitizenSdkErrorCode::InvalidHandle,
                    "prepared wallet is unknown or already released",
                )
            })?;
            match slot {
                PreparedWalletSlot::Available(entry) => {
                    require_prepared_owner(entry.owner, handle)?;
                    entry
                        .prepared
                        .with_mnemonic(|bytes| copy_to_host(bytes, buffer, capacity, out_required))
                }
                PreparedWalletSlot::Claimed { owner } => {
                    require_prepared_owner(*owner, handle)?;
                    Err(FfiError::new(
                        CitizenSdkErrorCode::Busy,
                        "prepared wallet is being committed",
                    ))
                }
            }
        })
    }
}

#[no_mangle]
/// 将未提交的钱包准备资源恰好释放一次，并清零秘密。 / Releases an uncommitted prepared wallet exactly once and zeroizes secrets.
pub extern "C" fn citizensdk_prepared_wallet_release(
    handle: CitizenSdkHandle,
    prepared_wallet: CitizenSdkPreparedWalletHandle,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, prepared_wallet);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let _runtime = crate::abi::ownership::get_instance(handle)?;
            let mut registry = lock_prepared_wallets()?;
            let slot = registry.remove(&prepared_wallet).ok_or_else(|| {
                FfiError::new(
                    CitizenSdkErrorCode::InvalidHandle,
                    "prepared wallet is unknown or already released",
                )
            })?;
            match slot {
                PreparedWalletSlot::Available(entry) if entry.owner == handle => Ok(()),
                PreparedWalletSlot::Available(entry) => {
                    registry.insert(prepared_wallet, PreparedWalletSlot::Available(entry));
                    Err(FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared wallet belongs to another CitizenSDK instance",
                    ))
                }
                PreparedWalletSlot::Claimed { owner } => {
                    registry.insert(prepared_wallet, PreparedWalletSlot::Claimed { owner });
                    require_prepared_owner(owner, handle)?;
                    Err(FfiError::new(
                        CitizenSdkErrorCode::Busy,
                        "prepared wallet is being committed",
                    ))
                }
            }
        })
    }
}

fn require_prepared_owner(actual: CitizenSdkHandle, requested: CitizenSdkHandle) -> FfiResult<()> {
    if actual == requested {
        Ok(())
    } else {
        Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "prepared wallet belongs to another CitizenSDK instance",
        ))
    }
}

#[no_mangle]
/// 在用户确认恢复短语备份后，使用准备好的会话。 / Consumes a prepared session after the user confirms recovery-phrase backup.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_commit_wallet_creation(
    handle: CitizenSdkHandle,
    prepared_wallet: CitizenSdkPreparedWalletHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, prepared_wallet, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let claim = claim_prepared_wallet(prepared_wallet, handle)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                let prepared = claim.consume()?;
                runtime.refresh_local_wallet_capabilities()?;
                let profile = runtime.drive_local(
                    runtime
                        .engine()
                        .commit_wallet_creation_after_backup(prepared),
                )??;
                Ok(ResultPayload::WalletProfile(Some(profile)))
            })
        })
    }
}

#[no_mangle]
/// 用同一助记词与可选密码导入钱包，一次建立当前签名策略允许的 0、1、2 号账户。 / Import the wallet with the same mnemonic phrase and optional password, and establish accounts 0, 1 and 2 allowed by the current signature policy at a time.
///
/// # # 安全要求 / Safety
/// 秘密只在调用期间借用，请求编号输出指针必须可写。 / Secrets are only borrowed during the call, and the request number output pointer must be writeable.
pub unsafe extern "C" fn citizensdk_import_wallet(
    handle: CitizenSdkHandle,
    mnemonic: CitizenSdkBytesView,
    password: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, mnemonic, password, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let mnemonic =
                secret_buffer(mnemonic, "wallet mnemonic", MAX_WALLET_SECRET_INPUT_BYTES)?;
            let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let profile =
                    runtime.drive_local(runtime.engine().import_wallet(mnemonic, password))??;
                Ok(ResultPayload::WalletProfile(Some(profile)))
            })
        })
    }
}

#[no_mangle]
/// 为当前钱包派生并保存指定序号的默认签名方式账户。 / Derive and save the default signature account with the specified serial number for the current wallet.
///
/// # 安全 / # Safety
/// 秘密和序号只在调用期间借用，输出指针必须可写。 / Secrets and serial numbers are only borrowed during the call, and the output pointer must be wrotable.
pub unsafe extern "C" fn citizensdk_add_wallet_accounts(
    handle: CitizenSdkHandle,
    mnemonic: CitizenSdkBytesView,
    password: CitizenSdkBytesView,
    indices: *const u32,
    index_count: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    citizensdk_add_wallet_accounts_with_algorithm(
        handle,
        mnemonic,
        password,
        indices,
        index_count,
        0,
        out_request_id,
    )
}

#[no_mangle]
/// 按指定签名方式添加账户；0 为当前构建默认方式，1 为经典，2 为量子。 / Add accounts according to the specified signature method; 0 is the current construction default method, 1 is classic, and 2 is quantum.
///
/// # 安全 / # Safety
/// 输入只在调用期间借用，输出请求指针必须可写。 / The input is only borrowed during the call, and the output request pointer must be writeable.
pub unsafe extern "C" fn citizensdk_add_wallet_accounts_with_algorithm(
    handle: CitizenSdkHandle,
    mnemonic: CitizenSdkBytesView,
    password: CitizenSdkBytesView,
    indices: *const u32,
    index_count: u32,
    algorithm: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (
            handle,
            mnemonic,
            password,
            indices,
            index_count,
            algorithm,
            out_request_id,
        );
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let algorithm = mldsa::AccountAlgorithm::from_option(algorithm)
                .map_err(|message| FfiError::new(CitizenSdkErrorCode::Unsupported, message))?;
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let mnemonic =
                secret_buffer(mnemonic, "wallet mnemonic", MAX_WALLET_SECRET_INPUT_BYTES)?;
            let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
            let indices = copy_indices(indices, index_count)?;
            accept_wallet_change_and_write(
                runtime,
                out_request_id,
                true,
                move |runtime, request_id, cancellation| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let cancelled = runtime.request_cancellation_flag(request_id)?;
                    let profile = runtime.drive_local(add_accounts_or_cancellation(
                        runtime.engine().add_wallet_accounts_with_algorithm(
                            mnemonic,
                            password,
                            indices,
                            Arc::clone(&cancelled),
                            algorithm,
                        ),
                        cancellation,
                        cancelled,
                    ))??;
                    Ok(ResultPayload::WalletProfile(Some(profile)))
                },
            )
        })
    }
}

#[no_mangle]
/// 在同一钱包操作门内计算下一个编号并追加；返回本次提交的公开profile。 / Calculate the next number in the same wallet operation door and add it; return to the public profile submitted this time.
///
/// # # 安全要求 / Safety
/// 秘密输入在调用期间可读；out_request_id必须可写。 / Secret input is readable during the call; out_request_id must be writable.
pub unsafe extern "C" fn citizensdk_add_next_wallet_account(
    handle: CitizenSdkHandle,
    mnemonic: CitizenSdkBytesView,
    password: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    citizensdk_add_next_wallet_account_with_algorithm(handle, mnemonic, password, 0, out_request_id)
}

#[no_mangle]
/// 按指定签名方式添加账户；0 为当前构建默认方式，1 为经典，2 为量子。 / Add accounts according to the specified signature method; 0 is the current construction default method, 1 is classic, and 2 is quantum.
///
/// # 安全 / # Safety
/// 输入只在调用期间借用，输出请求指针必须可写。 / The input is only borrowed during the call, and the output request pointer must be writeable.
pub unsafe extern "C" fn citizensdk_add_next_wallet_account_with_algorithm(
    handle: CitizenSdkHandle,
    mnemonic: CitizenSdkBytesView,
    password: CitizenSdkBytesView,
    algorithm: u32,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, mnemonic, password, algorithm, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let algorithm = mldsa::AccountAlgorithm::from_option(algorithm)
                .map_err(|message| FfiError::new(CitizenSdkErrorCode::Unsupported, message))?;
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let mnemonic =
                secret_buffer(mnemonic, "wallet mnemonic", MAX_WALLET_SECRET_INPUT_BYTES)?;
            let password = secret_utf8(password, "wallet password", MAX_WALLET_SECRET_INPUT_BYTES)?;
            accept_wallet_change_and_write(
                runtime,
                out_request_id,
                true,
                move |runtime, request_id, cancellation| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let cancelled = runtime.request_cancellation_flag(request_id)?;
                    let profile = runtime.drive_local(add_accounts_or_cancellation(
                        runtime.engine().add_next_wallet_account_with_algorithm(
                            mnemonic,
                            password,
                            Arc::clone(&cancelled),
                            algorithm,
                        ),
                        cancellation,
                        cancelled,
                    ))??;
                    Ok(ResultPayload::WalletProfile(Some(profile)))
                },
            )
        })
    }
}

#[no_mangle]
/// 选择活跃的公共钱包帐户。 / Selects the active public wallet account.
///
/// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
/// # Safety
/// `account_id` and `out_request_id` must be readable/writable respectively.
pub unsafe extern "C" fn citizensdk_set_active_wallet_account(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, account_id, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        wallet_profile_mutation(handle, account_id, out_request_id, |engine, account_id| {
            engine.set_active_wallet_account(account_id)
        })
    }
}

#[no_mangle]
/// 重命名一个公开钱包账户；名称是无尾随 NUL 终止符的 UTF-8 字节。 / Renames one public wallet account; the name is UTF-8 without a trailing NUL.
///
/// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
/// # Safety
/// Inputs are borrowed only for this call and `out_request_id` is writable.
pub unsafe extern "C" fn citizensdk_rename_wallet_account(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    name: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, account_id, name, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            let name = utf8(name, "wallet account name", MAX_NAME_INPUT_BYTES)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let profile = runtime
                    .drive_local(runtime.engine().rename_wallet_account(account_id, name))??;
                Ok(ResultPayload::WalletProfile(Some(profile)))
            })
        })
    }
}

#[no_mangle]
/// 根据引擎的锚帐户规则删除一个钱包帐户。 / Deletes one wallet account under the Engine's anchor-account rules.
///
/// # 安全 `account_id`和`out_request_id`必须分别是可读/可写的。
/// # Safety
/// `account_id` and `out_request_id` must be readable/writable respectively.
pub unsafe extern "C" fn citizensdk_delete_wallet_account(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, account_id, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                runtime.drive_local(runtime.engine().delete_wallet_account(account_id))??;
                Ok(ResultPayload::Empty)
            })
        })
    }
}

#[no_mangle]
/// 退役整个钱包代际及其全部秘密槽位。 / Retires the entire wallet generation and all of its secret slots.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_delete_wallet(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime.drive_local(runtime.engine().delete_wallet())??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 账户0真实签名并验签后删除同代际钱包；不替换紧急擦除的delete入口。 / Delete the wallet of the same generation after the account 0 real signature and signature verification; do not replace the delete entrance of emergency erasure.
///
/// # # 安全要求 / Safety
/// out_request_id须可写；请求和真实授权均按既有SDK所有权规则排空。 / out_request_id must be writable; drain the request and actual authorization according to existing SDK ownership rules.
pub unsafe extern "C" fn citizensdk_sign_and_delete_wallet(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet")))
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let state = runtime.drive_local(runtime.engine().sign_and_delete_wallet())??;
                Ok(ResultPayload::WalletState(Box::new(state)))
            })
        })
    }
}

#[no_mangle]
/// 完成因钱包操作中断而留下的持久清理计划。 / Completes durable cleanup plans left by an interrupted wallet operation.
///
/// # 安全 对于一个请求标识符，`out_request_id`必须是可写的。
/// # Safety
/// `out_request_id` must be writable for one request identifier.
pub unsafe extern "C" fn citizensdk_reconcile_wallet_cleanup(
    handle: CitizenSdkHandle,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "wallet"))]
    {
        let _ = (handle, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "wallet")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                runtime.drive_local(runtime.engine().reconcile_wallet_cleanup())??;
                Ok(ResultPayload::Empty)
            })
        })
    }
}

#[no_mangle]
/// 在Rust中用选定的钱包帐户签署应用程序有效负载。 / Signs an application payload with the selected wallet account in Rust.
///
/// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
/// # Safety
/// Inputs are borrowed only for this call and `out_request_id` is writable.
pub unsafe extern "C" fn citizensdk_sign_wallet_payload(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    message: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "signing"))]
    {
        let _ = (handle, account_id, message, out_request_id);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "signing")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            let message = copy_view(message, "signing message", MAX_ABI_INPUT_BYTES)?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let signature = runtime
                    .drive_local(runtime.engine().sign_wallet_payload(account_id, message))??;
                Ok(ResultPayload::Signature(signature))
            })
        })
    }
}

fn signing_transform(kind: u32, domain: Vec<u8>) -> FfiResult<SigningTransform> {
    match kind {
        value if value == CitizenSdkSigningTransform::Raw as u32 => {
            if !domain.is_empty() {
                return Err(FfiError::invalid("raw transform 不接受 domain"));
            }
            Ok(SigningTransform::Raw)
        }
        value if value == CitizenSdkSigningTransform::SubstrateSigningPayload as u32 => {
            if !domain.is_empty() {
                return Err(FfiError::invalid(
                    "substrate signing payload transform 不接受 domain",
                ));
            }
            Ok(SigningTransform::SubstrateSigningPayload)
        }
        value if value == CitizenSdkSigningTransform::Blake2Domain as u32 => {
            let transform = SigningTransform::Blake2Domain(domain);
            transform.validate().map_err(FfiError::from)?;
            Ok(transform)
        }
        _ => Err(FfiError::invalid("未知 signing transform")),
    }
}

fn external_transport(value: u32) -> FfiResult<CitizenSdkExternalSignerTransport> {
    match value {
        0 => Ok(CitizenSdkExternalSignerTransport::None),
        1 => Ok(CitizenSdkExternalSignerTransport::QrV1),
        _ => Err(FfiError::invalid("未知 external signer transport")),
    }
}

#[no_mangle]
/// 启动一个独立于产品的签名意图，并将其从存储的WalletState路由。 / Starts one product-independent signing intent and routes it from stored WalletState.
///
/// # 安全 所有输入视图仅用于此调用；`out_request_id`必须是可写的。
/// # Safety
/// All input views are borrowed only for this call; `out_request_id` must be writable.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn citizensdk_begin_signing(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    payload: CitizenSdkBytesView,
    transform: u32,
    domain: CitizenSdkBytesView,
    external_signer_transport: u32,
    opaque_action: u16,
    ttl_seconds: u64,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(all(feature = "wallet", feature = "signing")))]
    {
        let _ = (
            handle,
            account_id,
            payload,
            transform,
            domain,
            external_signer_transport,
            opaque_action,
            ttl_seconds,
            out_request_id,
        );
        ffi_status(|| Err(module_unsupported("wallet signing")))
    }
    #[cfg(all(feature = "wallet", feature = "signing"))]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_id = account_id_from_pointer(account_id, "account_id")?;
            let payload = copy_view(payload, "opaque signing payload", MAX_ABI_INPUT_BYTES)?;
            let domain = copy_view(
                domain,
                "signing domain",
                crate::sign::MAX_SIGNING_DOMAIN_BYTES,
            )?;
            let transform = signing_transform(transform, domain)?;
            let transport = external_transport(external_signer_transport)?;
            if ttl_seconds == 0 || ttl_seconds > crate::sign::MAX_EXTERNAL_SIGNING_TTL_SECONDS {
                return Err(FfiError::invalid("signing ttl 必须位于 1..300 秒"));
            }
            let intent = SigningIntent::try_new(account_id, payload, transform)?;
            accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let mode = runtime
                    .drive_local(runtime.engine().wallet_account_sign_mode(account_id))??
                    .ok_or_else(|| {
                        FfiError::new(CitizenSdkErrorCode::NotFound, "签名账户不存在")
                    })?;
                match mode {
                    WalletSignMode::Hot => {
                        let completion =
                            runtime.drive_local(runtime.engine().sign_wallet_intent(intent))??;
                        Ok(ResultPayload::SigningOutcome(
                            SigningOutcomePayload::Completed(completion),
                        ))
                    }
                    WalletSignMode::Cold => {
                        if transport != CitizenSdkExternalSignerTransport::QrV1 {
                            return Err(FfiError::new(
                                CitizenSdkErrorCode::Unsupported,
                                "冷账户需要明确选择可用 external signer transport",
                            ));
                        }
                        #[cfg(not(feature = "qr"))]
                        {
                            let _ = (opaque_action, ttl_seconds, intent);
                            Err(module_unsupported("qr external signer transport"))
                        }
                        #[cfg(feature = "qr")]
                        {
                            if !runtime.has_modules(Modules::QR) {
                                return Err(FfiError::new(
                                    CitizenSdkErrorCode::Unsupported,
                                    "实例没有 QR external signer transport",
                                ));
                            }
                            let pending = crate::abi::qr::create_external_qr_session(
                                handle,
                                opaque_action,
                                &intent,
                                ttl_seconds,
                            )?;
                            Ok(ResultPayload::SigningOutcome(
                                SigningOutcomePayload::ExternalPending(pending),
                            ))
                        }
                    }
                }
            })
        })
    }
}

#[no_mangle]
/// 接受并验证确切的例项本地外部签名会话的一个响应。 / Accepts and verifies one response for the exact instance-local external signing session.
///
/// # 安全 文本视图仅用于此呼叫；`out_request_id`必须是可写的。
/// # Safety
/// Text views are borrowed only for this call; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_consume_external_signature(
    handle: CitizenSdkHandle,
    session_id: CitizenSdkBytesView,
    response: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(feature = "qr"))]
    {
        let _ = (handle, session_id, response, out_request_id);
        ffi_status(|| Err(module_unsupported("qr external signer transport")))
    }
    #[cfg(feature = "qr")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            if !runtime.has_modules(Modules::QR) {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "实例没有 QR external signer transport",
                ));
            }
            let session_id = utf8(session_id, "signing session_id", 128)?;
            let response = utf8(
                response,
                "external signing response",
                crate::qr::MAX_QR_JSON_BYTES,
            )?;
            accept_and_write(runtime, out_request_id, move |_, _, _| {
                let completion = crate::abi::qr::consume_external_qr_session(
                    handle,
                    &session_id,
                    &response,
                )?;
                Ok(ResultPayload::SigningOutcome(
                    SigningOutcomePayload::Completed(completion),
                ))
            })
        })
    }
}

#[no_mangle]
/// 取消未消耗的统一签名或默认帐户外部会话。 / Cancels an unconsumed unified signing or default-account external session.
///
/// # 安全 `session_id`是借用的，`out_cancelled`必须是可写一个字节的。
/// # Safety
/// `session_id` is borrowed and `out_cancelled` must be writable for one byte.
pub unsafe extern "C" fn citizensdk_cancel_signing_session(
    handle: CitizenSdkHandle,
    session_id: CitizenSdkBytesView,
    out_cancelled: *mut u8,
) -> i32 {
    #[cfg(not(feature = "qr"))]
    {
        let _ = (handle, session_id, out_cancelled);
        ffi_status(|| Err(module_unsupported("qr external signer transport")))
    }
    #[cfg(feature = "qr")]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            if !runtime.has_modules(Modules::QR) {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "实例没有 QR external signer transport",
                ));
            }
            require_output(out_cancelled, "out_cancelled")?;
            let session_id = utf8(session_id, "signing session_id", 128)?;
            let cancelled =
                crate::abi::qr::cancel_unified_signing_session(handle, &session_id)?;
            ptr::write(out_cancelled, u8::from(cancelled));
            Ok(())
        })
    }
}

#[no_mangle]
/// 启动 SDK 拥有的默认账户变更。原默认账户通过同一个热签或外部签名核心授权完整顺序；调用方不能选择签名者或动作。
/// Starts the SDK-owned default-account mutation. The original default account authorizes the
/// full order through the same hot/external signing core; callers cannot choose its signer/action.
///
/// # 安全 帐户数组仅用于此调用，请求输出必须是可写的。
/// # Safety
/// The account array is borrowed only for this call and the request output must be writable.
pub unsafe extern "C" fn citizensdk_begin_default_account_change(
    handle: CitizenSdkHandle,
    expected_revision: u64,
    account_ids: *const CitizenSdkAccountId,
    account_count: u32,
    ttl_seconds: u64,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(all(feature = "wallet", feature = "signing")))]
    {
        let _ = (
            handle,
            expected_revision,
            account_ids,
            account_count,
            ttl_seconds,
            out_request_id,
        );
        ffi_status(|| Err(module_unsupported("wallet signing")))
    }
    #[cfg(all(feature = "wallet", feature = "signing"))]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            let account_ids = copy_wallet_catalog_account_ids(account_ids, account_count)?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                runtime.refresh_local_wallet_capabilities()?;
                let authorization = runtime.drive_local(
                    runtime.engine().prepare_default_wallet_account_change(
                        expected_revision,
                        account_ids,
                        ttl_seconds,
                    ),
                )??;
                let current = authorization.current_default_account_id();
                let payload_hash = authorization.signing_intent()?.payload_hash()?;
                let mode = runtime
                    .drive_local(runtime.engine().wallet_account_sign_mode(current))??
                    .ok_or_else(|| {
                        FfiError::new(
                            CitizenSdkErrorCode::Conflict,
                            "原默认账户在授权路由前已经消失",
                        )
                    })?;
                match mode {
                    WalletSignMode::Hot => {
                        let state = runtime.drive_local(
                            runtime
                                .engine()
                                .authorize_hot_default_wallet_account_change(authorization),
                        )??;
                        Ok(ResultPayload::DefaultAccountChange(
                            DefaultAccountChangePayload::Completed {
                                current_default_account_id: current,
                                payload_hash,
                                committed_revision: state.revision(),
                            },
                        ))
                    }
                    WalletSignMode::Cold => {
                        #[cfg(not(feature = "qr"))]
                        {
                            let _ = authorization;
                            Err(module_unsupported("qr external signer transport"))
                        }
                        #[cfg(feature = "qr")]
                        {
                            if !runtime.has_modules(Modules::QR) {
                                return Err(FfiError::new(
                                    CitizenSdkErrorCode::Unsupported,
                                    "冷默认账户需要 QR external signer transport",
                                ));
                            }
                            let pending = crate::abi::qr::create_default_account_qr_session(
                                handle,
                                authorization,
                            )?;
                            Ok(ResultPayload::DefaultAccountChange(
                                DefaultAccountChangePayload::ExternalPending(pending),
                            ))
                        }
                    }
                }
            })
        })
    }
}

#[no_mangle]
/// 验证冷默认帐户响应，并执行确切的修订/帐户设置 CAS。 / Verifies a cold default-account response and performs the exact revision/account-set CAS.
///
/// # 安全 文本视图仅用于此呼叫；`out_request_id`必须是可写的。
/// # Safety
/// Text views are borrowed only for this call; `out_request_id` must be writable.
pub unsafe extern "C" fn citizensdk_consume_default_account_change(
    handle: CitizenSdkHandle,
    session_id: CitizenSdkBytesView,
    response: CitizenSdkBytesView,
    out_request_id: *mut CitizenSdkRequestId,
) -> i32 {
    #[cfg(not(all(feature = "wallet", feature = "signing", feature = "qr")))]
    {
        let _ = (handle, session_id, response, out_request_id);
        ffi_status(|| Err(module_unsupported("wallet QR signing")))
    }
    #[cfg(all(feature = "wallet", feature = "signing", feature = "qr"))]
    {
        ffi_status(|| {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            if !runtime.has_modules(Modules::QR) {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "实例没有 QR external signer transport",
                ));
            }
            let session_id = utf8(session_id, "default change session_id", 128)?;
            let response = utf8(
                response,
                "default change response",
                crate::qr::MAX_QR_JSON_BYTES,
            )?;
            accept_wallet_change_and_write(runtime, out_request_id, false, move |runtime, _, _| {
                let (authorization, signature) =
                    crate::abi::qr::consume_default_account_qr_session(
                        handle,
                        &session_id,
                        &response,
                    )?;
                let current = authorization.current_default_account_id();
                let payload_hash = authorization.signing_intent()?.payload_hash()?;
                let state = runtime.drive_local(
                    runtime
                        .engine()
                        .commit_default_wallet_account_change(&authorization, signature),
                )??;
                Ok(ResultPayload::DefaultAccountChange(
                    DefaultAccountChangePayload::Completed {
                        current_default_account_id: current,
                        payload_hash,
                        committed_revision: state.revision(),
                    },
                ))
            })
        })
    }
}

#[no_mangle]
/// 复制一个键入的最终平衡结果。 / Copies one typed finalized-balance result.
///
/// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
/// # Safety
/// `out_info` must contain a supported ABI prefix and be writable.
pub unsafe extern "C" fn citizensdk_result_get_account_balance(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkAccountBalanceInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "account balance info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::AccountBalance(balance) = owned.payload else {
            return Err(wrong_result("account balance"));
        };
        ptr::write(out_info, account_balance_to_abi(balance));
        Ok(())
    })
}

#[no_mangle]
/// 读取完整批量余额结果的项数，空批量合法返回零。 / Read the number of items of the complete batch balance results, and the empty batch legally returns zero.
///
/// # # 安全要求 / Safety
/// `out_count` 必须可写；结果句柄必须存活到调用返回。 / `out_count` must be writable; the result handle must survive until the call returns.
pub unsafe extern "C" fn citizensdk_result_get_account_balance_count(
    result: CitizenSdkResultHandle,
    out_count: *mut u32,
) -> i32 {
    ffi_status(|| {
        require_output(out_count, "out_count")?;
        let count = ownership::account_balance_count(result)?;
        ptr::write(out_count, count);
        Ok(())
    })
}

#[no_mangle]
/// 按输入索引复制批量余额中的一项；失败不修改输出结构。 / Copy one of the batch balances according to the input index; failure does not modify the output structure.
///
/// # # 安全要求 / Safety
/// `out_info` 必须包含受支持的 ABI 前缀且可写；结果句柄必须保持存活。 / `out_info` must contain supported ABI prefixes and be writable; the result handle must remain alive.
pub unsafe extern "C" fn citizensdk_result_get_account_balance_at(
    result: CitizenSdkResultHandle,
    index: u32,
    out_info: *mut CitizenSdkAccountBalanceInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "account balance info")?;
        let balance = ownership::account_balance_at(result, index)?;
        ptr::write(out_info, account_balance_to_abi(balance));
        Ok(())
    })
}

#[no_mangle]
/// 复制一个精确的最佳运行时nonce结果。 / Copies one exact-best Runtime nonce result.
///
/// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
/// # Safety
/// `out_info` must contain a supported ABI prefix and be writable.
pub unsafe extern "C" fn citizensdk_result_get_account_nonce(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkAccountNonceInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "account nonce info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::AccountNonce(nonce) = owned.payload else {
            return Err(wrong_result("account nonce"));
        };
        ptr::write(
            out_info,
            CitizenSdkAccountNonceInfo {
                best_block: block_to_abi(nonce.best_block()),
                account_id: account_id_to_abi(nonce.account_id()),
                nonce: nonce.value(),
                ..CitizenSdkAccountNonceInfo::default()
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 复制一个精确的最佳费用政策结果。 / Copies one exact-best fee-policy result.
///
/// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
/// # Safety
/// `out_info` must contain a supported ABI prefix and be writable.
pub unsafe extern "C" fn citizensdk_result_get_fee_snapshot(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkFeeSnapshotInfo,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (result, out_info);
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            validate_output_versioned(out_info, "fee snapshot info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::FeeSnapshot(snapshot) = owned.payload else {
                return Err(wrong_result("fee snapshot"));
            };
            ptr::write(out_info, fee_snapshot_to_abi(snapshot));
            Ok(())
        })
    }
}

#[no_mangle]
/// 将 Core 的精确 Perbill 四舍五入应用到保留费用快照中。 / Applies the Core's exact Perbill rounding to a retained fee snapshot.
///
/// # 安全 两个输出指针都必须为一个`citizensdk_u128_t`写。
/// # Safety
/// Both output pointers must be writable for one `citizensdk_u128_t`.
pub unsafe extern "C" fn citizensdk_result_estimate_fee(
    result: CitizenSdkResultHandle,
    amount_fen: CitizenSdkU128,
    out_estimated_fee_fen: *mut CitizenSdkU128,
    out_minimum_self_pay_fen: *mut CitizenSdkU128,
) -> i32 {
    #[cfg(not(feature = "chain"))]
    {
        let _ = (
            result,
            amount_fen,
            out_estimated_fee_fen,
            out_minimum_self_pay_fen,
        );
        ffi_status(|| {
            Err(FfiError::new(
                CitizenSdkErrorCode::Unsupported,
                "当前构建不包含所需模块",
            ))
        })
    }
    #[cfg(feature = "chain")]
    {
        ffi_status(|| {
            require_output(out_estimated_fee_fen, "out_estimated_fee_fen")?;
            require_output(out_minimum_self_pay_fen, "out_minimum_self_pay_fen")?;
            let owned = ownership::get(result)?;
            let ResultPayload::FeeSnapshot(snapshot) = owned.payload else {
                return Err(wrong_result("fee snapshot"));
            };
            let estimated = snapshot.estimate_fee_fen(u128_from_abi(amount_fen))?;
            let minimum_self_pay = snapshot.minimum_self_pay_fen()?;
            ptr::write(out_estimated_fee_fen, u128_to_abi(estimated));
            ptr::write(out_minimum_self_pay_fen, u128_to_abi(minimum_self_pay));
            Ok(())
        })
    }
}

#[no_mangle]
/// 复制不含秘密的钱包资料描述符；`present=0` 是合法值。 / Copies the secret-free wallet profile descriptor; `present=0` is valid.
///
/// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
/// # Safety
/// `out_info` must contain a supported ABI prefix and be writable.
pub unsafe extern "C" fn citizensdk_result_get_wallet_profile(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkWalletProfileInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "wallet profile info")?;
        let owned = ownership::get(result)?;
        let profile = match &owned.payload {
            ResultPayload::WalletProfile(profile) => profile.as_ref(),
            ResultPayload::WalletState(state) => state.profile(),
            _ => return Err(wrong_result("wallet profile or wallet state")),
        };
        ptr::write(out_info, wallet_profile_to_abi(profile)?);
        Ok(())
    })
}

#[no_mangle]
/// 复制一个统一钱包状态结果的固定部分。 / Copies the fixed portion of one unified wallet-state result.
///
/// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
/// # Safety
/// `out_info` must contain a supported ABI prefix and be writable.
pub unsafe extern "C" fn citizensdk_result_get_wallet_state(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkWalletStateInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "wallet state info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::WalletState(state) = &owned.payload else {
            return Err(wrong_result("wallet state"));
        };
        ptr::write(
            out_info,
            CitizenSdkWalletStateInfo {
                revision: state.revision(),
                account_count: checked_count(
                    state.ordered_account_ids().len(),
                    "wallet state account",
                )?,
                has_default_account: u32::from(state.default_account_id().is_some()),
                default_account_id: state
                    .default_account_id()
                    .map(account_id_to_abi)
                    .unwrap_or_default(),
                removed_account_count: checked_count(
                    state.removed_accounts().len(),
                    "removed wallet account",
                )?,
                ..CitizenSdkWalletStateInfo::default()
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 读取本次删除提交移除的账户，不回读目录。 / Read the accounts removed by this deletion commit without rereading the directory.
/// # # 安全要求 / Safety
/// out_account 必须可写；索引无效不修改输出。 / out_account must be writable; the index is invalid and the output will not be modified.
pub unsafe extern "C" fn citizensdk_wallet_state_get_removed_account(
    result: CitizenSdkResultHandle,
    index: u32,
    out_account: *mut CitizenSdkAccountId,
) -> i32 {
    ffi_status(|| {
        require_output(out_account, "removed wallet account")?;
        let id = ownership::with_result(result, |owned| {
            let ResultPayload::WalletState(state) = &owned.payload else {
                return Err(wrong_result("wallet state"));
            };
            if owned.code != CitizenSdkErrorCode::Ok {
                return Err(wrong_result("successful wallet state"));
            }
            state
                .removed_accounts()
                .get(index as usize)
                .copied()
                .ok_or_else(|| FfiError::invalid("removed wallet account index"))
        })?;
        ptr::write(out_account, account_id_to_abi(id));
        Ok(())
    })
}

#[no_mangle]
/// 保留同实例成功钱包快照，仍沿原result_release及销毁计数归还。 / Keep the snapshot of the successful wallet of the same instance, and still return it according to the original result_release and destruction count.
/// # # 安全要求 / Safety
/// out_retained_result可写；错误不修改输出，输入结果在同步调用期间有效。 / Out_retained_result can be written; the error does not modify the output, and the input result is valid during the synchronous call.
pub unsafe extern "C" fn citizensdk_wallet_state_retain(
    handle: CitizenSdkHandle,
    result: CitizenSdkResultHandle,
    out_retained_result: *mut CitizenSdkResultHandle,
) -> i32 {
    ffi_status(|| {
        require_output(out_retained_result, "retained wallet state")?;
        let retained = crate::abi::ownership::get_instance(handle)?.retain_wallet_state(result)?;
        ptr::write(out_retained_result, retained);
        Ok(())
    })
}

/// 投影只取成功WalletState，不用错误结果或另一类型伪造空目录。 / The projection only takes the successful WalletState, without the wrong result or another type of fake empty directory.
fn diagnostic_state(result: CitizenSdkResultHandle) -> FfiResult<Box<crate::wallet::WalletStateSnapshot>> {
    let owned = ownership::get(result)?;
    if owned.code != CitizenSdkErrorCode::Ok {
        return Err(wrong_result("successful wallet state"));
    }
    match owned.payload {
        ResultPayload::WalletState(state) => Ok(state),
        _ => Err(wrong_result("wallet state")),
    }
}

#[no_mangle]
/// 读取同次诊断数量，不查询数据库或把诊断计为可签名账户。 / Read the number of the same diagnosis, do not query the database or count the diagnosis as a signable account.
/// # # 安全要求 / Safety
/// out_count可写，错误不修改输出。 / Out_count can be written, and the output will not be modified for errors.
pub unsafe extern "C" fn citizensdk_wallet_state_get_diagnostic_count(
    result: CitizenSdkResultHandle,
    out_count: *mut u32,
) -> i32 {
    ffi_status(|| {
        require_output(out_count, "diagnostic count")?;
        let state = diagnostic_state(result)?;
        let count = checked_count(state.diagnostics().len(), "wallet diagnostic")?;
        ptr::write(out_count, count);
        Ok(())
    })
}

#[no_mangle]
/// 只提供原异常行需要的非秘密事实，缺地址与空地址分开表示。 / Only provide the non-secret facts required by the original abnormal line, and the missing address is displayed separately from the empty address.
/// # # 安全要求 / Safety
/// out_info须预置完整size/version并可写；错误不部分写入。 / Out_info must be preset to complete size/version and can be written; errors are not partially written.
pub unsafe extern "C" fn citizensdk_wallet_state_get_diagnostic_at(
    result: CitizenSdkResultHandle,
    index: u32,
    out_info: *mut CitizenSdkWalletDiagnosticInfoV1,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "wallet diagnostic info")?;
        let state = diagnostic_state(result)?;
        let record = state
            .diagnostics()
            .get(index as usize)
            .ok_or_else(|| FfiError::invalid("异常记录索引越界"))?;
        let reason = record
            .diagnostic_reason()
            .ok_or_else(|| FfiError::internal("正常记录不能进入诊断"))?;
        // 这里只容纳记录自身无法证明精确目标的情况；没有平台查询或被吞掉的宿主错误。 / It only accommodates the situation that the record itself cannot prove the exact target; there is no platform query or swallowed host error.
        let cleanup = record.cleanup_targets().ok();
        ptr::write(
            out_info,
            CitizenSdkWalletDiagnosticInfoV1 {
                wallet_index: record.wallet_index(),
                diagnostic_reason: reason as u32,
                has_cc58_address: u32::from(record.cc58_address().is_some()),
                sign_mode: match record.known_sign_mode() {
                    Some(WalletSignMode::Hot) => 1,
                    Some(WalletSignMode::Cold) => 2,
                    None => 0,
                },
                account_id: account_id_to_abi(record.account_id()),
                wallet_name_len: record.wallet_name().len() as u64,
                cc58_address_len: record.cc58_address().map_or(0, str::len) as u64,
                cleanup_account_count: cleanup.as_ref().map_or(0, |(ids, _)| ids.len() as u32),
                delete_wallet_wide_key: cleanup.as_ref().map_or(0, |(_, wide)| u32::from(*wide)),
                ..CitizenSdkWalletDiagnosticInfoV1::default()
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 关联目标共用实际cleanup的精确引用校验，不把异常地址别名或猜测加入集合。 / The associated target shares the exact reference check of the actual cleanup, and does not add the abnormal address alias or guess to the collection.
/// # # 安全要求 / Safety
/// out_account_id可写；没有可信目标、越界、错类型和已释放结果均不改输出。 / Out_account_id can be written; no trusted target, cross-boundary, wrong type and released result will not change the output.
pub unsafe extern "C" fn citizensdk_wallet_state_get_diagnostic_cleanup_account(
    result: CitizenSdkResultHandle,
    index: u32,
    account_index: u32,
    out_account_id: *mut CitizenSdkAccountId,
) -> i32 {
    ffi_status(|| {
        require_output(out_account_id, "diagnostic cleanup account")?;
        let state = diagnostic_state(result)?;
        let record = state
            .diagnostics()
            .get(index as usize)
            .ok_or_else(|| FfiError::invalid("异常记录索引越界"))?;
        let (ids, _) = record.cleanup_targets()?;
        let id = ids
            .get(account_index as usize)
            .ok_or_else(|| FfiError::invalid("清理账户索引越界"))?;
        ptr::write(out_account_id, account_id_to_abi(*id));
        Ok(())
    })
}

#[no_mangle]
/// 文本仅来自同一原记录；先校验所有输出，短缓冲不写长度或部分内容。 / The text only comes from the same original record; check all the output first, and the short buffer does not write the length or part of the content.
/// # # 安全要求 / Safety
/// buffer/capacity遵守长度查询合同，out_required必须可写。 / Buffer/capacity complies with the length query contract, and out_required must be writable.
pub unsafe extern "C" fn citizensdk_wallet_state_copy_diagnostic_text(
    result: CitizenSdkResultHandle,
    index: u32,
    field: u32,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        require_output(out_required, "diagnostic text required")?;
        let state = diagnostic_state(result)?;
        let record = state
            .diagnostics()
            .get(index as usize)
            .ok_or_else(|| FfiError::invalid("异常记录索引越界"))?;
        let bytes = match field {
            1 => record.wallet_name().as_bytes(),
            2 => record.cc58_address().unwrap_or("").as_bytes(),
            _ => return Err(FfiError::invalid("未知诊断文本字段")),
        };
        ensure_copy_destination(bytes, buffer, capacity, "diagnostic text")?;
        copy_to_host(bytes, buffer, capacity, out_required)
    })
}

#[no_mangle]
/// 读取同一快照的付款选择；没有选择时输出present=0/index=0，不伪造账户标识。 / Read the payment selection of the same snapshot; output present=0/index=0 when there is no selection, and do not forge the account identification.
///
/// # # 安全要求 / Safety
/// 两个输出均可写，错误时不修改任何一个输出。 / Both outputs can be written, and no output is modified in case of error.
pub unsafe extern "C" fn citizensdk_wallet_state_get_active_wallet(
    result: CitizenSdkResultHandle,
    out_present: *mut u8,
    out_wallet_index: *mut u32,
) -> i32 {
    ffi_status(|| {
        require_output(out_present, "active wallet present")?;
        require_output(out_wallet_index, "active wallet index")?;
        let owned = ownership::get(result)?;
        let ResultPayload::WalletState(state) = &owned.payload else {
            return Err(wrong_result("wallet state"));
        };
        let selection = state.active_wallet_index();
        ptr::write(out_present, u8::from(selection.is_some()));
        ptr::write(out_wallet_index, selection.unwrap_or_default());
        Ok(())
    })
}

#[no_mangle]
/// 从profile/state结果读取独立热钱包名；无热profile返回零长，不改ABI固定结构。 / Read the independent hot wallet name from the profile/state result; no hot profile returns zero length, and the ABI fixed structure is not changed.
///
/// # # 安全要求 / Safety
/// buffer/capacity遵守长度查询合同，out_required可写；输出不足时不写任何输出。 / Buffer/capacity complies with the length query contract, out_required can be written; no output is written when the output is insufficient.
pub unsafe extern "C" fn citizensdk_wallet_profile_copy_name(
    result: CitizenSdkResultHandle,
    buffer: *mut u8,
    capacity: u64,
    out_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        require_output(out_required, "wallet name required")?;
        let owned = ownership::get(result)?;
        let profile = match &owned.payload {
            ResultPayload::WalletProfile(profile) => profile.as_ref(),
            ResultPayload::WalletState(state) => state.profile(),
            _ => return Err(wrong_result("wallet profile or wallet state")),
        };
        let bytes = profile.map_or(&[][..], |profile| profile.wallet_name().as_bytes());
        ensure_copy_destination(bytes, buffer, capacity, "wallet name")?;
        copy_to_host(bytes, buffer, capacity, out_required)
    })
}

#[no_mangle]
/// 从同一钱包快照取得初始化和清理事实，不另读数据库、不依赖热金库。 / Obtain initialization and cleanup facts from the same wallet snapshot, without another database read or dependence on the hot vault.
///
/// # # 安全要求 / Safety
/// 两个输出指针均须可写；任一参数/结果类型错误不写任何输出。 / Both output pointers must be writable; any parameter/result type error does not write any output.
pub unsafe extern "C" fn citizensdk_wallet_state_get_initialization(
    result: CitizenSdkResultHandle,
    out_initialization_state: *mut u32,
    out_cleanup_pending: *mut u8,
) -> i32 {
    ffi_status(|| {
        require_output(out_initialization_state, "initialization state")?;
        require_output(out_cleanup_pending, "cleanup pending")?;
        let owned = ownership::get(result)?;
        let ResultPayload::WalletState(state) = &owned.payload else {
            return Err(wrong_result("wallet state"));
        };
        ptr::write(
            out_initialization_state,
            state.initialization_state() as u32,
        );
        ptr::write(out_cleanup_pending, u8::from(state.cleanup_pending()));
        Ok(())
    })
}

#[no_mangle]
/// 在任何写入之前，复制一个通用签名结果，所有变量输出都预先检查过。 / Copies one generic signing outcome with all variable outputs preflighted before any write.
///
/// # 安全 `out_info`是版本化/可写入的，所有缓冲/所需对都遵循公共副本合同。
/// # Safety
/// `out_info` is versioned/writable and all buffer/required pairs follow the public copy contract.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn citizensdk_result_get_signing_outcome(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkSigningOutcomeInfo,
    signature_buffer: *mut u8,
    signature_capacity: u64,
    out_signature_required: *mut u64,
    session_id_buffer: *mut u8,
    session_id_capacity: u64,
    out_session_id_required: *mut u64,
    transport_request_buffer: *mut u8,
    transport_request_capacity: u64,
    out_transport_request_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "signing outcome info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::SigningOutcome(outcome) = &owned.payload else {
            return Err(wrong_result("signing outcome"));
        };
        let signature_wire = match outcome { SigningOutcomePayload::Completed(completion) => completion.signature().to_wire(), _ => Vec::new() };
        let (info, signature, session_id, transport_request) = match outcome {
            SigningOutcomePayload::Completed(completion) => (
                CitizenSdkSigningOutcomeInfo {
                    status: CitizenSdkSigningOutcomeStatus::Completed as u32,
                    transport: CitizenSdkExternalSignerTransport::None as u32,
                    account_id: account_id_to_abi(completion.account_id()),
                    payload_hash: completion.payload_hash().into_bytes(),
                    signature_len: signature_wire.len() as u64,
                    ..CitizenSdkSigningOutcomeInfo::default()
                },
                signature_wire.as_slice(),
                &[][..],
                &[][..],
            ),
            SigningOutcomePayload::ExternalPending(pending) => (
                CitizenSdkSigningOutcomeInfo {
                    status: CitizenSdkSigningOutcomeStatus::ExternalPending as u32,
                    transport: CitizenSdkExternalSignerTransport::QrV1 as u32,
                    account_id: account_id_to_abi(pending.account_id),
                    payload_hash: pending.payload_hash.into_bytes(),
                    expires_at: pending.expires_at,
                    session_id_len: pending.session_id.len() as u64,
                    transport_request_len: pending.transport_request.len() as u64,
                    ..CitizenSdkSigningOutcomeInfo::default()
                },
                &[][..],
                pending.session_id.as_bytes(),
                pending.transport_request.as_bytes(),
            ),
        };
        copy_three(
            signature,
            signature_buffer,
            signature_capacity,
            out_signature_required,
            session_id,
            session_id_buffer,
            session_id_capacity,
            out_session_id_required,
            transport_request,
            transport_request_buffer,
            transport_request_capacity,
            out_transport_request_required,
        )?;
        ptr::write(out_info, info);
        Ok(())
    })
}

#[no_mangle]
/// 复制 SDK 默认账户变更结果。完成结果暴露已提交的 revision；待处理结果只暴露绑定的外部会话与请求。
/// Copies an SDK default-account mutation result. Completed results expose the committed revision;
/// pending results expose only the bound external session and request.
///
/// # 安全 `out_info`是版本化/可写的，两个可变缓冲区对都遵循复制合同。
/// # Safety
/// `out_info` is versioned/writable and both variable buffer pairs follow the copy contract.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn citizensdk_result_get_default_account_change(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkDefaultAccountChangeInfo,
    session_id_buffer: *mut u8,
    session_id_capacity: u64,
    out_session_id_required: *mut u64,
    transport_request_buffer: *mut u8,
    transport_request_capacity: u64,
    out_transport_request_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "default account change info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::DefaultAccountChange(outcome) = &owned.payload else {
            return Err(wrong_result("default account change"));
        };
        let (info, session_id, transport_request) = match outcome {
            DefaultAccountChangePayload::Completed {
                current_default_account_id,
                payload_hash,
                committed_revision,
            } => (
                CitizenSdkDefaultAccountChangeInfo {
                    status: CitizenSdkSigningOutcomeStatus::Completed as u32,
                    transport: CitizenSdkExternalSignerTransport::None as u32,
                    current_default_account_id: account_id_to_abi(*current_default_account_id),
                    payload_hash: payload_hash.into_bytes(),
                    committed_revision: *committed_revision,
                    ..CitizenSdkDefaultAccountChangeInfo::default()
                },
                &[][..],
                &[][..],
            ),
            DefaultAccountChangePayload::ExternalPending(pending) => (
                CitizenSdkDefaultAccountChangeInfo {
                    status: CitizenSdkSigningOutcomeStatus::ExternalPending as u32,
                    transport: CitizenSdkExternalSignerTransport::QrV1 as u32,
                    current_default_account_id: account_id_to_abi(pending.account_id),
                    payload_hash: pending.payload_hash.into_bytes(),
                    expires_at: pending.expires_at,
                    session_id_len: pending.session_id.len() as u64,
                    transport_request_len: pending.transport_request.len() as u64,
                    ..CitizenSdkDefaultAccountChangeInfo::default()
                },
                pending.session_id.as_bytes(),
                pending.transport_request.as_bytes(),
            ),
        };
        copy_pair(
            session_id,
            session_id_buffer,
            session_id_capacity,
            out_session_id_required,
            transport_request,
            transport_request_buffer,
            transport_request_capacity,
            out_transport_request_required,
        )?;
        ptr::write(out_info, info);
        Ok(())
    })
}

#[no_mangle]
/// 复制全球订购的热/冷帐户，并对其标签进行大小查询/拷贝。 / Copies one globally ordered hot/cold account and size-queries/copies its labels.
///
/// # 安全 每个输出指针都遵循记录在案的CitizenSDK复制合同。
/// # Safety
/// Every output pointer follows the documented CitizenSDK copy contract.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn citizensdk_result_get_wallet_state_account(
    result: CitizenSdkResultHandle,
    index: u32,
    out_info: *mut CitizenSdkWalletStateAccountInfo,
    cc58_buffer: *mut u8,
    cc58_capacity: u64,
    out_cc58_required: *mut u64,
    name_buffer: *mut u8,
    name_capacity: u64,
    out_name_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "wallet state account info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::WalletState(state) = &owned.payload else {
            return Err(wrong_result("wallet state"));
        };
        let account_id = state
            .ordered_account_ids()
            .get(index as usize)
            .copied()
            .ok_or_else(|| FfiError::invalid("wallet state account index is out of range"))?;

        let (sign_mode, wallet_index, account_index, created_at_millis, cc58, name) =
            if let Some(account) = state
                .profile()
                .and_then(|profile| profile.account_by_id(account_id))
            {
                (
                    WalletSignMode::Hot,
                    crate::wallet::model::CITIZEN_WALLET_INDEX,
                    Some(account.index()),
                    account.created_at_millis(),
                    account.cc58_address(),
                    account.name(),
                )
            } else if let Some(account) = state.cold_account_by_id(account_id) {
                (
                    WalletSignMode::Cold,
                    account.wallet_index(),
                    None,
                    account.created_at_millis(),
                    account.cc58_address(),
                    account.name(),
                )
            } else {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Integrity,
                    "wallet order references an unknown account",
                ));
            };

        copy_pair(
            cc58.as_bytes(),
            cc58_buffer,
            cc58_capacity,
            out_cc58_required,
            name.as_bytes(),
            name_buffer,
            name_capacity,
            out_name_required,
        )?;
        ptr::write(
            out_info,
            CitizenSdkWalletStateAccountInfo {
                sign_mode: match sign_mode {
                    WalletSignMode::Hot => CitizenSdkWalletSignMode::Hot,
                    WalletSignMode::Cold => CitizenSdkWalletSignMode::Cold,
                } as u32,
                wallet_index,
                has_account_index: u32::from(account_index.is_some()),
                account_index: account_index.unwrap_or_default(),
                is_default: u32::from(index == 0),
                account_id: account_id_to_abi(account_id),
                created_at_millis,
                cc58_address_len: cc58.len() as u64,
                name_len: name.len() as u64,
                ..CitizenSdkWalletStateAccountInfo::default()
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 从个人资料或相同的统一钱包状态返回热账户计数。 / Returns hot-account count from a profile or the same unified wallet state.
///
/// # 安全 `out_count`必须是一个`u32`的可写的。
/// # Safety
/// `out_count` must be writable for one `u32`.
pub unsafe extern "C" fn citizensdk_result_get_wallet_account_count(
    result: CitizenSdkResultHandle,
    out_count: *mut u32,
) -> i32 {
    ffi_status(|| {
        require_output(out_count, "out_count")?;
        let owned = ownership::get(result)?;
        let (accounts, _) = wallet_accounts(&owned.payload)?;
        let count = u32::try_from(accounts.len())
            .map_err(|_| FfiError::internal("wallet account result is too large"))?;
        ptr::write(out_count, count);
        Ok(())
    })
}

#[no_mangle]
/// 复制一个钱包帐户，并大小-查询/复制其两个UTF-8标签。 / Copies one wallet account and size-queries/copies its two UTF-8 labels.
///
/// # 安全 每个输出指针都遵循记录在案的CitizenSDK复制合同。
/// # Safety
/// Every output pointer follows the documented CitizenSDK copy contract.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn citizensdk_result_get_wallet_account(
    result: CitizenSdkResultHandle,
    index: u32,
    out_info: *mut CitizenSdkWalletAccountInfo,
    cc58_buffer: *mut u8,
    cc58_capacity: u64,
    out_cc58_required: *mut u64,
    name_buffer: *mut u8,
    name_capacity: u64,
    out_name_required: *mut u64,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "wallet account info")?;
        let owned = ownership::get(result)?;
        let (accounts, active) = wallet_accounts(&owned.payload)?;
        let account = accounts
            .get(index as usize)
            .ok_or_else(|| FfiError::invalid("wallet account index is out of range"))?;
        copy_pair(
            account.cc58_address().as_bytes(),
            cc58_buffer,
            cc58_capacity,
            out_cc58_required,
            account.name().as_bytes(),
            name_buffer,
            name_capacity,
            out_name_required,
        )?;
        ptr::write(
            out_info,
            CitizenSdkWalletAccountInfo {
                index: account.index(),
                is_active: u32::from(active == Some(account.account_id())),
                account_id: account_id_to_abi(account.account_id()),
                created_at_millis: account.created_at_millis(),
                cc58_address_len: account.cc58_address().len() as u64,
                name_len: account.name().len() as u64,
                ..CitizenSdkWalletAccountInfo::default()
            },
        );
        Ok(())
    })
}

#[no_mangle]
/// 复制 64 字节 sr25519 签名，不返回任何签名秘密。 / Copies a 64-byte sr25519 signature; no signing secret is returned.
///
/// # 安全 `out_signature_64`必须精确写64字节。
/// # Safety
/// `out_signature_64` must be writable for exactly 64 bytes.
pub unsafe extern "C" fn citizensdk_result_get_signature(
    result: CitizenSdkResultHandle,
    out_signature_64: *mut u8,
) -> i32 {
    ffi_status(|| {
        require_output(out_signature_64, "out_signature_64")?;
        let owned = ownership::get(result)?;
        let ResultPayload::Signature(signature) = owned.payload else {
            return Err(wrong_result("sr25519 signature"));
        };
        if signature.as_bytes().len() != 64 { return Err(FfiError::invalid("ML-DSA signature requires the bounded bytes getter")) }
        ptr::copy_nonoverlapping(signature.as_bytes().as_ptr(), out_signature_64, 64);
        Ok(())
    })
}

#[no_mangle]
/// 从其完成结果中复制独立拥有的准备好的句柄。 / Copies the independently-owned prepared handle from its completion result.
///
/// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
/// # Safety
/// `out_info` must contain a supported ABI prefix and be writable.
pub unsafe extern "C" fn citizensdk_result_get_prepared_wallet(
    result: CitizenSdkResultHandle,
    out_info: *mut CitizenSdkPreparedWalletInfo,
) -> i32 {
    ffi_status(|| {
        validate_output_versioned(out_info, "prepared wallet info")?;
        let owned = ownership::get(result)?;
        let ResultPayload::PreparedWallet(prepared_wallet) = owned.payload else {
            return Err(wrong_result("prepared wallet"));
        };
        ptr::write(
            out_info,
            CitizenSdkPreparedWalletInfo {
                prepared_wallet,
                ..CitizenSdkPreparedWalletInfo::default()
            },
        );
        Ok(())
    })
}

unsafe fn wallet_profile_mutation<F>(
    handle: CitizenSdkHandle,
    account_id: *const CitizenSdkAccountId,
    out_request_id: *mut CitizenSdkRequestId,
    operation: F,
) -> i32
where
    F: for<'a> FnOnce(
            &'a crate::engine::CitizenEngine,
            AccountId32,
        ) -> crate::engine::EngineFuture<'a, WalletProfile>
        + Send
        + 'static,
{
    ffi_status(|| {
        let runtime = crate::abi::ownership::get_instance(handle)?;
        let account_id = account_id_from_pointer(account_id, "account_id")?;
        accept_and_write(runtime, out_request_id, move |runtime, _, _| {
            runtime.refresh_local_wallet_capabilities()?;
            let profile =
                runtime.drive_local(operation(runtime.engine().as_ref(), account_id))??;
            Ok(ResultPayload::WalletProfile(Some(profile)))
        })
    })
}

unsafe fn account_id_from_pointer(
    pointer: *const CitizenSdkAccountId,
    name: &str,
) -> FfiResult<AccountId32> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} is null")));
    }
    Ok(AccountId32::from_bytes(ptr::read(pointer).bytes))
}

const fn account_id_to_abi(account_id: AccountId32) -> CitizenSdkAccountId {
    CitizenSdkAccountId {
        bytes: *account_id.as_bytes(),
    }
}

fn account_balance_to_abi(balance: FinalizedAccountBalance) -> CitizenSdkAccountBalanceInfo {
    CitizenSdkAccountBalanceInfo {
        block: block_to_abi(balance.block().into()),
        account_id: account_id_to_abi(balance.account_id()),
        free_fen: u128_to_abi(balance.free_fen()),
        reserved_fen: u128_to_abi(balance.reserved_fen()),
        total_fen: u128_to_abi(balance.total_fen()),
        ..CitizenSdkAccountBalanceInfo::default()
    }
}

const fn u128_from_abi(value: CitizenSdkU128) -> u128 {
    (value.low as u128) | ((value.high as u128) << 64)
}

const fn u128_to_abi(value: u128) -> CitizenSdkU128 {
    CitizenSdkU128 {
        low: value as u64,
        high: (value >> 64) as u64,
    }
}

fn wallet_word_count(value: u32) -> FfiResult<WalletWordCount> {
    match value {
        value if value == CitizenSdkWalletWordCount::Words12 as u32 => Ok(WalletWordCount::Words12),
        value if value == CitizenSdkWalletWordCount::Words18 as u32 => Ok(WalletWordCount::Words18),
        value if value == CitizenSdkWalletWordCount::Words24 as u32 => Ok(WalletWordCount::Words24),
        _ => Err(FfiError::invalid("wallet word count must be 12, 18 or 24")),
    }
}

unsafe fn secret_buffer(
    view: CitizenSdkBytesView,
    name: &str,
    maximum: usize,
) -> FfiResult<SecretBuffer> {
    SecretBuffer::try_new(copy_view(view, name, maximum)?).map_err(Into::into)
}

unsafe fn secret_utf8(
    view: CitizenSdkBytesView,
    name: &str,
    maximum: usize,
) -> FfiResult<Zeroizing<String>> {
    let bytes = Zeroizing::new(copy_view(view, name, maximum)?);
    let text = std::str::from_utf8(bytes.as_slice())
        .map_err(|_| FfiError::invalid(format!("{name} is not UTF-8")))?;
    Ok(Zeroizing::new(text.to_owned()))
}

unsafe fn utf8(view: CitizenSdkBytesView, name: &str, maximum: usize) -> FfiResult<String> {
    String::from_utf8(copy_view(view, name, maximum)?)
        .map_err(|_| FfiError::invalid(format!("{name} is not UTF-8")))
}

unsafe fn copy_indices(pointer: *const u32, count: u32) -> FfiResult<Vec<u32>> {
    let count =
        usize::try_from(count).map_err(|_| FfiError::invalid("index count is too large"))?;
    if count == 0 || count > MAX_ACCOUNT_BATCH || pointer.is_null() {
        return Err(FfiError::invalid(
            "wallet index list must contain between 1 and 1990 items",
        ));
    }
    Ok(std::slice::from_raw_parts(pointer, count).to_vec())
}

unsafe fn copy_account_ids(
    pointer: *const CitizenSdkAccountId,
    count: u32,
) -> FfiResult<Vec<AccountId32>> {
    let count =
        usize::try_from(count).map_err(|_| FfiError::invalid("account count is too large"))?;
    if count == 0 || count > MAX_ACCOUNT_BATCH || pointer.is_null() {
        return Err(FfiError::invalid(
            "account list must contain between 1 and 1990 items",
        ));
    }
    Ok(std::slice::from_raw_parts(pointer, count)
        .iter()
        .map(|account| AccountId32::from_bytes(account.bytes))
        .collect())
}

unsafe fn copy_wallet_catalog_account_ids(
    pointer: *const CitizenSdkAccountId,
    count: u32,
) -> FfiResult<Vec<AccountId32>> {
    let count =
        usize::try_from(count).map_err(|_| FfiError::invalid("account count is too large"))?;
    if count == 0 || count > MAX_WALLET_CATALOG_ACCOUNTS || pointer.is_null() {
        return Err(FfiError::invalid(
            "wallet catalog count exceeds its structural boundary",
        ));
    }
    Ok(std::slice::from_raw_parts(pointer, count)
        .iter()
        .map(|account| AccountId32::from_bytes(account.bytes))
        .collect())
}

#[cfg(feature = "chain")]
fn fee_snapshot_to_abi(snapshot: BestFeeSnapshot) -> CitizenSdkFeeSnapshotInfo {
    CitizenSdkFeeSnapshotInfo {
        best_block: block_to_abi(snapshot.block()),
        fee_rate_parts: snapshot.policy().fee_rate_parts(),
        minimum_fee_fen: u128_to_abi(snapshot.policy().minimum_fee_fen()),
        existential_deposit_fen: u128_to_abi(snapshot.existential_deposit_fen()),
        FLAT_FEE: u128_to_abi(snapshot.FLAT_FEE()),
        ..CitizenSdkFeeSnapshotInfo::default()
    }
}

fn wallet_profile_to_abi(
    profile: Option<&WalletProfile>,
) -> FfiResult<CitizenSdkWalletProfileInfo> {
    let Some(profile) = profile else {
        return Ok(CitizenSdkWalletProfileInfo::default());
    };
    Ok(CitizenSdkWalletProfileInfo {
        present: 1,
        origin: match profile.origin() {
            WalletOrigin::Created => CitizenSdkWalletOrigin::Created,
            WalletOrigin::Imported => CitizenSdkWalletOrigin::Imported,
        } as u32,
        wallet_index: profile.wallet_index(),
        account_count: checked_count(profile.accounts().len(), "wallet account")?,
        created_at_millis: profile.created_at_millis(),
        master_account_id: account_id_to_abi(profile.master_account_id()),
        active_account_id: account_id_to_abi(profile.active_account_id()),
        ..CitizenSdkWalletProfileInfo::default()
    })
}

fn wallet_accounts(payload: &ResultPayload) -> FfiResult<(&[WalletAccount], Option<AccountId32>)> {
    match payload {
        ResultPayload::WalletProfile(Some(profile)) => {
            Ok((profile.accounts(), Some(profile.active_account_id())))
        }
        ResultPayload::WalletProfile(None) => Ok((&[], None)),
        // 描述、名称和账户必须能从同一WalletState读取，不要求平台另造热账户投影。 / The description, name and account must be read from the same WalletState, and the platform does not require another hot account projection.
        ResultPayload::WalletState(state) => match state.profile() {
            Some(profile) => Ok((profile.accounts(), Some(profile.active_account_id()))),
            None => Ok((&[], None)),
        },
        _ => Err(wrong_result("wallet profile or wallet state")),
    }
}

fn checked_count(value: usize, name: &str) -> FfiResult<u32> {
    u32::try_from(value).map_err(|_| FfiError::internal(format!("{name} count exceeds u32")))
}

unsafe fn ensure_copy_destination(
    bytes: &[u8],
    buffer: *mut u8,
    capacity: u64,
    name: &str,
) -> FfiResult<()> {
    let capacity = usize::try_from(capacity)
        .map_err(|_| FfiError::invalid(format!("{name} capacity is too large")))?;
    if bytes.is_empty() || (buffer.is_null() && capacity == 0) {
        return Ok(());
    }
    if buffer.is_null() || capacity < bytes.len() {
        return Err(FfiError::invalid(format!(
            "{name} buffer is null or too small"
        )));
    }
    Ok(())
}

// 这反映了一个公共双缓冲副本ABI。 保持所有指针/容量/ 所需长度字段可见，使写入前飞行规则 可以在边界上进行审查，就像下面的三个缓冲助手一样。
// This mirrors one public two-buffer copy ABI. Keeping all pointer/capacity/
// required-length fields visible makes the preflight-before-write rule
// reviewable at the boundary, just as the three-buffer helper below does.
#[allow(clippy::too_many_arguments)]
unsafe fn copy_pair(
    first: &[u8],
    first_buffer: *mut u8,
    first_capacity: u64,
    first_required: *mut u64,
    second: &[u8],
    second_buffer: *mut u8,
    second_capacity: u64,
    second_required: *mut u64,
) -> FfiResult<()> {
    require_output(first_required, "first_required")?;
    require_output(second_required, "second_required")?;
    ensure_copy_destination(first, first_buffer, first_capacity, "first")?;
    ensure_copy_destination(second, second_buffer, second_capacity, "second")?;
    ptr::write(first_required, first.len() as u64);
    ptr::write(second_required, second.len() as u64);
    if !first.is_empty() && !first_buffer.is_null() {
        ptr::copy_nonoverlapping(first.as_ptr(), first_buffer, first.len());
    }
    if !second.is_empty() && !second_buffer.is_null() {
        ptr::copy_nonoverlapping(second.as_ptr(), second_buffer, second.len());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn copy_three(
    first: &[u8],
    first_buffer: *mut u8,
    first_capacity: u64,
    first_required: *mut u64,
    second: &[u8],
    second_buffer: *mut u8,
    second_capacity: u64,
    second_required: *mut u64,
    third: &[u8],
    third_buffer: *mut u8,
    third_capacity: u64,
    third_required: *mut u64,
) -> FfiResult<()> {
    require_output(first_required, "first_required")?;
    require_output(second_required, "second_required")?;
    require_output(third_required, "third_required")?;
    ensure_copy_destination(first, first_buffer, first_capacity, "first")?;
    ensure_copy_destination(second, second_buffer, second_capacity, "second")?;
    ensure_copy_destination(third, third_buffer, third_capacity, "third")?;
    ptr::write(first_required, first.len() as u64);
    ptr::write(second_required, second.len() as u64);
    ptr::write(third_required, third.len() as u64);
    if !first.is_empty() && !first_buffer.is_null() {
        ptr::copy_nonoverlapping(first.as_ptr(), first_buffer, first.len());
    }
    if !second.is_empty() && !second_buffer.is_null() {
        ptr::copy_nonoverlapping(second.as_ptr(), second_buffer, second.len());
    }
    if !third.is_empty() && !third_buffer.is_null() {
        ptr::copy_nonoverlapping(third.as_ptr(), third_buffer, third.len());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/abi/wallet.rs"]
mod tests;

#[cfg(all(test, not(feature = "chain")))]
mod no_chain_tests {
//! 验证未启用链模块时公开符号拒绝请求且不解引用宿主指针。 / Verify that when the chain module is not enabled, the public symbol rejects the request and does not refer to the host pointer.

use super::*;
use crate::abi::transaction::citizensdk_get_transaction_history;
use crate::abi::transaction::citizensdk_sync_transaction_history;

#[test]
fn chain_symbols_reject_without_dereferencing_host_pointers() {
    // 没有链模块时，无效指针不会被读取；公开符号仍返回统一 Unsupported。 / When there is no chain module, the invalid pointer will not be read; the public symbol will still return the unified Unsupported.
    let unsupported = CitizenSdkErrorCode::Unsupported.as_i32();
    unsafe {
        assert_eq!(citizensdk_get_genesis_hash(0, ptr::null_mut()), unsupported);
        assert_eq!(
            citizensdk_get_finalized_account_balances(0, ptr::null(), u32::MAX, ptr::null_mut()),
            unsupported
        );
        assert_eq!(
            citizensdk_get_finalized_account_balance(0, ptr::null(), ptr::null_mut()),
            unsupported
        );
        assert_eq!(
            citizensdk_get_account_nonce(0, ptr::null(), ptr::null_mut()),
            unsupported
        );
        assert_eq!(
            citizensdk_get_best_fee_snapshot(0, ptr::null_mut()),
            unsupported
        );
        assert_eq!(
            citizensdk_get_transaction_history(0, ptr::null(), 100, ptr::null_mut()),
            unsupported
        );
        assert_eq!(
            citizensdk_sync_transaction_history(0, ptr::null_mut()),
            unsupported
        );
        assert_eq!(
            citizensdk_result_get_fee_snapshot(0, ptr::null_mut()),
            unsupported
        );
    }
}

}

#[no_mangle]
/// 复制携带算法所需公钥的签名信封，输出缓冲区由调用方持有。 / Copy the signature envelope carrying the public key required by the algorithm, and the output buffer is held by the caller.
/// # 安全要求 / # Safety requirements
/// 输出缓冲区须在声明容量内可写，所需长度指针也须可写。 / The output buffer must be writeable within the declared capacity, and the required length pointer must also be writeable.
pub unsafe extern "C" fn citizensdk_result_get_signature_bytes(result: CitizenSdkResultHandle, buffer: *mut u8, capacity: u64, required: *mut u64) -> i32 {
    ffi_status(|| {
        let owned = ownership::get(result)?;
        let ResultPayload::Signature(signature) = &owned.payload else { return Err(wrong_result("signature")) };
        copy_to_host(&signature.to_wire(), buffer, capacity, required)
    })
}

#[no_mangle]
pub extern "C" fn citizensdk_default_account_algorithm() -> u32 { mldsa::AccountAlgorithm::default() as u32 }
