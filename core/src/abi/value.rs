//! 定义唯一C ABI布局、固定值、回调签名及值校验。 / Define the unique C ABI layout, fixed value, callback signature and value check.

use std::ffi::c_void;

pub const CITIZENSDK_ABI_VERSION: u32 = 4;
pub const CITIZENSDK_CAPABILITY_COUNT: usize = 10;

pub type CitizenSdkHandle = u64;
pub type CitizenSdkRequestId = u64;
pub type CitizenSdkResultHandle = u64;
/// SDK拥有的一次性钱包创建会话。 删除注册表项 下降[`crate::wallet::PreparedWalletCreation`]并将其归零 助记符/密码缓冲区；它故意不是ID的实例/结果。
/// SDK-owned, single-use wallet-creation session. Dropping the registry entry
/// drops [`crate::wallet::PreparedWalletCreation`] and zeroizes its
/// mnemonic/password buffers; it is deliberately not an instance/result ID.
pub type CitizenSdkPreparedWalletHandle = u64;
/// 实例拥有的不透明交易准备；它从来不是序列化的恢复令牌。 / Instance-owned opaque transaction preparation; it is never a serialized recovery token.
pub type CitizenSdkPreparedTransactionHandle = u64;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CitizenSdkTransactionExecutionId {
    pub bytes: [u8; 16],
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkErrorCode {
    Ok = 0,
    InvalidArgument = 1,
    InvalidHandle = 2,
    InvalidState = 3,
    Unsupported = 4,
    Unavailable = 5,
    NotReady = 6,
    NotFound = 7,
    Conflict = 8,
    Integrity = 9,
    AuthenticationCancelled = 10,
    AuthenticationRequired = 11,
    KeyInvalidated = 12,
    PermissionDenied = 13,
    Storage = 14,
    Network = 15,
    Decode = 16,
    Timeout = 17,
    Busy = 18,
    QueueFull = 19,
    Internal = 20,
    Panic = 21,
    Cancelled = 22,
}

impl CitizenSdkErrorCode {
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// SDK操作失败的产品独立阶段。 现有的错误代码值和结果结构布局保持不变。
/// Product-independent phase in which an SDK operation failed.
/// Existing error-code values and result-structure layouts remain unchanged.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkFailureStage {
    Admission = 1,
    Validation = 2,
    Authentication = 3,
    Persistence = 4,
    Provider = 5,
    Verification = 6,
    Cancellation = 7,
    Teardown = 8,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkLifecycle {
    Created = 1,
    ImportingState = 2,
    Starting = 3,
    Running = 4,
    StartFailed = 5,
    Stopped = 6,
    Disposed = 7,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkFinality {
    Best = 1,
    Finalized = 2,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkCapabilityName {
    ChainRead = 1,
    TransactionBuild = 2,
    TransactionSubmit = 3,
    TransactionVerify = 4,
    WalletProfile = 5,
    LocalSigning = 6,
    HardwareVault = 7,
    UserAuthentication = 8,
    History = 9,
    BackgroundSync = 10,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkCapabilityReason {
    None = 0,
    BuildUnsupported = 1,
    DeviceUnavailable = 2,
    HostDisabled = 3,
    EngineNotRunning = 4,
    DependencyNotReady = 5,
    UserAuthenticationRequired = 6,
    VaultLocked = 7,
    ChainStarting = 8,
    ChainUnsynced = 9,
    StorageUnavailable = 10,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkEventType {
    RequestCompleted = 1,
    WatchUpdate = 2,
    CapabilitiesChanged = 3,
    LifecycleChanged = 4,
    /// 无 payload 的历史失效通知，接收者通过已有历史 API 读取最新状态。 / There is no historical invalidation notification of payload, and the recipient reads the latest status through the existing historical API.
    HistoryChanged = 5,
    /// provider 已验证的 finalized block 变化；result 是一个 BlockRef。 / The finalized block change verified by the provider; the result is a BlockRef.
    FinalizedBlockChanged = 6,
    /// 钱包可能变更后的无payload失效通知；宿主回读同实例目录，不推断操作成功。 / Payload-free invalidation notification after a possible wallet change; the host rereads the same-instance directory without inferring operation success.
    WalletChanged = 7,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkResultKind {
    Empty = 0,
    BlockRef = 1,
    StorageValue = 2,
    StorageBatch = 3,
    RuntimeContext = 4,
    ExtrinsicHash = 5,
    ExecutionConclusion = 6,
    WatchEvent = 7,
    ExportedState = 8,
    AccountBalance = 9,
    AccountNonce = 10,
    FeeSnapshot = 11,
    WalletProfile = 12,
    /// 原ABI数值保持不变且不复用；现行Core不再产生此种结果。 / The original ABI value remains unchanged and is not reused; the current Core no longer produces such results.
    WalletAccounts = 13,
    Signature = 14,
    PreparedWallet = 15,
    /// 数字16在移除特定产品后永久未使用 钱包转账结果。
    /// Numeric 16 is permanently unused after removal of the product-specific
    /// wallet-transfer result.
    TransactionHistoryPage = 17,
    AccountBalances = 18,
    QrReview = 19,
    QrSigned = 20,
    WalletState = 21,
    SigningOutcome = 22,
    DefaultAccountChange = 23,
    ChainSyncStatus = 24,
    BlockHeader = 25,
    BlockBody = 26,
    PreparedTransaction = 27,
    TransactionExecution = 28,
    BlockRange = 29,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkTransactionExecutionStatus {
    ExternalPending = 1,
    FinalizedSuccess = 2,
    FinalizedFailed = 3,
    PoolRejected = 4,
}

/// 由一个签名意图选择的独立于产品的字节变换。 / Product-independent byte transform selected by one signing intent.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkSigningTransform {
    Raw = 1,
    SubstrateSigningPayload = 2,
    Blake2Domain = 3,
}

/// 可选的外部签名人运输。 无需定义应用程序即可添加额外的传输 动作语义；QR_V1的`action`仍然是一个不透明的呼叫者拥有的u16值。
/// Optional external signer transport. Additional transports can be added without defining app
/// action semantics; QR_V1's `action` remains an opaque caller-owned u16 value.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkExternalSignerTransport {
    None = 0,
    QrV1 = 1,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkSigningOutcomeStatus {
    Completed = 1,
    ExternalPending = 2,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkWalletWordCount {
    Words12 = 12,
    Words18 = 18,
    Words24 = 24,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkWalletOrigin {
    Created = 1,
    Imported = 2,
}

/// 账户签名由本机热钱包完成，或交给独立冷钱包二维码流程完成。 / The account signature is completed by the local hot wallet, or handed over to the independent cold wallet QR code process.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkWalletSignMode {
    Hot = 1,
    Cold = 2,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkTransactionHistoryStatus {
    Pending = 1,
    InBlock = 2,
    PoolRejected = 3,
    FinalizedSuccess = 4,
    FinalizedFailed = 5,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkWatchStatus {
    Ready = 1,
    Broadcast = 2,
    Future = 3,
    InBlock = 4,
    Finalized = 5,
    Retracted = 6,
    FinalityTimeout = 7,
    Dropped = 8,
    Invalid = 9,
    Usurped = 10,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkExecutionStatus {
    Success = 1,
    Failed = 2,
    Unverified = 3,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CitizenSdkBytesView {
    pub data: *const u8,
    pub len: u64,
}

/// 一个未签名的128位CitizenChain数量的便携式C表示。 它的数值是`high * 2^64 + low`；它不是主机端字节文本。
/// Portable C representation of one unsigned 128-bit CitizenChain amount.
/// Its numeric value is `high * 2^64 + low`; it is not host-endian byte text.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CitizenSdkU128 {
    pub low: u64,
    pub high: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct CitizenSdkAccountId {
    pub bytes: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CitizenSdkCreateOptions {
    pub struct_size: u32,
    pub abi_version: u32,
    pub country_code: CitizenSdkBytesView,
    pub network_config: CitizenSdkBytesView,
    pub system_name: CitizenSdkBytesView,
    pub system_version: CitizenSdkBytesView,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkBlockRef {
    pub struct_size: u32,
    pub abi_version: u32,
    pub hash: [u8; 32],
    pub number: u64,
    pub finality: u32,
    pub reserved: u32,
}

impl Default for CitizenSdkBlockRef {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            hash: [0; 32],
            number: 0,
            finality: 0,
            reserved: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CitizenSdkCapabilityStatus {
    pub name: u32,
    pub reason: u32,
    pub supported: u8,
    pub available: u8,
    pub enabled: u8,
    pub ready: u8,
    pub reserved: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkCapabilitySnapshot {
    pub struct_size: u32,
    pub abi_version: u32,
    pub revision: u64,
    pub count: u32,
    pub reserved: u32,
    pub statuses: [CitizenSdkCapabilityStatus; CITIZENSDK_CAPABILITY_COUNT],
}

impl Default for CitizenSdkCapabilitySnapshot {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            revision: 0,
            count: CITIZENSDK_CAPABILITY_COUNT as u32,
            reserved: 0,
            statuses: [CitizenSdkCapabilityStatus::default(); CITIZENSDK_CAPABILITY_COUNT],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkEvent {
    pub struct_size: u32,
    pub abi_version: u32,
    pub event_type: u32,
    pub reserved: u32,
    pub sequence: u64,
    pub request_id: CitizenSdkRequestId,
    pub result: CitizenSdkResultHandle,
    pub capability_revision: u64,
}

pub type CitizenSdkEventCallback =
    Option<unsafe extern "C" fn(context: *mut c_void, event: *const CitizenSdkEvent)>;

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkResultInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub error_code: i32,
    pub kind: u32,
    pub payload_len: u64,
    pub error_message_len: u64,
}

impl Default for CitizenSdkResultInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            error_code: CitizenSdkErrorCode::Ok.as_i32(),
            kind: CitizenSdkResultKind::Empty as u32,
            payload_len: 0,
            error_message_len: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkRuntimeContextInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub block: CitizenSdkBlockRef,
    pub spec_version: u32,
    pub transaction_version: u32,
    pub metadata_len: u64,
}

/// 一个相干的光节点状态快照。 `is_usable`由提供商拥有，不得 由平台绑定或产品应用程序重新计算。
/// One coherent light-node status snapshot. `is_usable` is provider-owned and must not be
/// recomputed by a platform binding or product application.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkChainSyncStatusInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub peer_count: u64,
    pub is_syncing: u8,
    pub is_usable: u8,
    pub reserved: [u8; 6],
    pub best: CitizenSdkBlockRef,
    pub finalized: CitizenSdkBlockRef,
}

impl Default for CitizenSdkChainSyncStatusInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            peer_count: 0,
            is_syncing: 0,
            is_usable: 0,
            reserved: [0; 6],
            best: CitizenSdkBlockRef::default(),
            finalized: CitizenSdkBlockRef::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkBlockHeaderInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub block: CitizenSdkBlockRef,
    pub parent_hash: [u8; 32],
    pub state_root: [u8; 32],
    pub extrinsics_root: [u8; 32],
    pub digest_len: u64,
}

impl Default for CitizenSdkBlockHeaderInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            block: CitizenSdkBlockRef::default(),
            parent_hash: [0; 32],
            state_root: [0; 32],
            extrinsics_root: [0; 32],
            digest_len: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkBlockBodyInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub block: CitizenSdkBlockRef,
    pub extrinsic_count: u32,
    pub reserved: u32,
    pub total_bytes: u64,
}

impl Default for CitizenSdkBlockBodyInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            block: CitizenSdkBlockRef::default(),
            extrinsic_count: 0,
            reserved: 0,
            total_bytes: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWatchEventInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub status: u32,
    pub peer_count: u32,
    pub has_block: u8,
    pub has_replacement_hash: u8,
    pub reserved: [u8; 6],
    pub block: CitizenSdkBlockRef,
    pub replacement_hash: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkExecutionInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub status: u32,
    pub reason_or_dispatch_variant: u32,
    pub has_block: u8,
    pub has_extrinsic_index: u8,
    pub has_module: u8,
    pub reserved: [u8; 5],
    pub block: CitizenSdkBlockRef,
    pub extrinsic_index: u32,
    pub pallet_index: u8,
    pub error_index: u8,
    pub reserved_tail: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkExportedStateInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub format_version: u32,
    pub reserved: u32,
    pub finalized: CitizenSdkBlockRef,
    pub database_len: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkAccountBalanceInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub block: CitizenSdkBlockRef,
    pub account_id: CitizenSdkAccountId,
    pub free_fen: CitizenSdkU128,
    pub reserved_fen: CitizenSdkU128,
    pub total_fen: CitizenSdkU128,
}

impl Default for CitizenSdkAccountBalanceInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            block: CitizenSdkBlockRef::default(),
            account_id: CitizenSdkAccountId::default(),
            free_fen: CitizenSdkU128::default(),
            reserved_fen: CitizenSdkU128::default(),
            total_fen: CitizenSdkU128::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkAccountNonceInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub best_block: CitizenSdkBlockRef,
    pub account_id: CitizenSdkAccountId,
    pub nonce: u64,
}

impl Default for CitizenSdkAccountNonceInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            best_block: CitizenSdkBlockRef::default(),
            account_id: CitizenSdkAccountId::default(),
            nonce: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(non_snake_case)]
pub struct CitizenSdkFeeSnapshotInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub best_block: CitizenSdkBlockRef,
    pub fee_rate_parts: u32,
    pub reserved: u32,
    pub minimum_fee_fen: CitizenSdkU128,
    pub existential_deposit_fen: CitizenSdkU128,
    pub FLAT_FEE: CitizenSdkU128,
}

impl Default for CitizenSdkFeeSnapshotInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            best_block: CitizenSdkBlockRef::default(),
            fee_rate_parts: 0,
            reserved: 0,
            minimum_fee_fen: CitizenSdkU128::default(),
            existential_deposit_fen: CitizenSdkU128::default(),
            FLAT_FEE: CitizenSdkU128::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWalletProfileInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub present: u32,
    pub origin: u32,
    pub wallet_index: u32,
    pub account_count: u32,
    pub created_at_millis: u64,
    pub master_account_id: CitizenSdkAccountId,
    pub active_account_id: CitizenSdkAccountId,
}

impl Default for CitizenSdkWalletProfileInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            present: 0,
            origin: 0,
            wallet_index: 0,
            account_count: 0,
            created_at_millis: 0,
            master_account_id: CitizenSdkAccountId::default(),
            active_account_id: CitizenSdkAccountId::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWalletAccountInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub index: u32,
    pub is_active: u32,
    pub account_id: CitizenSdkAccountId,
    pub created_at_millis: u64,
    pub cc58_address_len: u64,
    pub name_len: u64,
}

impl Default for CitizenSdkWalletAccountInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            index: 0,
            is_active: 0,
            account_id: CitizenSdkAccountId::default(),
            created_at_millis: 0,
            cc58_address_len: 0,
            name_len: 0,
        }
    }
}

/// 无UI输入校验的固定事实；未知词位置为零起始，其它原因用u32::MAX。 / There is no fixed fact of UI input verification; the position of the unknown word starts from zero, and u32::MAX is used for other reasons.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWalletInputValidationV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub reason: u32,
    pub position: u32,
}

impl Default for CitizenSdkWalletInputValidationV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            reason: 6,
            position: u32::MAX,
        }
    }
}

