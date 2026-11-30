//! 管理实例和结果的真实句柄、借用及释放所有权。 / Manage the real handles of instances and results, borrow and release ownership.

// 登记公开结果及受控资源的所有权，并限制借用和释放。 / Register the ownership of public results and controlled resources, and restrict borrowing and release.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;

use crate::chain::AccountNonce;
use crate::chain::ChainSyncStatus;
use crate::transaction::ExecutionConclusion;
use crate::chain::ExportedChainState;
use crate::transaction::ExtrinsicWatchEvent;
use crate::chain::FinalizedAccountBalance;
use crate::chain::Hash32;
use crate::transaction::PreparedTransactionSummary;
use crate::chain::RuntimeContext;
use crate::sign::SigningCompletion;
use crate::sign::AccountSignature;
use crate::transaction::TransactionExecutionCompleted;
use crate::transaction::TransactionExecutionId;
use crate::transaction::TransactionHistoryPage;
use crate::chain::VerifiedBlockBody;
use crate::chain::VerifiedBlockHeader;
use crate::chain::VerifiedBlockRef;
use crate::wallet::model::WalletProfile;
use crate::wallet::WalletStateSnapshot;

#[derive(Clone, Debug)]
pub(crate) struct ExternalSigningPending {
    pub(crate) account_id: crate::chain::AccountId32,
    pub(crate) payload_hash: Hash32,
    pub(crate) expires_at: u64,
    pub(crate) session_id: String,
    pub(crate) transport_request: String,
}

#[derive(Clone, Debug)]
pub(crate) enum SigningOutcomePayload {
    Completed(SigningCompletion),
    ExternalPending(ExternalSigningPending),
}

#[derive(Clone, Debug)]
pub(crate) enum DefaultAccountChangePayload {
    Completed {
        current_default_account_id: crate::chain::AccountId32,
        payload_hash: Hash32,
        committed_revision: u64,
    },
    ExternalPending(ExternalSigningPending),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PreparedTransactionPayload {
    pub(crate) handle: crate::abi::value::CitizenSdkPreparedTransactionHandle,
    pub(crate) summary: PreparedTransactionSummary,
}

#[derive(Clone, Debug)]
pub(crate) struct TransactionExternalSigningPending {
    pub(crate) execution_id: TransactionExecutionId,
    pub(crate) source_account_id: crate::chain::AccountId32,
    pub(crate) call_data_hash: Hash32,
    pub(crate) external: ExternalSigningPending,
}

#[derive(Clone, Debug)]
pub(crate) enum TransactionExecutionPayload {
    ExternalPending(TransactionExternalSigningPending),
    Completed(TransactionExecutionCompleted),
}
#[cfg(feature = "chain")]
use crate::chain::account::BestFeeSnapshot;

use crate::abi::error::FfiError;
use crate::abi::error::FfiResult;
use crate::abi::value::CitizenSdkErrorCode;
use crate::abi::value::CitizenSdkFailureStage;
use crate::abi::value::CitizenSdkResultHandle;
use crate::abi::value::CitizenSdkResultInfo;
use crate::abi::value::CitizenSdkResultKind;

#[derive(Clone, Debug)]
pub enum ResultPayload {
    Empty,
    Block(VerifiedBlockRef),
    Storage(Option<Vec<u8>>),
    StorageBatch(Vec<Option<Vec<u8>>>),
    RuntimeContext(RuntimeContext),
    Hash(Hash32),
    Execution(ExecutionConclusion),
    Watch(ExtrinsicWatchEvent),
    ExportedState(ExportedChainState),
    AccountBalance(FinalizedAccountBalance),
    AccountBalances(Vec<FinalizedAccountBalance>),
    AccountNonce(AccountNonce),
    #[cfg(feature = "chain")]
    FeeSnapshot(BestFeeSnapshot),
    WalletProfile(Option<WalletProfile>),
    Signature(AccountSignature),
    PreparedWallet(u64),
    TransactionHistoryPage(TransactionHistoryPage),
    #[cfg(feature = "qr")]
    QrReview(std::sync::Arc<crate::abi::qr::QrReviewResult>),
    #[cfg(feature = "qr")]
    QrSigned(String),
    WalletState(Box<WalletStateSnapshot>),
    SigningOutcome(SigningOutcomePayload),
    DefaultAccountChange(DefaultAccountChangePayload),
    ChainSyncStatus(ChainSyncStatus),
    BlockHeader(VerifiedBlockHeader),
    BlockBody(VerifiedBlockBody),
    BlockRange(Vec<crate::chain::FinalizedBlockRef>),
    PreparedTransaction(PreparedTransactionPayload),
    TransactionExecution(TransactionExecutionPayload),
}

impl ResultPayload {
    pub const fn kind(&self) -> CitizenSdkResultKind {
        match self {
            Self::Empty => CitizenSdkResultKind::Empty,
            Self::Block(_) => CitizenSdkResultKind::BlockRef,
            Self::Storage(_) => CitizenSdkResultKind::StorageValue,
            Self::StorageBatch(_) => CitizenSdkResultKind::StorageBatch,
            Self::RuntimeContext(_) => CitizenSdkResultKind::RuntimeContext,
            Self::Hash(_) => CitizenSdkResultKind::ExtrinsicHash,
            Self::Execution(_) => CitizenSdkResultKind::ExecutionConclusion,
            Self::Watch(_) => CitizenSdkResultKind::WatchEvent,
            Self::ExportedState(_) => CitizenSdkResultKind::ExportedState,
            Self::AccountBalance(_) => CitizenSdkResultKind::AccountBalance,
            Self::AccountBalances(_) => CitizenSdkResultKind::AccountBalances,
            Self::AccountNonce(_) => CitizenSdkResultKind::AccountNonce,
            #[cfg(feature = "chain")]
            Self::FeeSnapshot(_) => CitizenSdkResultKind::FeeSnapshot,
            Self::WalletProfile(_) => CitizenSdkResultKind::WalletProfile,
            Self::Signature(_) => CitizenSdkResultKind::Signature,
            Self::PreparedWallet(_) => CitizenSdkResultKind::PreparedWallet,
            Self::TransactionHistoryPage(_) => CitizenSdkResultKind::TransactionHistoryPage,
            #[cfg(feature = "qr")]
            Self::QrReview(_) => CitizenSdkResultKind::QrReview,
            #[cfg(feature = "qr")]
            Self::QrSigned(_) => CitizenSdkResultKind::QrSigned,
            Self::WalletState(_) => CitizenSdkResultKind::WalletState,
            Self::SigningOutcome(_) => CitizenSdkResultKind::SigningOutcome,
            Self::DefaultAccountChange(_) => CitizenSdkResultKind::DefaultAccountChange,
            Self::ChainSyncStatus(_) => CitizenSdkResultKind::ChainSyncStatus,
            Self::BlockHeader(_) => CitizenSdkResultKind::BlockHeader,
            Self::BlockBody(_) => CitizenSdkResultKind::BlockBody,
            Self::BlockRange(_) => CitizenSdkResultKind::BlockRange,
            Self::PreparedTransaction(_) => CitizenSdkResultKind::PreparedTransaction,
            Self::TransactionExecution(_) => CitizenSdkResultKind::TransactionExecution,
        }
    }

