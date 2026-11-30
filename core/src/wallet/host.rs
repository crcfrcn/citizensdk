//! 桥接真实系统金库回调，管理操作登记、借用和秘密字节所有权。 / Bridge actual system-vault callbacks, managing operation registration, borrowing, and ownership of secret bytes.

// 桥接系统金库异步C回调，校验结果并管理宿主操作及秘密字节所有权。 / Bridge system vault asynchronous C callback, check results and manage host operation and secret byte ownership.

use std::collections::hash_map::Entry;

use std::collections::HashMap;

use std::ffi::c_void;

use std::sync::atomic::AtomicU64;

use std::sync::atomic::Ordering;

use std::sync::Arc;

use std::sync::Mutex;

use std::sync::OnceLock;

use crate::error::ContractError;

use crate::error::ContractErrorCode;

use crate::ContractFuture;

use crate::wallet::vault::EncryptedSecretEnvelope;

use crate::wallet::vault::Hash32Bytes;

use crate::wallet::vault::SecretBuffer;

use crate::wallet::vault::SecretKind;

use crate::wallet::vault::SecretRef;

use crate::wallet::vault::SecretVault;

use crate::wallet::vault::VaultAvailability;

use crate::wallet::vault::VaultGeneration;

use aes_gcm::aead::Aead;

use aes_gcm::aead::KeyInit;

use aes_gcm::aead::Payload;

use aes_gcm::Aes256Gcm;

use aes_gcm::Nonce;

use futures_channel::oneshot;

use sha2::Digest;

use sha2::Sha256;

use zeroize::Zeroize;

use zeroize::Zeroizing;

use crate::abi::value::CitizenSdkBytesView;

use crate::abi::value::CitizenSdkErrorCode;

use crate::abi::value::{CITIZENSDK_HOST_DEK_BYTES, CitizenSdkMutableBytesView, CitizenSdkHostVaultAvailability, CitizenSdkHostBytesKind, CitizenSdkHostId128, CitizenSdkHostWalletKeyRefV1, CitizenSdkHostStatusResultV1, CitizenSdkHostBoolResultV1, CitizenSdkHostVaultAvailabilityResultV1, CitizenSdkHostBytesResultV1, CitizenSdkHostStatusCompletionV1, CitizenSdkHostBoolCompletionV1, CitizenSdkHostVaultAvailabilityCompletionV1, CitizenSdkHostBytesCompletionV1, CitizenSdkHostSecretVaultV1, HostProviderError, decode_host_error_code, validate_secret_vault_v1, validate_status_result_v1, validate_bool_result_v1, validate_vault_availability_result_v1, validate_bytes_result_v1, validate_mutable_dek_view};

// ------------------------------------------------------------------------ 生产桥梁。 完成回调使用进程全局64位令牌 注册表，永不取消引用`sdk_context`，消除实例指向器 UAF当主机在SDK期货被取消后完成时。
// -------------------------------------------------------------------------
// Production bridge. Completion callbacks use a process-global 64-bit token
// registry and never dereference `sdk_context`, eliminating instance-pointer
// UAF when a host completes after an SDK future was cancelled.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PendingKind {
    Status,
    Bool,
    VaultAvailability,
    WrappedDek,
    UnwrappedDek,
}

enum HostCompletion {
    Status(CitizenSdkErrorCode),
    Bool(CitizenSdkErrorCode, bool),
    VaultAvailability(CitizenSdkErrorCode, Option<CitizenSdkHostVaultAvailability>),
    WrappedDek(CitizenSdkErrorCode, Option<Vec<u8>>),
    UnwrappedDek(CitizenSdkErrorCode, Zeroizing<Vec<u8>>),
}

struct PendingHostOperation {
    owner_id: u64,
    kind: PendingKind,
    sender: oneshot::Sender<Result<HostCompletion, ContractError>>,
    secret_buffer: Option<Zeroizing<Vec<u8>>>,
}

#[derive(Default)]
struct HostOperationRegistry {
    pending: HashMap<u64, PendingHostOperation>,
    /// 完成操作已原子领取此操作，但回调尚未返回。destroy 必须将此阶段计入未完成工作，因为回调仍在执行 SDK 代码，也可能继续复制宿主内存。
    /// A completion has atomically claimed this operation but its callback has
    /// not returned yet. Destroy must count this phase as outstanding because
    /// the callback still executes SDK code and may still copy host memory.
    completing: HashMap<u64, u64>,
}

static NEXT_HOST_OWNER_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_HOST_OPERATION_ID: AtomicU64 = AtomicU64::new(1);
static HOST_OPERATIONS: OnceLock<Mutex<HostOperationRegistry>> = OnceLock::new();

fn host_operations() -> &'static Mutex<HostOperationRegistry> {
    HOST_OPERATIONS.get_or_init(|| Mutex::new(HostOperationRegistry::default()))
}

fn next_global_id(counter: &AtomicU64, message: &'static str) -> Result<u64, ContractError> {
    counter
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1).filter(|next| *next != 0)
        })
        .map_err(|_| ContractError::new(ContractErrorCode::Internal, message))
}

fn reserve_host_operation(
    owner_id: u64,
    kind: PendingKind,
    secret_buffer: Option<Zeroizing<Vec<u8>>>,
) -> Result<
    (
        u64,
        oneshot::Receiver<Result<HostCompletion, ContractError>>,
    ),
    ContractError,
> {
    let operation_id = next_global_id(
        &NEXT_HOST_OPERATION_ID,
        "host operation id space is exhausted",
    )?;
    let (sender, receiver) = oneshot::channel();
    let mut registry = host_operations().lock().map_err(|_| {
        ContractError::new(
            ContractErrorCode::Internal,
            "host operation registry is poisoned",
        )
    })?;
    if registry.completing.contains_key(&operation_id) {
        return Err(ContractError::new(
            ContractErrorCode::Internal,
            "host operation id collided with an active completion",
        ));
    }
    match registry.pending.entry(operation_id) {
        Entry::Vacant(entry) => {
            entry.insert(PendingHostOperation {
                owner_id,
                kind,
                sender,
                secret_buffer,
            });
        }
        Entry::Occupied(_) => {
            return Err(ContractError::new(
                ContractErrorCode::Internal,
                "host operation id collided with a pending operation",
            ));
        }
    }
    Ok((operation_id, receiver))
}