/// 统一热／冷钱包目录的固定部分；第一项（若存在）是只读默认账户。 / The fixed part of the unified hot/cold wallet catalog; the first item (if any) is a read-only default account.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWalletStateInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub revision: u64,
    pub account_count: u32,
    pub has_default_account: u32,
    pub default_account_id: CitizenSdkAccountId,
    pub removed_account_count: u32,
}

impl Default for CitizenSdkWalletStateInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            revision: 0,
            account_count: 0,
            has_default_account: 0,
            default_account_id: CitizenSdkAccountId::default(),
            removed_account_count: 0,
        }
    }
}

/// 同次快照中的异常记录事实；不是可签名账户，不暴露秘密引用或代际。 / The abnormal record facts in the same snapshot; it is not a signable account and does not reveal secret references or intergenerations.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWalletDiagnosticInfoV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub wallet_index: u32,
    pub diagnostic_reason: u32,
    pub has_cc58_address: u32,
    pub sign_mode: u32,
    pub account_id: CitizenSdkAccountId,
    pub wallet_name_len: u64,
    pub cc58_address_len: u64,
    pub cleanup_account_count: u32,
    pub delete_wallet_wide_key: u32,
}

impl Default for CitizenSdkWalletDiagnosticInfoV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            wallet_index: 0,
            diagnostic_reason: 0,
            has_cc58_address: 0,
            sign_mode: 0,
            account_id: CitizenSdkAccountId::default(),
            wallet_name_len: 0,
            cc58_address_len: 0,
            cleanup_account_count: 0,
            delete_wallet_wide_key: 0,
        }
    }
}