    pub fn payload_len(&self) -> u64 {
        match self {
            Self::Empty
            | Self::Block(_)
            | Self::BlockRange(_)
            | Self::Hash(_)
            | Self::Execution(_)
            | Self::Watch(_)
            | Self::AccountBalance(_)
            | Self::AccountBalances(_)
            | Self::AccountNonce(_)
            | Self::WalletProfile(_)
            | Self::PreparedWallet(_)
            | Self::TransactionHistoryPage(_) => 0,
            Self::PreparedTransaction(_) => 0,
            Self::TransactionExecution(TransactionExecutionPayload::Completed(_)) => 0,
            Self::TransactionExecution(TransactionExecutionPayload::ExternalPending(pending)) => {
                (pending.external.session_id.len() + pending.external.transport_request.len())
                    as u64
            }
            Self::ChainSyncStatus(_) => 0,
            Self::WalletState(_) => 0,
            Self::SigningOutcome(SigningOutcomePayload::Completed(_))
            | Self::DefaultAccountChange(DefaultAccountChangePayload::Completed { .. }) => 0,
            Self::SigningOutcome(SigningOutcomePayload::ExternalPending(pending))
            | Self::DefaultAccountChange(DefaultAccountChangePayload::ExternalPending(pending)) => {
                (pending.session_id.len() + pending.transport_request.len()) as u64
            }
            #[cfg(feature = "chain")]
            Self::FeeSnapshot(_) => 0,
            Self::Storage(Some(bytes)) => bytes.len() as u64,
            Self::Storage(None) => 0,
            Self::StorageBatch(values) => values
                .iter()
                .filter_map(Option::as_ref)
                .map(Vec::len)
                .sum::<usize>() as u64,
            Self::RuntimeContext(context) => context.metadata().len() as u64,
            Self::BlockHeader(header) => header.digest().len() as u64,
            Self::BlockBody(body) => body.extrinsics().iter().map(Vec::len).sum::<usize>() as u64,
            Self::ExportedState(state) => state.database().len() as u64,
            Self::Signature(signature) => signature.to_wire().len() as u64,
            #[cfg(feature = "qr")]
            Self::QrReview(review) => review.json.len() as u64,
            #[cfg(feature = "qr")]
            Self::QrSigned(json) => json.len() as u64,
        }
    }
}

#[derive(Clone, Debug)]
pub struct OwnedResult {
    pub(crate) foreign: bool,
    pub owner: u64,
    pub code: CitizenSdkErrorCode,
    pub message: String,
    /// 仅存在失败的结果；成功的结果元数据保持布局兼容。 / Present only for failed results; successful result metadata stays layout-compatible.
    pub failure_stage: Option<CitizenSdkFailureStage>,
    pub payload: ResultPayload,
}

impl OwnedResult {
    pub fn success(owner: u64, payload: ResultPayload) -> Self {
        Self {
            owner,
            foreign: false,
            code: CitizenSdkErrorCode::Ok,
            message: String::new(),
            failure_stage: None,
            payload,
        }
    }