fn operation_token(operation_id: u64) -> *mut c_void {
    operation_id as usize as *mut c_void
}

fn token_operation_id(context: *mut c_void) -> u64 {
    context as usize as u64
}

fn reject_host_operation(operation_id: u64) -> Result<(), ContractError> {
    let removed = host_operations()
        .lock()
        .map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation registry is poisoned",
            )
        })?
        .pending
        .remove(&operation_id);
    if removed.is_none() {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "host completed an operation and then rejected its dispatch",
        ));
    }
    Ok(())
}

fn settle_production_dispatch(operation_id: u64, status: i32) -> Result<(), ContractError> {
    match decode_host_error_code(status) {
        Ok(CitizenSdkErrorCode::Ok) => Ok(()),
        Ok(code) => {
            reject_host_operation(operation_id)?;
            Err(host_error(code, "host rejected CitizenSDK operation"))
        }
        Err(error) => {
            // 未知的同步整数仍然是接受前的拒绝： 在显示他们稳定的INTERNAL地图之前删除预订。
            // Unknown synchronous integers are still rejection-before-acceptance:
            // remove the reservation before surfacing their stable INTERNAL map.
            reject_host_operation(operation_id)?;
            Err(host_provider_contract_error(error))
        }
    }
}

async fn await_host_completion(
    receiver: oneshot::Receiver<Result<HostCompletion, ContractError>>,
) -> Result<HostCompletion, ContractError> {
    receiver.await.map_err(|_| {
        ContractError::new(
            ContractErrorCode::Internal,
            "host completion channel closed before exactly-once completion",
        )
    })?
}

fn complete_host_operation(
    operation_id: u64,
    actual_kind: PendingKind,
    build: impl FnOnce(PendingKind, Option<Zeroizing<Vec<u8>>>) -> Result<HostCompletion, ContractError>,
) {
    let Some(mut claim) = claim_host_operation(operation_id) else {
        // 重复的、拒绝的延迟和未知的完成会被忽略 不去引用任何实例拥有的指针。
        // Duplicate, late-after-rejection, and unknown completions are ignored
        // without dereferencing any instance-owned pointer.
        return;
    };
    let Some(entry) = claim.entry.take() else {
        // `claim_host_operation` 使用一个条目构造此 guard。保持回调边界不发生 panic；若未来内部修改破坏该不变量，应直接拒绝。
        // `claim_host_operation` constructs this guard with an entry. Keep the
        // callback boundary panic-free and fail closed if that invariant is
        // ever broken by a future internal change.
        return;
    };
    let completion = if pending_kinds_match(entry.kind, actual_kind) {
        build(entry.kind, entry.secret_buffer)
    } else {
        Err(ContractError::new(
            ContractErrorCode::Integrity,
            "host completion kind does not match the accepted operation",
        ))
    };
    let _ = entry.sender.send(completion);
    // `claim` 在校验、复制宿主内存与交付结果期间一直存活。其 Drop 是线性化点，经过此点 destroy 才能不再把当前回调计入未完成工作。
    // `claim` remains alive through validation, host-memory copying and result
    // delivery. Its Drop is the linearization point at which destroy may stop
    // counting this callback as outstanding.
}

struct ClaimedHostOperation {
    operation_id: u64,
    owner_id: u64,
    entry: Option<PendingHostOperation>,
}

impl Drop for ClaimedHostOperation {
    fn drop(&mut self) {
        if let Ok(mut registry) = host_operations().lock() {
            let removed = registry.completing.remove(&self.operation_id);
            debug_assert_eq!(removed, Some(self.owner_id));
        }
    }
}

/// 以原子方式将一个操作从待定状态移动到正在进行的回调。 这 保留精确一次的索赔，同时关闭销毁/删除回调间隙。
/// Atomically moves one operation from pending to callback-in-progress. This
/// preserves exactly-once claim while closing the destroy/remove callback gap.
fn claim_host_operation(operation_id: u64) -> Option<ClaimedHostOperation> {
    let mut registry = host_operations().lock().ok()?;
    let entry = registry.pending.remove(&operation_id)?;
    let owner_id = entry.owner_id;
    if registry.completing.contains_key(&operation_id) {
        // 单调递增 ID 使此情况不可达；若发现注册表损坏，恢复 pending 事实并直接拒绝。
        // Monotonic IDs make this unreachable; restore the pending fact and
        // fail closed if registry corruption is ever observed.
        registry.pending.insert(operation_id, entry);
        return None;
    }
    registry.completing.insert(operation_id, owner_id);
    Some(ClaimedHostOperation {
        operation_id,
        owner_id,
        entry: Some(entry),
    })
}

const fn pending_kinds_match(expected: PendingKind, actual: PendingKind) -> bool {
    matches!(
        (expected, actual),
        (PendingKind::Status, PendingKind::Status)
            | (PendingKind::Bool, PendingKind::Bool)
            | (
                PendingKind::VaultAvailability,
                PendingKind::VaultAvailability
            )
            | (PendingKind::WrappedDek, PendingKind::WrappedDek)
            | (PendingKind::UnwrappedDek, PendingKind::UnwrappedDek)
    )
}

fn completion_guard(operation: impl FnOnce() + std::panic::UnwindSafe) {
    let _ = std::panic::catch_unwind(operation);
}

/// 在可以声明不相关的之前，拒绝交叉的非空完成 操作。 主机在派发时收到这两个值，并且必须将它们返回为 一对不可分割的身份。 此检查故意不执行注册 访问；延迟或恶意回调不能使用真正的令牌 另一个结果ID取消、完成或以其他方式观察该操作。
/// Rejects a crossed non-null completion before it can claim an unrelated
/// operation. The host receives both values at dispatch and must return them as
/// one inseparable identity pair. This check deliberately performs no registry
/// access; a late or malicious callback cannot use a real token together with
/// another result ID to cancel, complete, or otherwise observe that operation.
const fn completion_identity_matches(token: u64, result_operation_id: u64) -> bool {
    token == result_operation_id
}