/// 统一目录中的一个公开账户。冷账户没有派生 index，使用 `has_account_index=0`。 / A public account in the unified catalog. The cold account does not derive index, and uses `has_account_index=0`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkWalletStateAccountInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub sign_mode: u32,
    pub wallet_index: u32,
    pub has_account_index: u32,
    pub account_index: u32,
    pub is_default: u32,
    pub reserved: u32,
    pub account_id: CitizenSdkAccountId,
    pub created_at_millis: u64,
    pub cc58_address_len: u64,
    pub name_len: u64,
}

/// 通用签名结果的固定部分，变长字节由专用结果接口原子复制。 / The fixed part of the general signature result, the variable-length byte is copied by the atom of the special result interface.
/// 完成结果不带会话或请求文本；签名信封为 sr64 字节或 PQ5261 字节。 / The completion result does not have a session or request text; the signature envelope is sr64 bytes or PQ5261 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkSigningOutcomeInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub status: u32,
    pub transport: u32,
    pub account_id: CitizenSdkAccountId,
    pub payload_hash: [u8; 32],
    pub expires_at: u64,
    pub signature_len: u64,
    pub session_id_len: u64,
    pub transport_request_len: u64,
}

impl Default for CitizenSdkSigningOutcomeInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            status: 0,
            transport: 0,
            account_id: CitizenSdkAccountId::default(),
            payload_hash: [0; 32],
            expires_at: 0,
            signature_len: 0,
            session_id_len: 0,
            transport_request_len: 0,
        }
    }
}