    pub fn failure(owner: u64, error: FfiError) -> Self {
        Self {
            owner,
            foreign: false,
            code: error.code,
            message: error.message,
            failure_stage: Some(error.stage),
            payload: ResultPayload::Empty,
        }
    }

    pub fn info(&self) -> CitizenSdkResultInfo {
        CitizenSdkResultInfo {
            error_code: self.code.as_i32(),
            kind: self.payload.kind() as u32,
            payload_len: self.payload.payload_len(),
            error_message_len: self.message.len() as u64,
            ..CitizenSdkResultInfo::default()
        }
    }
}

pub(crate) struct ResultHandleAllocator {
    next: AtomicU64,
}

impl ResultHandleAllocator {
    pub(crate) const fn new(next: u64) -> Self {
        Self {
            next: AtomicU64::new(next),
        }
    }

    fn reserve_handle(&self) -> FfiResult<CitizenSdkResultHandle> {
        next_nonzero(&self.next)
    }
}

enum ResultEntry {
    Reserved { owner: u64 },
    Ready(Box<OwnedResult>),
}

/// 请求受理之前预留的唯一结果句柄与注册表槽位。提交前丢弃此对象会移除不可达占位；单调句柄本身刻意永不复用。
/// A unique result handle and registry slot reserved before a request becomes
/// accepted. Dropping it before commit removes the unreachable placeholder;
/// the monotonic handle itself is deliberately never reused.
pub struct ResultReservation {
    handle: CitizenSdkResultHandle,
    owner: u64,
    committed: bool,
}

impl ResultReservation {
    pub fn commit(mut self, result: OwnedResult) -> FfiResult<CitizenSdkResultHandle> {
        if result.owner != self.owner {
            return Err(FfiError::internal(
                "result reservation owner does not match completion owner",
            ));
        }
        let mut registry = lock_results();
        let entry = registry
            .get_mut(&self.handle)
            .ok_or_else(|| FfiError::internal("reserved result slot is missing"))?;
        match entry {
            ResultEntry::Reserved { owner } if *owner == self.owner => {
                *entry = ResultEntry::Ready(Box::new(result));
            }
            ResultEntry::Reserved { .. } => {
                return Err(FfiError::internal(
                    "reserved result slot owner changed unexpectedly",
                ));
            }
            ResultEntry::Ready(_) => {
                return Err(FfiError::internal(
                    "reserved result slot was already committed",
                ));
            }
        }
        self.committed = true;
        Ok(self.handle)
    }
}

impl Drop for ResultReservation {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        let mut registry = lock_results();
        if matches!(
            registry.get(&self.handle),
            Some(ResultEntry::Reserved { owner }) if *owner == self.owner
        ) {
            registry.remove(&self.handle);
        }
    }
}

pub(crate) static RESULT_HANDLES: ResultHandleAllocator = ResultHandleAllocator::new(1);
static RESULTS: OnceLock<Mutex<HashMap<CitizenSdkResultHandle, ResultEntry>>> = OnceLock::new();