unsafe extern "C" fn production_status_completion(
    sdk_context: *mut c_void,
    result: *const CitizenSdkHostStatusResultV1,
) {
    completion_guard(|| {
        let token = token_operation_id(sdk_context);
        if token == 0 {
            return;
        }
        if result.is_null() {
            complete_host_operation(token, PendingKind::Status, |_, _| {
                Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host status completion result is null",
                ))
            });
            return;
        }
        // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
        let result = unsafe { *result };
        if !completion_identity_matches(token, result.host_operation_id) {
            return;
        }
        let kind = host_operations()
            .lock()
            .ok()
            .and_then(|registry| registry.pending.get(&token).map(|entry| entry.kind));
        let Some(kind @ (PendingKind::Status | PendingKind::UnwrappedDek)) = kind else {
            complete_host_operation(token, PendingKind::Status, |_, _| {
                Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host status completion reached the wrong operation kind",
                ))
            });
            return;
        };
        complete_host_operation(token, kind, |expected, secret_buffer| {
            let code =
                validate_status_result_v1(&result, token).map_err(host_provider_contract_error)?;
            match expected {
                PendingKind::Status => Ok(HostCompletion::Status(code)),
                PendingKind::UnwrappedDek => {
                    let buffer = secret_buffer.ok_or_else(|| {
                        ContractError::new(
                            ContractErrorCode::Internal,
                            "unwrap operation lost its Rust-owned DEK buffer",
                        )
                    })?;
                    Ok(HostCompletion::UnwrappedDek(code, buffer))
                }
                _ => Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host status completion reached an incompatible operation",
                )),
            }
        });
    });
}

unsafe extern "C" fn production_bool_completion(
    sdk_context: *mut c_void,
    result: *const CitizenSdkHostBoolResultV1,
) {
    completion_guard(|| {
        let token = token_operation_id(sdk_context);
        if token == 0 {
            return;
        }
        if result.is_null() {
            complete_host_operation(token, PendingKind::Bool, |_, _| {
                Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host boolean completion result is null",
                ))
            });
            return;
        }
        // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
        let result = unsafe { *result };
        if !completion_identity_matches(token, result.host_operation_id) {
            return;
        }
        complete_host_operation(token, PendingKind::Bool, |_, _| {
            let (code, value) =
                validate_bool_result_v1(&result, token).map_err(host_provider_contract_error)?;
            Ok(HostCompletion::Bool(code, value))
        });
    });
}

unsafe extern "C" fn production_vault_availability_completion(
    sdk_context: *mut c_void,
    result: *const CitizenSdkHostVaultAvailabilityResultV1,
) {
    completion_guard(|| {
        let token = token_operation_id(sdk_context);
        if token == 0 {
            return;
        }
        if result.is_null() {
            complete_host_operation(token, PendingKind::VaultAvailability, |_, _| {
                Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "vault availability completion result is null",
                ))
            });
            return;
        }
        // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
        let result = unsafe { *result };
        if !completion_identity_matches(token, result.host_operation_id) {
            return;
        }
        complete_host_operation(token, PendingKind::VaultAvailability, |_, _| {
            let (code, availability) = validate_vault_availability_result_v1(&result, token)
                .map_err(host_provider_contract_error)?;
            Ok(HostCompletion::VaultAvailability(code, availability))
        });
    });
}

unsafe extern "C" fn production_wrapped_dek_completion(
    sdk_context: *mut c_void,
    result: *const CitizenSdkHostBytesResultV1,
) {
    completion_guard(|| {
        let token = token_operation_id(sdk_context);
        if token == 0 {
            return;
        }
        if result.is_null() {
            complete_host_operation(token, PendingKind::WrappedDek, |_, _| {
                Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "wrapped DEK completion result is null",
                ))
            });
            return;
        }
        // SAFETY：主机合同保持此调用的结果可读性。 / SAFETY: the host contract keeps the result readable for this call.
        let result = unsafe { *result };
        if !completion_identity_matches(token, result.host_operation_id) {
            return;
        }
        complete_host_operation(token, PendingKind::WrappedDek, |_, _| {
            let code =
                validate_bytes_result_v1(&result, token, CitizenSdkHostBytesKind::WrappedDek)
                    .map_err(host_provider_contract_error)?;
            let bytes = if code == CitizenSdkErrorCode::Ok {
                Some(copy_host_view(result.bytes)?)
            } else {
                None
            };
            Ok(HostCompletion::WrappedDek(code, bytes))
        });
    });
}

fn copy_host_view(view: CitizenSdkBytesView) -> Result<Vec<u8>, ContractError> {
    let len = usize::try_from(view.len).map_err(|_| {
        ContractError::new(
            ContractErrorCode::Integrity,
            "host byte view length exceeds this platform",
        )
    })?;
    if len == 0 {
        return Ok(Vec::new());
    }
    if view.data.is_null() {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "host returned a null non-empty byte view",
        ));
    }
    // SAFETY：主机合同保持此视图可读以完成 呼叫；在此副本之前，所有公共验证者都绑定了`len`。
    // SAFETY: the host contract keeps this view readable for the completion
    // call; all public validators bounded `len` before this copy.
    Ok(unsafe { std::slice::from_raw_parts(view.data, len) }.to_vec())
}

fn host_provider_contract_error(error: HostProviderError) -> ContractError {
    host_error(error.code(), error.message())
}