/// 默认账户变更结果。完成结果只暴露已提交的 revision，调用方刷新普通 WalletState 投影即可。待处理结果携带一个外部请求，绝不暴露原始 setter 或未经验证的授权令牌。
/// Default-account mutation result. A completed result exposes only the committed revision;
/// callers refresh the normal WalletState projection. A pending result carries one external
/// request and never exposes a raw setter or an unverified authorization token.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkDefaultAccountChangeInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub status: u32,
    pub transport: u32,
    pub current_default_account_id: CitizenSdkAccountId,
    pub payload_hash: [u8; 32],
    pub expires_at: u64,
    pub committed_revision: u64,
    pub session_id_len: u64,
    pub transport_request_len: u64,
}

impl Default for CitizenSdkDefaultAccountChangeInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            status: 0,
            transport: 0,
            current_default_account_id: CitizenSdkAccountId::default(),
            payload_hash: [0; 32],
            expires_at: 0,
            committed_revision: 0,
            session_id_len: 0,
            transport_request_len: 0,
        }
    }
}

impl Default for CitizenSdkWalletStateAccountInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            sign_mode: 0,
            wallet_index: 0,
            has_account_index: 0,
            account_index: 0,
            is_default: 0,
            reserved: 0,
            account_id: CitizenSdkAccountId::default(),
            created_at_millis: 0,
            cc58_address_len: 0,
            name_len: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkPreparedWalletInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub prepared_wallet: CitizenSdkPreparedWalletHandle,
}

impl Default for CitizenSdkPreparedWalletInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            prepared_wallet: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkPreparedTransactionInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub prepared_transaction: CitizenSdkPreparedTransactionHandle,
    pub preparation_id: [u8; 16],
    pub source_account_id: CitizenSdkAccountId,
    pub call_data_hash: [u8; 32],
    pub best_block: CitizenSdkBlockRef,
    pub runtime_spec_number: u32,
    pub transaction_format_number: u32,
    pub nonce: u64,
}

/// 外部QR_V1请求或一个经过准确验证的终端的安全投影。 / Safe projection of either an external QR_V1 request or one accurately verified terminal.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkTransactionExecutionInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub status: u32,
    pub transport: u32,
    pub execution_id: [u8; 16],
    pub source_account_id: CitizenSdkAccountId,
    pub call_data_hash: [u8; 32],
    pub transaction_hash: [u8; 32],
    pub expires_at: u64,
    pub has_block: u32,
    pub has_extrinsic_index: u32,
    pub has_dispatch_failure: u32,
    pub has_module_failure: u32,
    pub has_replacement_hash: u32,
    pub dispatch_variant: u32,
    pub pallet_index: u32,
    pub error_index: u32,
    pub block: CitizenSdkBlockRef,
    pub extrinsic_index: u32,
    pub replacement_hash: [u8; 32],
    pub session_id_len: u64,
    pub transport_request_len: u64,
    pub pool_rejection_reason_len: u64,
}

impl Default for CitizenSdkTransactionExecutionInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            status: 0,
            transport: 0,
            execution_id: [0; 16],
            source_account_id: CitizenSdkAccountId::default(),
            call_data_hash: [0; 32],
            transaction_hash: [0; 32],
            expires_at: 0,
            has_block: 0,
            has_extrinsic_index: 0,
            has_dispatch_failure: 0,
            has_module_failure: 0,
            has_replacement_hash: 0,
            dispatch_variant: 0,
            pallet_index: 0,
            error_index: 0,
            block: CitizenSdkBlockRef::default(),
            extrinsic_index: 0,
            replacement_hash: [0; 32],
            session_id_len: 0,
            transport_request_len: 0,
            pool_rejection_reason_len: 0,
        }
    }
}

impl Default for CitizenSdkPreparedTransactionInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            prepared_transaction: 0,
            preparation_id: [0; 16],
            source_account_id: CitizenSdkAccountId::default(),
            call_data_hash: [0; 32],
            best_block: CitizenSdkBlockRef::default(),
            runtime_spec_number: 0,
            transaction_format_number: 0,
            nonce: 0,
        }
    }
}

/// SDK提交的通用事务的一个确定性页面的标题。 / Header for one deterministic page of SDK-submitted generic transactions.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkTransactionHistoryPageInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub revision: u64,
    pub record_count: u32,
    pub has_next_before_execution_id: u32,
    pub next_before_execution_id: CitizenSdkTransactionExecutionId,
}

impl Default for CitizenSdkTransactionHistoryPageInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            revision: 0,
            record_count: 0,
            has_next_before_execution_id: 0,
            next_before_execution_id: CitizenSdkTransactionExecutionId { bytes: [0; 16] },
        }
    }
}

/// 一个持久的通用交易执行的安全白名单投影。 不透明的调用字节，有符号的外在字节，nonce和签名材料从不 穿越公共ABI。
/// Safe whitelist projection of one durable generic transaction execution.
/// Opaque call bytes, signed extrinsic bytes, nonce and signer material never
/// cross the public ABI.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkTransactionHistoryRecordInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub execution_id: CitizenSdkTransactionExecutionId,
    pub source_account_id: CitizenSdkAccountId,
    pub call_data_hash: [u8; 32],
    pub transaction_hash: [u8; 32],
    pub status: u32,
    pub has_block: u32,
    pub block: CitizenSdkBlockRef,
    pub has_execution: u32,
    pub has_replacement_hash: u32,
    pub execution: CitizenSdkExecutionInfo,
    pub replacement_hash: [u8; 32],
    pub created_at_millis: u64,
    pub updated_at_millis: u64,
    pub pool_rejection_reason_len: u64,
}