fn results() -> &'static Mutex<HashMap<CitizenSdkResultHandle, ResultEntry>> {
    RESULTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_results() -> MutexGuard<'static, HashMap<CitizenSdkResultHandle, ResultEntry>> {
    results()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn reserve_with(
    owner: u64,
    allocator: &ResultHandleAllocator,
) -> FfiResult<ResultReservation> {
    let handle = allocator.reserve_handle()?;
    let mut registry = lock_results();
    match registry.entry(handle) {
        Entry::Vacant(entry) => {
            entry.insert(ResultEntry::Reserved { owner });
        }
        Entry::Occupied(_) => {
            return Err(FfiError::internal(
                "monotonic result handle collided with an existing slot",
            ));
        }
    }
    Ok(ResultReservation {
        handle,
        owner,
        committed: false,
    })
}

pub fn reserve(owner: u64) -> FfiResult<ResultReservation> {
    reserve_with(owner, &RESULT_HANDLES)
}

pub fn insert(result: OwnedResult) -> FfiResult<CitizenSdkResultHandle> {
    reserve(result.owner)?.commit(result)
}

pub fn get(handle: CitizenSdkResultHandle) -> FfiResult<OwnedResult> {
    with_result(handle, |result| Ok(result.clone()))
}

/// 只在短锁内读结果，不克隆完整目录、不向锁外借出引用。 / Only read the results in the short lock, do not clone the complete directory, and do not lend references outside the lock.
pub(crate) fn with_result<T>(
    handle: CitizenSdkResultHandle,
    read: impl FnOnce(&OwnedResult) -> FfiResult<T>,
) -> FfiResult<T> {
    if handle == 0 {
        return Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "result handle 0 is invalid",
        ));
    }
    match lock_results().get(&handle) {
        Some(ResultEntry::Ready(result)) => read(result.as_ref()),
        _ => Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "result handle is unknown or already released",
        )),
    }
}

/// 批量余额按索引读取时不能克隆整批；此处只在 registry 短锁内借用公开事实。 / When the batch balance is read by index, the whole batch cannot be cloned; here only the public facts are borrowed in the registry short lock.
/// 私有闭包在本模块内同步执行，不调用宿主，也不把引用带出锁的生命周期。 / Run private closures synchronously within this module, without calling the host or allowing references to outlive the lock.
fn with_account_balances<T>(
    handle: CitizenSdkResultHandle,
    read: impl FnOnce(&[FinalizedAccountBalance]) -> FfiResult<T>,
) -> FfiResult<T> {
    let registry = lock_results();
    let Some(ResultEntry::Ready(result)) = registry.get(&handle) else {
        return Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "result handle is unknown, reserved, or already released",
        ));
    };
    let ResultPayload::AccountBalances(balances) = &result.payload else {
        return Err(crate::abi::wrong_result("account balances"));
    };
    read(balances)
}

pub fn account_balance_count(handle: CitizenSdkResultHandle) -> FfiResult<u32> {
    with_account_balances(handle, |balances| {
        u32::try_from(balances.len())
            .map_err(|_| FfiError::internal("account balance result count overflowed"))
    })
}

pub fn account_balance_at(
    handle: CitizenSdkResultHandle,
    index: u32,
) -> FfiResult<FinalizedAccountBalance> {
    with_account_balances(handle, |balances| {
        let index = usize::try_from(index)
            .map_err(|_| FfiError::invalid("account balance index is too large"))?;
        balances
            .get(index)
            .copied()
            .ok_or_else(|| FfiError::invalid("account balance index is out of bounds"))
    })
}

pub fn release(handle: CitizenSdkResultHandle) -> FfiResult<OwnedResult> {
    if handle == 0 {
        return Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "result handle 0 is invalid",
        ));
    }
    let mut registry = lock_results();
    if !matches!(registry.get(&handle), Some(ResultEntry::Ready(_))) {
        return Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "result handle is unknown, reserved, or already released",
        ));
    }
    match registry.remove(&handle) {
        Some(ResultEntry::Ready(result)) => Ok(*result),
        Some(ResultEntry::Reserved { .. }) | None => Err(FfiError::new(
            CitizenSdkErrorCode::InvalidHandle,
            "result handle is unknown, reserved, or already released",
        )),
    }
}

// 结果归属仍只有既有registry一份；查询owner不复制可能很大的业务载荷。 / As a result, there is still only one existing registry; the query owner does not copy the business load that may be large.
pub(crate) fn owner(handle: u64) -> Option<u64> {
    match lock_results().get(&handle) {
        Some(ResultEntry::Ready(value)) => Some(value.owner),
        _ => None,
    }
}
pub(crate) fn mark_foreign(handle: u64) {
    if let Some(ResultEntry::Ready(result)) = lock_results().get_mut(&handle) {
        result.foreign = true;
    }
}
pub(crate) fn reclaim_foreign(owner: u64) -> usize {
    let mut registry = lock_results();
    let mut count = 0;
    registry.retain(|_, entry| {
        let remove = matches!(entry,ResultEntry::Ready(value)if value.owner==owner&&value.foreign);
        if remove {
            count += 1;
        }
        !remove
    });
    count
}
fn next_nonzero(counter: &AtomicU64) -> FfiResult<u64> {
    counter
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1).filter(|next| *next != 0)
        })
        .map_err(|_| FfiError::internal("monotonic handle space is exhausted"))
}