pub(crate) fn host_error(code: CitizenSdkErrorCode, message: &'static str) -> ContractError {
    let contract = match code {
        CitizenSdkErrorCode::InvalidArgument | CitizenSdkErrorCode::InvalidHandle => {
            ContractErrorCode::InvalidArgument
        }
        CitizenSdkErrorCode::InvalidState | CitizenSdkErrorCode::Busy => {
            ContractErrorCode::InvalidState
        }
        CitizenSdkErrorCode::Unsupported => ContractErrorCode::Unsupported,
        CitizenSdkErrorCode::Unavailable => ContractErrorCode::Unavailable,
        CitizenSdkErrorCode::NotReady | CitizenSdkErrorCode::QueueFull => {
            ContractErrorCode::NotReady
        }
        CitizenSdkErrorCode::NotFound => ContractErrorCode::NotFound,
        CitizenSdkErrorCode::Conflict => ContractErrorCode::Conflict,
        CitizenSdkErrorCode::Integrity => ContractErrorCode::Integrity,
        CitizenSdkErrorCode::AuthenticationCancelled | CitizenSdkErrorCode::Cancelled => {
            ContractErrorCode::AuthenticationCancelled
        }
        CitizenSdkErrorCode::AuthenticationRequired => ContractErrorCode::AuthenticationRequired,
        CitizenSdkErrorCode::KeyInvalidated => ContractErrorCode::KeyInvalidated,
        CitizenSdkErrorCode::PermissionDenied => ContractErrorCode::PermissionDenied,
        CitizenSdkErrorCode::Storage => ContractErrorCode::Storage,
        CitizenSdkErrorCode::Network => ContractErrorCode::Network,
        CitizenSdkErrorCode::Decode => ContractErrorCode::Decode,
        CitizenSdkErrorCode::Timeout => ContractErrorCode::Timeout,
        CitizenSdkErrorCode::Ok | CitizenSdkErrorCode::Internal | CitizenSdkErrorCode::Panic => {
            ContractErrorCode::Internal
        }
    };
    ContractError::new(contract, message)
}

#[derive(Clone, Copy)]
struct SendSecretVault(CitizenSdkHostSecretVaultV1);
// SAFETY: 宿主保证回调/context线程安全并持有到Core成功销毁。 / SAFETY: The host ensures that the callback/context thread is safe and holds it to Core for successful destruction.
unsafe impl Send for SendSecretVault {}
// SAFETY: 宿主保证回调/context线程安全并持有到Core成功销毁。 / SAFETY: The host ensures that the callback/context thread is safe and holds it to Core for successful destruction.
unsafe impl Sync for SendSecretVault {}

struct Host {
    owner_id: u64,
    operation_gate: Mutex<HostOperationGate>,
    vault: Option<SendSecretVault>,
}

struct HostOperationGate {
    accepting: bool,
}

impl Host {
    /// 将受理检查与全局 pending 注册表插入操作线性化；`close_operation_gate` 返回后，显式重开之前不得再插入属于该所有者的操作。
    /// Linearizes the accepting check and insertion into the global pending
    /// registry. Once `close_operation_gate` returns, no operation for this
    /// owner can be inserted until an explicit reopen.
    fn reserve_operation(
        &self,
        kind: PendingKind,
        secret_buffer: Option<Zeroizing<Vec<u8>>>,
    ) -> Result<
        (
            u64,
            oneshot::Receiver<Result<HostCompletion, ContractError>>,
        ),
        ContractError,
    > {
        let gate = self.operation_gate.lock().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation gate is poisoned",
            )
        })?;
        if !gate.accepting {
            return Err(ContractError::new(
                ContractErrorCode::InvalidState,
                "host operation gate is closed for teardown",
            ));
        }
        // 保持准入门加锁直到 pending 条目可见，使并发 close 完整发生在本次预留之前或之后。
        // Keep the gate locked until the pending entry is visible. A concurrent
        // close therefore happens entirely before this reservation or after it.
        reserve_host_operation(self.owner_id, kind, secret_buffer)
    }

    fn close_operation_gate(&self) -> Result<(), ContractError> {
        let mut gate = self.operation_gate.lock().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation gate is poisoned",
            )
        })?;
        gate.accepting = false;
        Ok(())
    }

    fn reopen_operation_gate(&self) -> Result<(), ContractError> {
        let mut gate = self.operation_gate.lock().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation gate is poisoned",
            )
        })?;
        gate.accepting = true;
        Ok(())
    }

    async fn call_status(
        &self,
        dispatch: impl FnOnce(u64, *mut c_void, CitizenSdkHostStatusCompletionV1) -> i32,
    ) -> Result<CitizenSdkErrorCode, ContractError> {
        let (operation_id, receiver) = self.reserve_operation(PendingKind::Status, None)?;
        let status = dispatch(
            operation_id,
            operation_token(operation_id),
            Some(production_status_completion),
        );
        settle_production_dispatch(operation_id, status)?;
        match await_host_completion(receiver).await? {
            HostCompletion::Status(code) => Ok(code),
            _ => Err(ContractError::new(
                ContractErrorCode::Integrity,
                "host status operation received a different completion payload",
            )),
        }
    }

    async fn call_bool(
        &self,
        dispatch: impl FnOnce(u64, *mut c_void, CitizenSdkHostBoolCompletionV1) -> i32,
    ) -> Result<(CitizenSdkErrorCode, bool), ContractError> {
        let (operation_id, receiver) = self.reserve_operation(PendingKind::Bool, None)?;
        let status = dispatch(
            operation_id,
            operation_token(operation_id),
            Some(production_bool_completion),
        );
        settle_production_dispatch(operation_id, status)?;
        match await_host_completion(receiver).await? {
            HostCompletion::Bool(code, value) => Ok((code, value)),
            _ => Err(ContractError::new(
                ContractErrorCode::Integrity,
                "host boolean operation received a different completion payload",
            )),
        }
    }

    async fn call_availability(
        &self,
        dispatch: impl FnOnce(u64, *mut c_void, CitizenSdkHostVaultAvailabilityCompletionV1) -> i32,
    ) -> Result<(CitizenSdkErrorCode, Option<CitizenSdkHostVaultAvailability>), ContractError> {
        let (operation_id, receiver) =
            self.reserve_operation(PendingKind::VaultAvailability, None)?;
        let status = dispatch(
            operation_id,
            operation_token(operation_id),
            Some(production_vault_availability_completion),
        );
        settle_production_dispatch(operation_id, status)?;
        match await_host_completion(receiver).await? {
            HostCompletion::VaultAvailability(code, availability) => Ok((code, availability)),
            _ => Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault availability received a different completion payload",
            )),
        }
    }

    async fn call_wrap_dek(
        &self,
        plaintext_dek: Zeroizing<Vec<u8>>,
        dispatch: impl FnOnce(
            u64,
            CitizenSdkBytesView,
            *mut c_void,
            CitizenSdkHostBytesCompletionV1,
        ) -> i32,
    ) -> Result<(CitizenSdkErrorCode, Option<Vec<u8>>), ContractError> {
        if plaintext_dek.len() != CITIZENSDK_HOST_DEK_BYTES as usize {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "vault wrap input must be exactly 32 bytes",
            ));
        }
        // 当其所有者搬入时，Vec分配保持稳定 待注册。 它在第一次完成时被归零/丢掉或 同步拒绝，即使等待的SDK期货被取消。
        // The Vec allocation remains stable when its owner moves into the
        // pending registry. It is zeroized/dropped by the first completion or
        // synchronous rejection, even if the awaiting SDK future is cancelled.
        let input = input_view(plaintext_dek.as_ref());
        let (operation_id, receiver) =
            self.reserve_operation(PendingKind::WrappedDek, Some(plaintext_dek))?;
        let status = dispatch(
            operation_id,
            input,
            operation_token(operation_id),
            Some(production_wrapped_dek_completion),
        );
        settle_production_dispatch(operation_id, status)?;
        match await_host_completion(receiver).await? {
            HostCompletion::WrappedDek(code, bytes) => Ok((code, bytes)),
            _ => Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault wrap received a different completion payload",
            )),
        }
    }

    async fn call_unwrap_dek(
        &self,
        dispatch: impl FnOnce(
            u64,
            CitizenSdkMutableBytesView,
            *mut c_void,
            CitizenSdkHostStatusCompletionV1,
        ) -> i32,
    ) -> Result<(CitizenSdkErrorCode, Zeroizing<Vec<u8>>), ContractError> {
        // 将原始可变视图完全保持在同步调度端 这个未来。 待定注册表拥有支持缓冲区 等待，只有在完全完成一次后才把它交还。
        // Keep the raw mutable view entirely on the synchronous dispatch side
        // of this future.  The pending registry owns the backing buffer across
        // the await and hands it back only after the exactly-once completion.
        let receiver = {
            let mut buffer = Zeroizing::new(vec![0_u8; CITIZENSDK_HOST_DEK_BYTES as usize]);
            let output = CitizenSdkMutableBytesView {
                data: buffer.as_mut_ptr(),
                len: buffer.len() as u64,
            };
            validate_mutable_dek_view(output).map_err(host_provider_contract_error)?;
            let (operation_id, receiver) =
                self.reserve_operation(PendingKind::UnwrappedDek, Some(buffer))?;
            let status = dispatch(
                operation_id,
                output,
                operation_token(operation_id),
                Some(production_status_completion),
            );
            settle_production_dispatch(operation_id, status)?;
            receiver
        };
        match await_host_completion(receiver).await? {
            HostCompletion::UnwrappedDek(code, buffer) => Ok((code, buffer)),
            _ => Err(ContractError::new(
                ContractErrorCode::Integrity,
                "vault unwrap received a different completion payload",
            )),
        }
    }

    fn pending_count(&self) -> Result<usize, ContractError> {
        let registry = host_operations().lock().map_err(|_| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation registry is poisoned",
            )
        })?;
        let pending = registry
            .pending
            .values()
            .filter(|entry| entry.owner_id == self.owner_id)
            .count();
        let completing = registry
            .completing
            .values()
            .filter(|owner_id| **owner_id == self.owner_id)
            .count();
        pending.checked_add(completing).ok_or_else(|| {
            ContractError::new(
                ContractErrorCode::Internal,
                "host operation outstanding count overflowed",
            )
        })
    }
}