impl Default for CitizenSdkTransactionHistoryRecordInfo {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            execution_id: CitizenSdkTransactionExecutionId { bytes: [0; 16] },
            source_account_id: CitizenSdkAccountId::default(),
            call_data_hash: [0; 32],
            transaction_hash: [0; 32],
            status: 0,
            has_block: 0,
            block: CitizenSdkBlockRef::default(),
            has_execution: 0,
            has_replacement_hash: 0,
            execution: CitizenSdkExecutionInfo {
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
            },
            replacement_hash: [0; 32],
            created_at_millis: 0,
            updated_at_millis: 0,
            pool_rejection_reason_len: 0,
        }
    }
}

#[cfg(not(target_pointer_width = "64"))]
compile_error!("CitizenSDK host provider ABI v1 requires a 64-bit target");


pub const CITIZENSDK_HOST_DEK_BYTES: u64 = 32;


/// 可变的Rust拥有的输出内存。 这仅适用于库DEK拆包； 它从来不是一个通用输出缓冲区，调用时正好是32字节。
/// Mutable Rust-owned output memory.  This exists only for vault DEK unwrap;
/// it is never a general output buffer and is exactly 32 bytes at invocation.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CitizenSdkMutableBytesView {
    pub data: *mut u8,
    pub len: u64,
}


#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkHostVaultAvailability {
    Available = 1,
    NoStrongUserAuthentication = 2,
    Unsupported = 3,
    Unavailable = 4,
}


#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CitizenSdkHostBytesKind {
    WrappedDek = 1,
}


#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CitizenSdkHostId128 {
    pub bytes: [u8; 16],
}


/// 一个按代际限定的宿主 KEK 的物理身份。 / Physical identity of one generation-scoped host KEK.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkHostWalletKeyRefV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub wallet_index: u32,
    pub reserved: u32,
    pub generation: CitizenSdkHostId128,
}


impl Default for CitizenSdkHostWalletKeyRefV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            wallet_index: 0,
            reserved: 0,
            generation: CitizenSdkHostId128::default(),
        }
    }
}


/// 类型负载和CAS操作的结果。 `record`是完全不透明的 主机编解码器包络，绝不仅仅是其有效负载。 在错误或`present == 0`上， 它一定是`{NULL, 0}`。 RuntimeCache操作的修订版为零。
/// Result for typed loads and CAS operations.  `record` is a complete opaque
/// host-codec envelope, never merely its payload.  On error or `present == 0`,
/// it must be `{NULL, 0}`.  The revision is zero for RuntimeCache operations.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkHostStatusResultV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub host_operation_id: u64,
    pub error_code: i32,
    pub reserved: u32,
}


impl Default for CitizenSdkHostStatusResultV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            host_operation_id: 0,
            error_code: CitizenSdkErrorCode::Ok.as_i32(),
            reserved: 0,
        }
    }
}


#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkHostBoolResultV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub host_operation_id: u64,
    pub error_code: i32,
    pub value: u8,
    pub reserved: [u8; 7],
}


impl Default for CitizenSdkHostBoolResultV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            host_operation_id: 0,
            error_code: CitizenSdkErrorCode::Ok.as_i32(),
            value: 0,
            reserved: [0; 7],
        }
    }
}


#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CitizenSdkHostVaultAvailabilityResultV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub host_operation_id: u64,
    pub error_code: i32,
    pub availability: u32,
}


impl Default for CitizenSdkHostVaultAvailabilityResultV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            host_operation_id: 0,
            error_code: CitizenSdkErrorCode::Ok.as_i32(),
            availability: CitizenSdkHostVaultAvailability::Unavailable as u32,
        }
    }
}


/// 仅用于已封装 DEK 的字节结果，不包含秘密明文。解封后的字节直接写入 SDK 拥有的 Rust 可变内存，绝不通过完成结果的字节视图传输。
/// Byte result used only for a wrapped DEK, which is not secret plaintext.
/// Unwrapped bytes are written directly to SDK-owned mutable Rust memory and
/// therefore never travel through a completion byte view.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CitizenSdkHostBytesResultV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub host_operation_id: u64,
    pub error_code: i32,
    pub kind: u32,
    pub bytes: CitizenSdkBytesView,
}


impl Default for CitizenSdkHostBytesResultV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            host_operation_id: 0,
            error_code: CitizenSdkErrorCode::Ok.as_i32(),
            kind: 0,
            bytes: empty_bytes_view(),
        }
    }
}


pub type CitizenSdkHostStatusCompletionV1 = Option<
    unsafe extern "C" fn(sdk_context: *mut c_void, result: *const CitizenSdkHostStatusResultV1),
>;

pub type CitizenSdkHostBoolCompletionV1 = Option<
    unsafe extern "C" fn(sdk_context: *mut c_void, result: *const CitizenSdkHostBoolResultV1),
>;

pub type CitizenSdkHostVaultAvailabilityCompletionV1 = Option<
    unsafe extern "C" fn(
        sdk_context: *mut c_void,
        result: *const CitizenSdkHostVaultAvailabilityResultV1,
    ),
>;

pub type CitizenSdkHostBytesCompletionV1 = Option<
    unsafe extern "C" fn(sdk_context: *mut c_void, result: *const CitizenSdkHostBytesResultV1),
>;


pub type CitizenSdkHostVaultHasAnyWalletKeyV1 = Option<
    unsafe extern "C" fn(*mut c_void, u64, u32, *mut c_void, CitizenSdkHostBoolCompletionV1) -> i32,
>;

pub type CitizenSdkHostVaultAvailabilityV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostVaultAvailabilityCompletionV1,
    ) -> i32,
>;

/// 创建时必须原子拒绝已退役代际，并将持久 KEK 同时绑定到钱包索引和代际。provisioning 在退役后不能重新创建 KEK，即使进程重启也不允许。
/// Creation must atomically reject a retired generation and bind the durable
/// KEK to both wallet index and generation.  A provisioning operation cannot
/// recreate a KEK after retirement, including after process restart.
pub type CitizenSdkHostVaultEnsureWalletKekV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        wallet_key: CitizenSdkHostWalletKeyRefV1,
        provisioning_operation_id: CitizenSdkHostId128,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostStatusCompletionV1,
    ) -> i32,