#[cfg(test)]
mod tests {
// 验证结果句柄单次释放、永久耗尽和未完成预留回收。 / Verification result handle single release, permanent exhaustion and incomplete reserved recovery.

use std::sync::atomic::Ordering;

use super::get;
use super::insert;
use super::release;
use super::reserve_with;
use super::OwnedResult;
use super::ResultHandleAllocator;
use super::ResultPayload;

#[test]
fn release_is_exactly_once_and_handles_are_not_reused() {
    let first = insert(OwnedResult::success(1, ResultPayload::Empty))
        .unwrap_or_else(|error| panic!("insert failed: {error:?}"));
    let second = insert(OwnedResult::success(1, ResultPayload::Empty))
        .unwrap_or_else(|error| panic!("insert failed: {error:?}"));
    assert_ne!(first, second);
    assert!(get(first).is_ok());
    assert!(release(first).is_ok());
    assert!(release(first).is_err());
    assert!(release(second).is_ok());
}

#[test]
fn exhaustion_is_reported_before_a_result_slot_is_reserved() {
    let allocator = ResultHandleAllocator::new(u64::MAX);
    for _ in 0..2 {
        let error = reserve_with(77, &allocator)
            .err()
            .unwrap_or_else(|| panic!("exhausted result handle must fail"));
        assert_eq!(error.code, crate::abi::value::CitizenSdkErrorCode::Internal);
        assert_eq!(allocator.next.load(Ordering::SeqCst), u64::MAX);
    }
}

#[test]
fn dropped_reservation_removes_placeholder_without_reusing_handle() {
    let allocator = ResultHandleAllocator::new(u64::MAX - 1);
    let reservation = reserve_with(88, &allocator)
        .unwrap_or_else(|error| panic!("last reservation failed: {error:?}"));
    let handle = reservation.handle;
    assert!(get(handle).is_err());
    drop(reservation);
    assert!(get(handle).is_err());
    assert_eq!(allocator.next.load(Ordering::SeqCst), u64::MAX);
    assert!(reserve_with(88, &allocator).is_err());
}

}
use std::sync::Arc;
use crate::abi::value::CitizenSdkHandle;
use crate::runtime::Runtime;

static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);
static INSTANCES: OnceLock<Mutex<HashMap<CitizenSdkHandle, Arc<Runtime>>>> = OnceLock::new();

fn instances() -> &'static Mutex<HashMap<CitizenSdkHandle, Arc<Runtime>>> {
    INSTANCES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn reserve_instance() -> FfiResult<CitizenSdkHandle> {
    NEXT_INSTANCE
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1).filter(|next| *next != 0)
        })
        .map_err(|_| FfiError::internal("instance handle space is exhausted"))
}

pub fn insert_instance(runtime: Arc<Runtime>) -> FfiResult<()> {
    let mut registry = instances()
        .lock()
        .map_err(|_| FfiError::internal("instance registry is poisoned"))?;
    if registry.insert(runtime.handle(), runtime).is_some() {
        return Err(FfiError::internal("instance handle collision"));
    }
    Ok(())
}

pub fn get_instance(handle: CitizenSdkHandle) -> FfiResult<Arc<Runtime>> {
    if handle == 0 {
        return Err(invalid_handle());
    }
    instances()
        .lock()
        .map_err(|_| FfiError::internal("instance registry is poisoned"))?
        .get(&handle)
        .cloned()
        .ok_or_else(invalid_handle)
}

pub fn remove_instance(handle: CitizenSdkHandle, expected: &Arc<Runtime>) -> FfiResult<()> {
    let mut registry = instances()
        .lock()
        .map_err(|_| FfiError::internal("instance registry is poisoned"))?;
    let Some(current) = registry.get(&handle) else {
        return Err(invalid_handle());
    };
    if !Arc::ptr_eq(current, expected) {
        return Err(invalid_handle());
    }
    registry.remove(&handle);
    Ok(())
}

fn invalid_handle() -> FfiError {
    FfiError::new(
        CitizenSdkErrorCode::InvalidHandle,
        "CitizenSDK instance handle is invalid",
    )
}