/// 实际金库拥有者；保有宿主回调和所有未完成的秘密缓冲。 / The actual owner of the vault; retain the host callback and all unfinished secret buffers.
#[derive(Clone)]
pub struct HostSecretVault {
    bridge: Arc<Host>,
    authorizing: Option<Arc<dyn Fn(u64) -> i32 + Send + Sync>>,
}

impl HostSecretVault {
    pub(crate) unsafe fn from_vault(
        value: *const CitizenSdkHostSecretVaultV1,
    ) -> Result<Self, ContractError> {
        let vault = crate::abi::read_versioned(value, "secret vault").map_err(|_| {
            ContractError::new(ContractErrorCode::InvalidArgument, "vault ABI differs")
        })?;
        validate_secret_vault_v1(&vault).map_err(host_provider_contract_error)?;
        Ok(Self {
            authorizing: None,
            bridge: Arc::new(Host {
                owner_id: next_global_id(&NEXT_HOST_OWNER_ID, "host provider owner id exhausted")?,
                operation_gate: Mutex::new(HostOperationGate { accepting: true }),
                vault: Some(SendSecretVault(vault)),
            }),
        })
    }

    /// 只为当前查看创建值级观察器，仍共享本实例原 Host/AES 路径；禁止全局认证标记。 / Create a value-level observer only for the current view, and still share the original Host/AES path of this instance; prohibit global authentication marks.
    pub(crate) fn private_key_view_vault(
        &self,
        authorizing: Arc<dyn Fn(u64) -> i32 + Send + Sync>,
    ) -> Option<Arc<dyn SecretVault>> {
        self.bridge.vault.map(|_| {
            Arc::new(HostSecretVault {
                bridge: Arc::clone(&self.bridge),
                authorizing: Some(authorizing),
            }) as Arc<dyn SecretVault>
        })
    }

    pub fn pending_host_operations(&self) -> Result<usize, ContractError> {
        self.bridge.pending_count()
    }

    /// 无所能地冻结主机操作的创建以进行拆解。 足够的 接受检查和待定地图插入共享一个互斥，因此待定 在此返回后进行的扫描不能错过并发预约。
    /// Idempotently freezes creation of host operations for teardown. The
    /// accepting check and pending-map insertion share one mutex, so a pending
    /// scan performed after this returns cannot miss a concurrent reservation.
    pub fn close_host_operation_gate(&self) -> Result<(), ContractError> {
        self.bridge.close_operation_gate()
    }