>;

pub type CitizenSdkHostVaultHasWalletKekV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        wallet_key: CitizenSdkHostWalletKeyRefV1,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostBoolCompletionV1,
    ) -> i32,
>;

/// 此输入只传递随机的 32 字节 DEK。其由 Rust 拥有、释放时清零的内存在首次完成或同步拒绝前保持可读；异步宿主应使用这个稳定原生指针，并在完成回调返回前停止读取。宿主用准确代际的 KEK 封装它，绝不会看到子秘密明文。
/// Only a random 32-byte DEK crosses this input. Its Rust-owned, zeroizing
/// allocation remains readable until the first completion or synchronous
/// rejection; an asynchronous host should use that stable native pointer and
/// must stop reading it before completion returns. The host wraps it under the
/// exact generation KEK and never sees child-secret plaintext.
pub type CitizenSdkHostVaultWrapDekV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        wallet_key: CitizenSdkHostWalletKeyRefV1,
        provisioning_operation_id: CitizenSdkHostId128,
        plaintext_dek: CitizenSdkBytesView,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostBytesCompletionV1,
    ) -> i32,
>;

/// 宿主按平台要求完成用户认证后，将解封的 DEK 直接写入 SDK 拥有的 32 字节可变输出；单次状态完成回调返回前，必须停止访问该输出。
/// The host writes the unwrapped DEK directly to the SDK-owned 32-byte mutable
/// output, authenticating the user as required by the platform.  It must stop
/// accessing that output before its single status completion returns.
pub type CitizenSdkHostVaultUnwrapDekV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        wallet_key: CitizenSdkHostWalletKeyRefV1,
        wrapped_dek: CitizenSdkBytesView,
        plaintext_dek_out: CitizenSdkMutableBytesView,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostStatusCompletionV1,
    ) -> i32,
>;

/// 退役必须幂等且持久化；成功完成回调之前必须提交代际墓碑，防止迟到的 provisioning 在当前或后续进程中复活 KEK。
/// Retirement is idempotent and durable.  The generation tombstone must be
/// committed before success completion so late provisioning cannot resurrect
/// the KEK on this or a future process.
pub type CitizenSdkHostVaultRetireWalletKekV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        wallet_key: CitizenSdkHostWalletKeyRefV1,
        cleanup_operation_id: CitizenSdkHostId128,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostStatusCompletionV1,
    ) -> i32,
>;


/// 整批追加只认证一次；该回调不创建密钥，也不接收或解封账户秘密。 / The whole batch is only authenticated once; the callback does not create the key, nor does it receive or unblock the account secret.
pub type CitizenSdkHostVaultAuthorizeAddAccountsV1 = Option<
    unsafe extern "C" fn(
        host_context: *mut c_void,
        host_operation_id: u64,
        wallet_key: CitizenSdkHostWalletKeyRefV1,
        provisioning_operation_id: CitizenSdkHostId128,
        sdk_context: *mut c_void,
        completion: CitizenSdkHostStatusCompletionV1,
    ) -> i32,
>;


#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CitizenSdkHostSecretVaultV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub context: *mut c_void,
    pub availability: CitizenSdkHostVaultAvailabilityV1,
    pub ensure_wallet_kek: CitizenSdkHostVaultEnsureWalletKekV1,
    pub has_wallet_kek: CitizenSdkHostVaultHasWalletKekV1,
    pub wrap_dek: CitizenSdkHostVaultWrapDekV1,
    pub unwrap_dek: CitizenSdkHostVaultUnwrapDekV1,
    pub retire_wallet_kek: CitizenSdkHostVaultRetireWalletKekV1,
    pub authorize_add_accounts: CitizenSdkHostVaultAuthorizeAddAccountsV1,
    pub has_any_wallet_key: CitizenSdkHostVaultHasAnyWalletKeyV1,
}


impl Default for CitizenSdkHostSecretVaultV1 {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            abi_version: CITIZENSDK_ABI_VERSION,
            context: std::ptr::null_mut(),
            availability: None,
            ensure_wallet_kek: None,
            has_wallet_kek: None,
            wrap_dek: None,
            unwrap_dek: None,
            retire_wallet_kek: None,
            authorize_add_accounts: None,
            has_any_wallet_key: None,
        }
    }
}


#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostProviderError {
    code: CitizenSdkErrorCode,
    message: &'static str,
}


impl HostProviderError {
    const fn new(code: CitizenSdkErrorCode, message: &'static str) -> Self {
        Self { code, message }
    }

    pub const fn code(&self) -> CitizenSdkErrorCode {
        self.code
    }

    pub const fn message(&self) -> &'static str {
        self.message
    }
}


impl std::fmt::Display for HostProviderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}


impl std::error::Error for HostProviderError {}