    /// 在可恢复的销毁预检之后幂等恢复操作受理，例如因已受理宿主回调尚未结束而返回 BUSY。
    /// Idempotently restores operation acceptance after a recoverable destroy
    /// preflight (for example BUSY because an accepted host callback remains).
    pub fn reopen_host_operation_gate(&self) -> Result<(), ContractError> {
        self.bridge.reopen_operation_gate()
    }
}

fn input_view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}

fn host_id(bytes: [u8; 16]) -> CitizenSdkHostId128 {
    CitizenSdkHostId128 { bytes }
}

fn host_wallet_key(wallet_index: u32, generation: VaultGeneration) -> CitizenSdkHostWalletKeyRefV1 {
    CitizenSdkHostWalletKeyRefV1 {
        wallet_index,
        generation: host_id(*generation.as_bytes()),
        ..CitizenSdkHostWalletKeyRefV1::default()
    }
}

fn require_host_ok(code: CitizenSdkErrorCode, message: &'static str) -> Result<(), ContractError> {
    if code == CitizenSdkErrorCode::Ok {
        Ok(())
    } else {
        Err(host_error(code, message))
    }
}

const VAULT_ENVELOPE_FORMAT_VERSION: u32 = 1;
const VAULT_INNER_MAGIC: [u8; 4] = *b"CSVE";
const VAULT_INNER_VERSION: u16 = 1;
const VAULT_NONCE_BYTES: usize = 12;
const MAX_WRAPPED_DEK_BYTES: usize = 16 * 1024;
const MAX_VAULT_CIPHERTEXT_BYTES: usize = 64 * 1024;
const SECRET_AAD_PREFIX: &[u8] = b"citizensdk\0account-secret\0v1\0";