/// 独立于产品请求 ID 跟踪已受理回调。首次完成即使格式错误也会消耗该操作，恶意或有缺陷的宿主不能通过再次调用回调修复它；适配器将首次失败转换为产品请求唯一且必需的完成通知。
/// Tracks accepted callbacks independently from product request IDs.  The
/// first completion consumes the operation even when it has the wrong shape;
/// a hostile/buggy host therefore cannot repair it by invoking a second
/// callback.  The adapter turns the first failure into the product request's
/// one mandatory completion.
pub fn decode_host_error_code(value: i32) -> Result<CitizenSdkErrorCode, HostProviderError> {
    let code = match value {
        0 => CitizenSdkErrorCode::Ok,
        1 => CitizenSdkErrorCode::InvalidArgument,
        2 => CitizenSdkErrorCode::InvalidHandle,
        3 => CitizenSdkErrorCode::InvalidState,
        4 => CitizenSdkErrorCode::Unsupported,
        5 => CitizenSdkErrorCode::Unavailable,
        6 => CitizenSdkErrorCode::NotReady,
        7 => CitizenSdkErrorCode::NotFound,
        8 => CitizenSdkErrorCode::Conflict,
        9 => CitizenSdkErrorCode::Integrity,
        10 => CitizenSdkErrorCode::AuthenticationCancelled,
        11 => CitizenSdkErrorCode::AuthenticationRequired,
        12 => CitizenSdkErrorCode::KeyInvalidated,
        13 => CitizenSdkErrorCode::PermissionDenied,
        14 => CitizenSdkErrorCode::Storage,
        15 => CitizenSdkErrorCode::Network,
        16 => CitizenSdkErrorCode::Decode,
        17 => CitizenSdkErrorCode::Timeout,
        18 => CitizenSdkErrorCode::Busy,
        19 => CitizenSdkErrorCode::QueueFull,
        20 => CitizenSdkErrorCode::Internal,
        21 => CitizenSdkErrorCode::Panic,
        22 => CitizenSdkErrorCode::Cancelled,
        _ => {
            return Err(HostProviderError::new(
                CitizenSdkErrorCode::Internal,
                "host returned an unknown error code",
            ));
        }
    };
    Ok(code)
}


pub fn validate_secret_vault_v1(
    provider: &CitizenSdkHostSecretVaultV1,
) -> Result<(), HostProviderError> {
    validate_versioned_size(
        provider.struct_size,
        std::mem::size_of::<CitizenSdkHostSecretVaultV1>(),
        provider.abi_version,
        "host secret vault has an incompatible structure",
    )?;
    if provider.availability.is_none()
        || provider.ensure_wallet_kek.is_none()
        || provider.authorize_add_accounts.is_none()
        || provider.has_wallet_kek.is_none()
        || provider.wrap_dek.is_none()
        || provider.unwrap_dek.is_none()
        || provider.retire_wallet_kek.is_none()
        || provider.has_any_wallet_key.is_none()
    {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::InvalidArgument,
            "host secret vault must provide every KEK and DEK callback",
        ));
    }
    Ok(())
}


/// 核对实际设备操作完成身份、当前ABI与固定状态。 / Check the actual equipment operation completion identity, current ABI and fixed status.
pub fn validate_status_result_v1(
    result: &CitizenSdkHostStatusResultV1,
    expected_operation_id: u64,
) -> Result<CitizenSdkErrorCode, HostProviderError> {
    validate_versioned_size(
        result.struct_size,
        std::mem::size_of::<CitizenSdkHostStatusResultV1>(),
        result.abi_version,
        "host status completion has an incompatible structure",
    )?;
    validate_operation_id(result.host_operation_id, expected_operation_id)?;
    if result.reserved != 0 {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::Integrity,
            "host status completion used reserved bytes",
        ));
    }
    decode_host_error_code(result.error_code)
}


pub fn validate_bool_result_v1(
    result: &CitizenSdkHostBoolResultV1,
    expected_operation_id: u64,
) -> Result<(CitizenSdkErrorCode, bool), HostProviderError> {
    validate_versioned_size(
        result.struct_size,
        std::mem::size_of::<CitizenSdkHostBoolResultV1>(),
        result.abi_version,
        "host boolean completion has an incompatible structure",
    )?;
    validate_operation_id(result.host_operation_id, expected_operation_id)?;
    let code = decode_host_error_code(result.error_code)?;
    if result.reserved != [0; 7] || result.value > 1 {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::Integrity,
            "host boolean completion is not canonical",
        ));
    }
    if code != CitizenSdkErrorCode::Ok && result.value != 0 {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::Integrity,
            "failed host boolean completion must not return a value",
        ));
    }
    Ok((code, result.value == 1))
}


pub fn validate_vault_availability_result_v1(
    result: &CitizenSdkHostVaultAvailabilityResultV1,
    expected_operation_id: u64,
) -> Result<(CitizenSdkErrorCode, Option<CitizenSdkHostVaultAvailability>), HostProviderError> {
    validate_versioned_size(
        result.struct_size,
        std::mem::size_of::<CitizenSdkHostVaultAvailabilityResultV1>(),
        result.abi_version,
        "vault availability completion has an incompatible structure",
    )?;
    validate_operation_id(result.host_operation_id, expected_operation_id)?;
    let code = decode_host_error_code(result.error_code)?;
    if code != CitizenSdkErrorCode::Ok {
        if result.availability != 0 {
            return Err(HostProviderError::new(
                CitizenSdkErrorCode::Integrity,
                "failed vault availability completion must not return a value",
            ));
        }
        return Ok((code, None));
    }
    let availability = match result.availability {
        1 => CitizenSdkHostVaultAvailability::Available,
        2 => CitizenSdkHostVaultAvailability::NoStrongUserAuthentication,
        3 => CitizenSdkHostVaultAvailability::Unsupported,
        4 => CitizenSdkHostVaultAvailability::Unavailable,
        _ => {
            return Err(HostProviderError::new(
                CitizenSdkErrorCode::Integrity,
                "vault availability completion returned an unknown value",
            ));
        }
    };
    Ok((code, Some(availability)))
}


pub fn validate_bytes_result_v1(
    result: &CitizenSdkHostBytesResultV1,
    expected_operation_id: u64,
    expected_kind: CitizenSdkHostBytesKind,
) -> Result<CitizenSdkErrorCode, HostProviderError> {
    const MAX_WRAPPED_DEK_BYTES: usize = 16 * 1024;

    validate_versioned_size(
        result.struct_size,
        std::mem::size_of::<CitizenSdkHostBytesResultV1>(),
        result.abi_version,
        "host byte completion has an incompatible structure",
    )?;
    validate_operation_id(result.host_operation_id, expected_operation_id)?;
    if result.kind != expected_kind as u32 {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::Integrity,
            "host byte completion kind does not match the accepted operation",
        ));
    }
    let code = decode_host_error_code(result.error_code)?;
    if code != CitizenSdkErrorCode::Ok {
        if !is_canonical_empty(result.bytes) {
            return Err(HostProviderError::new(
                CitizenSdkErrorCode::Integrity,
                "failed host byte completion must not return bytes",
            ));
        }
        return Ok(code);
    }
    validate_nonempty_view(
        result.bytes,
        MAX_WRAPPED_DEK_BYTES,
        "host DEK completion has an invalid byte view",
    )?;
    Ok(code)
}