impl SecretVault for HostSecretVault {
    fn authorize_add_accounts(
        &self,
        operation: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, ()> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let callback = vault.0.authorize_add_accounts.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "追加认证回调缺失")
            })?;
            let context = vault.0.context as usize;
            let code = bridge
                .call_status(|id, token, complete| {
                    // SAFETY: 完整表验证及pending注册表保持context至真实回调终态。 / SAFETY: The complete table verification and the pending registry keep the context to the real callback terminal state.
                    unsafe {
                        callback(
                            context as *mut c_void,
                            id,
                            host_wallet_key(wallet_index, generation),
                            host_id(operation),
                            token,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "账户追加认证失败")
        })
    }

    fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let provider = bridge
                .vault
                .ok_or_else(|| ContractError::new(ContractErrorCode::Unsupported, "金库未提供"))?;
            let callback = provider.0.has_any_wallet_key.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "钱包密钥存在性回调缺失")
            })?;
            let context = provider.0.context as usize;
            let (code, value) = bridge
                .call_bool(|operation, token, complete| {
                    // SAFETY: 同一Host操作跟踪器验证真实操作ID及完整BoolResult，不重造完成路由。 / SAFETY: The same Host operation tracker verifies the real operation ID and the complete BoolResult, and completes the routing without remaking.
                    unsafe {
                        callback(
                            context as *mut c_void,
                            operation,
                            wallet_index,
                            token,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "钱包密钥存在性查询失败")?;
            Ok(value)
        })
    }

    fn availability(&self) -> ContractFuture<'_, VaultAvailability> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let callback = vault.0.availability.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "vault availability missing")
            })?;
            let host_context = vault.0.context as usize;
            let (code, availability) = bridge
                .call_availability(|operation_id, sdk_context, complete| {
                    // SAFETY：复制的回调/上下文合同。 / SAFETY: copied callback/context contract.
                    unsafe {
                        callback(
                            host_context as *mut c_void,
                            operation_id,
                            sdk_context,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "host vault availability failed")?;
            match availability.ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::Integrity,
                    "successful vault availability returned no value",
                )
            })? {
                CitizenSdkHostVaultAvailability::Available => Ok(VaultAvailability::Available),
                CitizenSdkHostVaultAvailability::NoStrongUserAuthentication => {
                    Ok(VaultAvailability::NoStrongUserAuthentication)
                }
                CitizenSdkHostVaultAvailability::Unsupported => Ok(VaultAvailability::Unsupported),
                CitizenSdkHostVaultAvailability::Unavailable => Ok(VaultAvailability::Unavailable),
            }
        })
    }

    // 密钥初始化只供新钱包调用；封装复用既有钥，不能把追加操作误认成创建所有者。 / Key initialization is only for new wallet calls; encapsulation reuses existing keys, and additional operations cannot be mistaken for creating the owner.
    fn ensure_wallet_key(
        &self,
        provisioning_operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, ()> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let ensure = vault.0.ensure_wallet_kek.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "vault KEK ensure missing")
            })?;
            let host_context = vault.0.context as usize;
            let code = bridge
                .call_status(|operation_id, sdk_context, complete| {
                    // SAFETY：复制的回调/上下文合同。 / SAFETY: copied callback/context contract.
                    unsafe {
                        ensure(
                            host_context as *mut c_void,
                            operation_id,
                            host_wallet_key(wallet_index, generation),
                            host_id(provisioning_operation_id),
                            sdk_context,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "host vault failed to ensure wallet KEK")
        })
    }

    fn seal(
        &self,
        provisioning_operation_id: [u8; 16],
        secret_ref: SecretRef,
        secret: SecretBuffer,
    ) -> ContractFuture<'_, EncryptedSecretEnvelope> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let aad = secret_aad(secret_ref);
            let aad_digest: [u8; 32] = Sha256::digest(&aad).into();
            let mut dek = Zeroizing::new(vec![0_u8; CITIZENSDK_HOST_DEK_BYTES as usize]);
            getrandom::fill(dek.as_mut_slice()).map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Unavailable,
                    "operating system randomness is unavailable for vault DEK",
                )
            })?;
            let mut nonce = [0_u8; VAULT_NONCE_BYTES];
            getrandom::fill(&mut nonce).map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Unavailable,
                    "operating system randomness is unavailable for vault nonce",
                )
            })?;
            let cipher = Aes256Gcm::new_from_slice(dek.as_ref()).map_err(|_| {
                ContractError::new(ContractErrorCode::Internal, "AES-256 key width is invalid")
            })?;
            let ciphertext = secret.with_secret(|bytes| {
                if bytes.len() != 32 {
                    return Err(ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "account child mini-secret must be exactly 32 bytes",
                    ));
                }
                cipher
                    .encrypt(
                        Nonce::from_slice(&nonce),
                        Payload {
                            msg: bytes,
                            aad: &aad,
                        },
                    )
                    .map_err(|_| {
                        ContractError::new(
                            ContractErrorCode::Internal,
                            "AES-GCM secret encryption failed",
                        )
                    })
            })?;

            // 封装前用本次既有DEK校验完整AES-GCM结果；不调用硬件解封、不缓存授权。 / Before packaging, use the existing DEK to check the complete AES-GCM results; do not call hardware to unblock and do not cache authorization.
            let verified = Zeroizing::new(
                cipher
                    .decrypt(
                        Nonce::from_slice(&nonce),
                        Payload {
                            msg: &ciphertext,
                            aad: &aad,
                        },
                    )
                    .map_err(|_| {
                        ContractError::new(ContractErrorCode::Integrity, "账户加密结果校验失败")
                    })?,
            );
            if !secret.with_secret(|bytes| bytes == verified.as_slice()) {
                return Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "账户加密回读不一致",
                ));
            }
            drop(verified);
            let wrap = vault.0.wrap_dek.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "vault DEK wrap missing")
            })?;
            let host_context = vault.0.context as usize;
            let (code, wrapped_dek) = bridge
                .call_wrap_dek(dek, |operation_id, plaintext_dek, sdk_context, complete| {
                    // SAFETY：复制的回调/上下文合同。 DEK视图 由待处理的注册表支持，直到完成。
                    // SAFETY: copied callback/context contract. The DEK view
                    // is backed by the pending registry through completion.
                    unsafe {
                        wrap(
                            host_context as *mut c_void,
                            operation_id,
                            host_wallet_key(secret_ref.wallet_index(), secret_ref.generation()),
                            host_id(provisioning_operation_id),
                            plaintext_dek,
                            sdk_context,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "host vault failed to wrap DEK")?;
            let wrapped_dek = wrapped_dek.ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::Integrity,
                    "successful vault wrap returned no wrapped DEK",
                )
            })?;
            let inner = encode_vault_inner(&nonce, &wrapped_dek, &ciphertext)?;
            EncryptedSecretEnvelope::try_new(
                VAULT_ENVELOPE_FORMAT_VERSION,
                Hash32Bytes::from_bytes(aad_digest),
                inner,
            )
        })
    }

    fn open(
        &self,
        secret_ref: SecretRef,
        envelope: EncryptedSecretEnvelope,
    ) -> ContractFuture<'_, SecretBuffer> {
        let bridge = Arc::clone(&self.bridge);
        let authorizing = self.authorizing.clone();
        Box::pin(async move {
            if envelope.format_version() != VAULT_ENVELOPE_FORMAT_VERSION {
                return Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "secret envelope format version is unsupported",
                ));
            }
            let aad = secret_aad(secret_ref);
            let aad_digest: [u8; 32] = Sha256::digest(&aad).into();
            if envelope.associated_data_digest().as_bytes() != &aad_digest {
                return Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "secret envelope AAD identity does not match SecretRef",
                ));
            }
            let DecodedVaultInner {
                nonce,
                wrapped_dek,
                ciphertext,
            } = decode_vault_inner(envelope.ciphertext())?;
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let unwrap = vault.0.unwrap_dek.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "vault DEK unwrap missing")
            })?;
            let host_context = vault.0.context as usize;
            let (code, dek) = bridge
                .call_unwrap_dek(|operation_id, output, sdk_context, complete| {
                    // 操作号已保留但尚未派发；拒绝会走原 settle_production_dispatch 回收 pending/DEK。 / The operation number has been kept but not yet distributed; if you refuse, you will go to the original settle_production_dispatch to recover pending/DEK.
                    if let Some(authorizing) = authorizing.as_ref() {
                        let status = authorizing(operation_id);
                        if status != CitizenSdkErrorCode::Ok as i32 {
                            return status;
                        }
                    }
                    // SAFETY：复制的回调/上下文合同。 `output`是 由待定注册处拥有，直到完成。
                    // SAFETY: copied callback/context contract. `output` is
                    // owned by the pending registry until completion.
                    unsafe {
                        unwrap(
                            host_context as *mut c_void,
                            operation_id,
                            host_wallet_key(secret_ref.wallet_index(), secret_ref.generation()),
                            input_view(&wrapped_dek),
                            output,
                            sdk_context,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "host vault failed to unwrap DEK")?;
            if dek.len() != CITIZENSDK_HOST_DEK_BYTES as usize {
                return Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "host vault returned a non-32-byte DEK",
                ));
            }
            let cipher = Aes256Gcm::new_from_slice(dek.as_ref()).map_err(|_| {
                ContractError::new(
                    ContractErrorCode::Integrity,
                    "unwrapped DEK width is invalid",
                )
            })?;
            let mut plaintext = cipher
                .decrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: &ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(|_| {
                    ContractError::new(
                        ContractErrorCode::Integrity,
                        "secret envelope AES-GCM authentication failed",
                    )
                })?;
            if plaintext.len() != 32 {
                plaintext.zeroize();
                return Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "decrypted child mini-secret has the wrong length",
                ));
            }
            SecretBuffer::try_new(plaintext)
        })
    }

    fn has_wallet_key(
        &self,
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, bool> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let callback = vault.0.has_wallet_kek.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "vault KEK query missing")
            })?;
            let host_context = vault.0.context as usize;
            let (code, value) = bridge
                .call_bool(|operation_id, sdk_context, complete| {
                    // SAFETY：复制的回调/上下文合同。 / SAFETY: copied callback/context contract.
                    unsafe {
                        callback(
                            host_context as *mut c_void,
                            operation_id,
                            host_wallet_key(wallet_index, generation),
                            sdk_context,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "host vault KEK query failed")?;
            Ok(value)
        })
    }

    fn delete_wallet_key(
        &self,
        cleanup_operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, ()> {
        let bridge = Arc::clone(&self.bridge);
        Box::pin(async move {
            let vault = bridge.vault.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Unsupported, "host vault is unavailable")
            })?;
            let callback = vault.0.retire_wallet_kek.ok_or_else(|| {
                ContractError::new(ContractErrorCode::Internal, "vault KEK retire missing")
            })?;
            let host_context = vault.0.context as usize;
            let code = bridge
                .call_status(|operation_id, sdk_context, complete| {
                    // 安全要求：遵循已复制的 callback/context 合同。宿主返回成功表示该代际退役已经持久化。
                    // SAFETY: copied callback/context contract. Host success
                    // means generation retirement is already durable.
                    unsafe {
                        callback(
                            host_context as *mut c_void,
                            operation_id,
                            host_wallet_key(wallet_index, generation),
                            host_id(cleanup_operation_id),
                            sdk_context,
                            complete,
                        )
                    }
                })
                .await?;
            require_host_ok(code, "host vault KEK retirement failed")
        })
    }
}

fn secret_aad(secret_ref: SecretRef) -> Vec<u8> {
    let mut aad = Vec::with_capacity(SECRET_AAD_PREFIX.len() + 4 + 16 + 16 + 32 + 1);
    aad.extend_from_slice(SECRET_AAD_PREFIX);
    aad.extend_from_slice(&secret_ref.wallet_index().to_le_bytes());
    aad.extend_from_slice(secret_ref.generation().as_bytes());
    aad.extend_from_slice(secret_ref.owner().as_bytes());
    aad.extend_from_slice(secret_ref.account_id().as_bytes());
    aad.push(match secret_ref.kind() {
        SecretKind::AccountMiniSecret => 1,
    });
    aad
}

fn encode_vault_inner(
    nonce: &[u8; VAULT_NONCE_BYTES],
    wrapped_dek: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, ContractError> {
    if wrapped_dek.is_empty()
        || wrapped_dek.len() > MAX_WRAPPED_DEK_BYTES
        || ciphertext.is_empty()
        || ciphertext.len() > MAX_VAULT_CIPHERTEXT_BYTES
    {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "vault envelope component length is invalid",
        ));
    }
    let wrapped_len = u32::try_from(wrapped_dek.len()).map_err(|_| {
        ContractError::new(
            ContractErrorCode::Integrity,
            "wrapped DEK length cannot be represented",
        )
    })?;
    let ciphertext_len = u32::try_from(ciphertext.len()).map_err(|_| {
        ContractError::new(
            ContractErrorCode::Integrity,
            "vault ciphertext length cannot be represented",
        )
    })?;
    let mut encoded =
        Vec::with_capacity(4 + 2 + 2 + 12 + 4 + 4 + wrapped_dek.len() + ciphertext.len());
    encoded.extend_from_slice(&VAULT_INNER_MAGIC);
    encoded.extend_from_slice(&VAULT_INNER_VERSION.to_le_bytes());
    encoded.extend_from_slice(&0_u16.to_le_bytes());
    encoded.extend_from_slice(nonce);
    encoded.extend_from_slice(&wrapped_len.to_le_bytes());
    encoded.extend_from_slice(&ciphertext_len.to_le_bytes());
    encoded.extend_from_slice(wrapped_dek);
    encoded.extend_from_slice(ciphertext);
    Ok(encoded)
}

struct DecodedVaultInner {
    nonce: [u8; 12],
    wrapped_dek: Vec<u8>,
    ciphertext: Vec<u8>,
}

fn decode_vault_inner(encoded: &[u8]) -> Result<DecodedVaultInner, ContractError> {
    const HEADER: usize = 28;
    if encoded.len() < HEADER || encoded[..4] != VAULT_INNER_MAGIC {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "vault envelope header is malformed",
        ));
    }
    if u16::from_le_bytes([encoded[4], encoded[5]]) != VAULT_INNER_VERSION
        || u16::from_le_bytes([encoded[6], encoded[7]]) != 0
    {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "vault envelope version or reserved field is invalid",
        ));
    }
    let nonce: [u8; 12] = encoded[8..20].try_into().map_err(|_| {
        ContractError::new(ContractErrorCode::Integrity, "vault nonce is truncated")
    })?;
    let wrapped_len = u32::from_le_bytes(encoded[20..24].try_into().map_err(|_| {
        ContractError::new(
            ContractErrorCode::Integrity,
            "wrapped DEK length is truncated",
        )
    })?) as usize;
    let ciphertext_len = u32::from_le_bytes(encoded[24..28].try_into().map_err(|_| {
        ContractError::new(
            ContractErrorCode::Integrity,
            "ciphertext length is truncated",
        )
    })?) as usize;
    if wrapped_len == 0
        || wrapped_len > MAX_WRAPPED_DEK_BYTES
        || ciphertext_len == 0
        || ciphertext_len > MAX_VAULT_CIPHERTEXT_BYTES
    {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "vault envelope component length exceeds its limit",
        ));
    }
    let wrapped_end = HEADER.checked_add(wrapped_len).ok_or_else(|| {
        ContractError::new(
            ContractErrorCode::Integrity,
            "wrapped DEK offset overflowed",
        )
    })?;
    let ciphertext_end = wrapped_end.checked_add(ciphertext_len).ok_or_else(|| {
        ContractError::new(ContractErrorCode::Integrity, "ciphertext offset overflowed")
    })?;
    if ciphertext_end != encoded.len() {
        return Err(ContractError::new(
            ContractErrorCode::Integrity,
            "vault envelope is truncated or has trailing bytes",
        ));
    }
    Ok(DecodedVaultInner {
        nonce,
        wrapped_dek: encoded[HEADER..wrapped_end].to_vec(),
        ciphertext: encoded[wrapped_end..ciphertext_end].to_vec(),
    })
}

#[cfg(test)]
#[path = "../../tests/abi/host.rs"]
mod production_tests;