/// 在将唯一可变的C视图交给主机之前，验证它。 足够的 适配器在完成后拥有并归零支持分配。
/// Validates the sole mutable C view before it is handed to the host.  The
/// adapter owns and zeroizes the backing allocation after completion.
pub fn validate_mutable_dek_view(
    view: CitizenSdkMutableBytesView,
) -> Result<(), HostProviderError> {
    if view.data.is_null() || view.len != CITIZENSDK_HOST_DEK_BYTES {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::InvalidArgument,
            "vault unwrap output must be a writable 32-byte Rust buffer",
        ));
    }
    Ok(())
}


fn validate_versioned_size(
    actual_size: u32,
    expected_size: usize,
    actual_version: u32,
    message: &'static str,
) -> Result<(), HostProviderError> {
    let expected_size = u32::try_from(expected_size).map_err(|_| {
        HostProviderError::new(
            CitizenSdkErrorCode::Internal,
            "host ABI structure size cannot be represented",
        )
    })?;
    if actual_size != expected_size || actual_version != CITIZENSDK_ABI_VERSION {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::InvalidArgument,
            message,
        ));
    }
    Ok(())
}


fn validate_operation_id(actual: u64, expected: u64) -> Result<(), HostProviderError> {
    if actual == 0 || actual != expected {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::Integrity,
            "host completion operation id does not match",
        ));
    }
    Ok(())
}


fn validate_nonempty_view(
    view: CitizenSdkBytesView,
    max_len: usize,
    message: &'static str,
) -> Result<(), HostProviderError> {
    let len = usize::try_from(view.len)
        .map_err(|_| HostProviderError::new(CitizenSdkErrorCode::Integrity, message))?;
    if view.data.is_null() || len == 0 || len > max_len {
        return Err(HostProviderError::new(
            CitizenSdkErrorCode::Integrity,
            message,
        ));
    }
    Ok(())
}


const fn is_canonical_empty(view: CitizenSdkBytesView) -> bool {
    view.data.is_null() && view.len == 0
}


pub const fn empty_bytes_view() -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: std::ptr::null(),
        len: 0,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CitizenSdkSqlValue {
    pub kind: u32,
    pub reserved: u32,
    pub integer: i64,
    pub bytes: CitizenSdkBytesView,
}

pub type Job = unsafe extern "C" fn(*mut c_void) -> i32;

pub type RowCallback = unsafe extern "C" fn(*mut c_void, *const CitizenSdkSqlValue, u64) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CitizenSdkStoreV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub context: *mut c_void,
    pub run: Option<unsafe extern "C" fn(*mut c_void, Job, *mut c_void) -> i32>,
    pub execute: Option<
        unsafe extern "C" fn(
            *mut c_void,
            CitizenSdkBytesView,
            *const CitizenSdkSqlValue,
            u64,
            *mut u64,
        ) -> i32,
    >,
    pub query: Option<
        unsafe extern "C" fn(
            *mut c_void,
            CitizenSdkBytesView,
            *const CitizenSdkSqlValue,
            u64,
            u64,
            u64,
            RowCallback,
            *mut c_void,
        ) -> i32,
    >,
    pub begin: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    pub end: Option<unsafe extern "C" fn(*mut c_void, u8) -> i32>,
    pub wal: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CitizenSdkStoresV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub public: *const CitizenSdkStoreV1,
    pub secure: *const CitizenSdkStoreV1,
    pub vault: *const crate::abi::value::CitizenSdkHostSecretVaultV1,
    pub scope: CitizenSdkBytesView,
}

/// 与公开头唯一对应的无UI接收表；真实请求终态之前由调用者保留线程安全context。 / The unique UI receiving table corresponding to the public header; the caller retains the thread-safe context before the end state of the real request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CitizenSdkPrivateKeyReceiverV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub context: *mut std::ffi::c_void,
    pub receive:
        Option<unsafe extern "C" fn(*mut std::ffi::c_void, u64, CitizenSdkBytesView) -> i32>,
    pub settled: Option<unsafe extern "C" fn(*mut std::ffi::c_void, u64, i32)>,
    pub authorizing: Option<unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64) -> i32>,
}


impl CitizenSdkPrivateKeyReceiverV1 {
    pub(crate) fn authorize(&self, view_id: u64, host_operation_id: u64) -> i32 {
        let Some(authorizing) = self.authorizing else {
            return CitizenSdkErrorCode::Internal.as_i32();
        };
        // SAFETY: open完整验证公开接收表，阶段租约保证context直到真实认证排空都有效。 / SAFETY: open fully validates the public receiver table, and the phase lease keeps context valid until actual authentication drains.
        unsafe { authorizing(self.context, view_id, host_operation_id) }
    }
}


// SAFETY: 私有 SDK 平台桥接保证 context 和代码直到唯一最终 request 完成均有效； / SAFETY: Private SDK platform bridging ensures that the context and code are valid until the only final request is completed;
// display 是线程安全的同步复制，settled 只派发无秘密状态，二者不等待 UI 线程。 / Display is a thread-safe synchronous replication, and settled only dispatches the secret state, and the two do not wait for the UI thread.
unsafe impl Send for CitizenSdkPrivateKeyReceiverV1 {}

unsafe impl Sync for CitizenSdkPrivateKeyReceiverV1 {}

// VM提供稳定全局发送函数；官方SDK头在C++边界组装Dart_CObject，Rust不复制其布局。 / VM provides stable global sending functions; the official SDK header assembles Dart_CObject at the C++ boundary, and Rust does not copy its layout.
#[repr(C)]
pub struct DartObject {
    _opaque: [u8; 0],
}

pub type Post = Option<unsafe extern "C" fn(i64, *mut DartObject) -> bool>;

pub type ValueCallback = Option<unsafe extern "C" fn(Post, i64, u32, u64, u64, u64, u64) -> i8>;
