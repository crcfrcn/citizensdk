//! 定义交易准备、执行和历史事实，提供交易功能模块入口。 / Define transaction preparation, execution and historical facts, and provide the entrance to the transaction function module.

#![forbid(unsafe_code)]

// 统一交易提交、签名构建、准备身份及执行结果的类型化声明。 / Unified transaction submission, signature construction, preparation of identity and typified declaration of execution results.

use crate::chain::AccountId32;
use crate::chain::AccountNonce;
use mldsa::AccountPublicKey;
use crate::sign::AccountSignature;
use crate::chain::ChainIdentity;
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::error::ContractResult;
use crate::chain::FinalizedBlockRef;
use crate::chain::Hash32;
use crate::chain::RuntimeContext;
use crate::chain::RuntimeVersion;
use crate::chain::VerifiedBlockRef;
use crate::sign::blake2_256;
use crate::chain::require_registered_identity;

// 产品无关的交易提交、观察和执行结论。 / Submission, observation and execution of product-related transactions.

/// 已由 Engine 构造并签名的完整 SCALE extrinsic。 / The complete SCALE extrinsic has been constructed and signed by Engine.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignedExtrinsic(Vec<u8>);

impl SignedExtrinsic {
    pub fn try_new(bytes: Vec<u8>) -> ContractResult<Self> {
        if bytes.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "已签名 extrinsic 不能为空",
            ));
        }
        Ok(Self(bytes))
    }

    /// 新广播只接受规范 SCALE 长度的 V5；历史字节值对象保持原样。 / The new broadcast only accepts V5 with standardized SCALE length; the historical byte value object remains the same.
    /// 此处只检查外层格式，认证和业务安全检查继续由 runtime 执行。 / Only the outer format is checked here, and authentication and business security checks continue to be performed by runtime.
    #[cfg(feature = "chain")]
    pub(crate) fn validate_v5_submission(&self) -> ContractResult<()> {
        use subxt_core::ext::codec::{Compact, Decode, Encode};
        let invalid = || {
            ContractError::new(
                ContractErrorCode::InvalidArgument,
                "广播仅接受规范 SCALE 长度的 V5 交易",
            )
        };
        let mut body = self.0.as_slice();
        let length = Compact::<u32>::decode(&mut body).map_err(|_| invalid())?;
        let prefix_len = self.0.len() - body.len();
        if length.0 as usize != body.len() || length.encode() != self.0[..prefix_len] {
            return Err(invalid());
        }
        match body {
            // 保留 V5 固有交易及 General 外层；不接受 Signed/V4 外层。 / Retain V5 inherent transaction and General outer layer; Signed/V4 outer layer is not accepted.
            [0x05, _, _, ..] | [0x45, _, _, _, ..] => Ok(()),
            _ => Err(invalid()),
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// 节点已经接收提交的事实；不是链上执行成功证明。 / The fact that the node has received the submission; it is not the certificate of success of execution on the chain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SubmittedExtrinsic {
    hash: Hash32,
}

impl SubmittedExtrinsic {
    pub const fn new(hash: Hash32) -> Self {
        Self { hash }
    }

    pub const fn hash(self) -> Hash32 {
        self.hash
    }
}

/// 轻节点对 extrinsic 生命周期的观察事实。 / Observation facts of light nodes on extrinsic lifecycle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtrinsicWatchEvent {
    Ready,
    Broadcast { peer_count: u32 },
    Future,
    InBlock { block: VerifiedBlockRef },
    Finalized { block: FinalizedBlockRef },
    Retracted { block: VerifiedBlockRef },
    FinalityTimeout { block: Option<VerifiedBlockRef> },
    Dropped,
    Invalid,
    Usurped { replacement_hash: Hash32 },
}

/// `DispatchError::Module` 的可验证明细。 / The verifiable details of `DispatchError::Module`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleDispatchFailure {
    pallet_index: u8,
    error_index: u8,
    pallet_name: Option<String>,
    error_name: Option<String>,
}

impl ModuleDispatchFailure {
    pub fn new(
        pallet_index: u8,
        error_index: u8,
        pallet_name: Option<String>,
        error_name: Option<String>,
    ) -> Self {
        Self {
            pallet_index,
            error_index,
            pallet_name,
            error_name,
        }
    }

    pub const fn pallet_index(&self) -> u8 {
        self.pallet_index
    }

    pub const fn error_index(&self) -> u8 {
        self.error_index
    }

    pub fn pallet_name(&self) -> Option<&str> {
        self.pallet_name.as_deref()
    }

    pub fn error_name(&self) -> Option<&str> {
        self.error_name.as_deref()
    }
}

/// runtime `DispatchError`；variant 始终保留，Module 时再附带 pallet/error 身份。 / Runtime `DispatchError`; variant is always retained, and the pallet/error identity is attached when Module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DispatchFailure {
    variant: u8,
    module: Option<ModuleDispatchFailure>,
}

impl DispatchFailure {
    pub const fn new(variant: u8, module: Option<ModuleDispatchFailure>) -> Self {
        Self { variant, module }
    }

    pub const fn variant(&self) -> u8 {
        self.variant
    }

    pub fn module(&self) -> Option<&ModuleDispatchFailure> {
        self.module.as_ref()
    }
}

/// 已入块但无法形成明确执行证明的稳定原因。 / It has been blocked but cannot form a stable reason for a clear execution certificate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnverifiedReason {
    TargetBlockUnavailable,
    RuntimeContextUnavailable,
    MetadataDecodeFailed,
    BlockBodyUnavailable,
    ExtrinsicHashMismatch,
    ExtrinsicNotFound,
    MultipleExtrinsicMatches,
    SystemEventsUnavailable,
    SystemEventsMalformed,
    OutcomeEventMissing,
    OutcomeEventAmbiguous,
    ProviderFailure,
}

/// Engine 对准确目标块、extrinsic index 和同 index System event 的最终核验结论。 / Engine's final verification conclusion for accurate target blocks, extrinsic index and the same index System event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecutionConclusion {
    Success {
        block: VerifiedBlockRef,
        extrinsic_index: u32,
    },
    Failed {
        block: VerifiedBlockRef,
        extrinsic_index: u32,
        failure: DispatchFailure,
    },
    Unverified {
        block: Option<VerifiedBlockRef>,
        extrinsic_index: Option<u32>,
        reason: UnverifiedReason,
    },
}

impl ExecutionConclusion {
    pub const fn is_verified_success(&self) -> bool {
        matches!(self, Self::Success { .. })
    }
}

// 定义不透明调用的不可变签名载荷及已编码交易值对象。 / Define the immutable signature load and the encoded transaction value object of the opaque call.

/// 当前交易准备使用永久有效期。 / The current transaction is ready to use the permanent validity period.
pub const IMMORTAL_ERA: u8 = 0;

/// 最终签名消息及其公开来源轨迹，账户标识与真实签名公钥分别记录。 / The final signature message and its public source track, account identification and real signature public key are recorded separately.
///
/// sr 公钥为 32 字节，PQ 公钥为完整 1952 字节；由 mldsa 核对公钥派生的 AccountId。 / The sr public key is 32 bytes, and the PQ public key is the complete 1952 bytes; the AccountId derived from the public key is checked by mldsa.
/// `signing_message` 已应用对应算法的消息规则，消费端不得再次变换，也不接收私密材料。 / `signing_message` has applied the message rules of the corresponding algorithm, and the consumer side is not allowed to change again and does not receive private materials.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImmortalSigningPayload {
    block: VerifiedBlockRef,
    runtime_version: RuntimeVersion,
    genesis_hash: Hash32,
    signer_account_id: AccountId32,
    signer_public_key: AccountPublicKey,
    nonce: u64,
    call_data: Vec<u8>,
    signing_message: Vec<u8>,
}

impl ImmortalSigningPayload {
    #[allow(clippy::too_many_arguments)]
    pub fn try_new(
        identity: &ChainIdentity,
        runtime_context: &RuntimeContext,
        nonce: AccountNonce,
        signer_account_id: AccountId32,
        signer_public_key: impl Into<AccountPublicKey>,
        call_data: Vec<u8>,
        signing_message: Vec<u8>,
    ) -> ContractResult<Self> {
        require_registered_identity(identity)?;
        let signer_public_key = signer_public_key.into();
        if runtime_context.block() != nonce.best_block() {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "runtime context 与 accountNextIndex nonce 不属于同一准确 best 块",
            ));
        }
        if signer_account_id != nonce.account_id()
            || signer_account_id.into_bytes() != signer_public_key.account_id()
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "签名公钥派生账户、源账户与 nonce 账户不一致",
            ));
        }
        if call_data.is_empty() || signing_message.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "call data 与最终签名消息均不能为空",
            ));
        }
        Ok(Self {
            block: runtime_context.block(),
            runtime_version: runtime_context.version(),
            genesis_hash: identity.genesis_hash(),
            signer_account_id,
            signer_public_key,
            nonce: nonce.value(),
            call_data,
            signing_message,
        })
    }

    pub const fn block(&self) -> VerifiedBlockRef {
        self.block
    }

    pub const fn runtime_version(&self) -> RuntimeVersion {
        self.runtime_version
    }

    pub const fn genesis_hash(&self) -> Hash32 {
        self.genesis_hash
    }

    pub const fn signer_account_id(&self) -> AccountId32 {
        self.signer_account_id
    }

    pub const fn signer_public_key(&self) -> &AccountPublicKey {
        &self.signer_public_key
    }

    pub const fn nonce(&self) -> u64 {
        self.nonce
    }

    pub fn call_data(&self) -> &[u8] {
        &self.call_data
    }

    pub fn signing_message(&self) -> &[u8] {
        &self.signing_message
    }
}

/// 一笔已完成账户签名和 SCALE 交易编码的构造结果。 / A construction result of a completed account signature and SCALE transaction code.
///
/// 仅封装已核验的公开结果；sr 沿用既有实现，PQ 复用 mldsa，类型合同不重复实现算法。 / Only encapsulate the verified public results; sr follows the existing implementation, PQ reuses mldsa, and the type contract does not duplicate the implementation algorithm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignedTransactionBuild {
    payload: ImmortalSigningPayload,
    signature: AccountSignature,
    extrinsic: SignedExtrinsic,
}

impl SignedTransactionBuild {
    pub fn new(
        payload: ImmortalSigningPayload,
        signature: impl Into<AccountSignature>,
        extrinsic: SignedExtrinsic,
    ) -> Self {
        Self {
            payload,
            signature: signature.into(),
            extrinsic,
        }
    }

    pub const fn payload(&self) -> &ImmortalSigningPayload {
        &self.payload
    }

    pub fn signature(&self) -> AccountSignature {
        self.signature.clone()
    }

    pub const fn extrinsic(&self) -> &SignedExtrinsic {
        &self.extrinsic
    }

    pub fn extrinsic_bytes(&self) -> &[u8] {
        self.extrinsic.as_bytes()
    }
}

// 定义交易准备身份、执行关联和公开摘要，限制调用字节及准备资源。 / Define transaction preparation identity, execute association and public summary, and limit call bytes and preparation resources.

/// 每个CitizenSDK绑定都接受的最大不透明RuntimeCall。 / Maximum opaque RuntimeCall accepted by every CitizenSDK binding.
pub const MAX_TRANSACTION_CALL_DATA_BYTES: usize = 1024 * 1024;
/// 一个引擎实例保留的最大活期或空中准备。 / Maximum live or in-flight preparations retained by one Engine instance.
pub const MAX_PREPARED_TRANSACTIONS: usize = 256;
/// V5 原生交易仅增加有界认证证明与交易扩展，不改变 callData。 / V5 native transactions only add bounded authentication certificates and transaction extensions, and do not change callData.
pub const MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES: usize = MAX_TRANSACTION_CALL_DATA_BYTES + 8192;

/// 一个非持久准备的不可投影的实例绑定身份。 / Unpredictable, instance-bound identity for one non-persistent preparation.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TransactionPreparationId([u8; 16]);

impl TransactionPreparationId {
    pub fn try_new(bytes: [u8; 16]) -> ContractResult<Self> {
        if bytes == [0; 16] {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "transaction preparation id 不能全零",
            ));
        }
        Ok(Self(bytes))
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    pub const fn into_bytes(self) -> [u8; 16] {
        self.0
    }
}

/// 执行沿用其准备阶段生成的随机标识。持久历史和本次准备可精确关联。 / Execute the random identification generated by its preparation stage. The lasting history and this preparation can be accurately related.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TransactionExecutionId([u8; 16]);

impl TransactionExecutionId {
    pub fn try_new(bytes: [u8; 16]) -> ContractResult<Self> {
        if bytes == [0; 16] {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "transaction execution id 不能全零",
            ));
        }
        Ok(Self(bytes))
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    pub const fn into_bytes(self) -> [u8; 16] {
        self.0
    }
}

/// 已提交的通用交易对外可观察的终态闭集。 / The only externally observable terminal states of a submitted generic transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransactionExecutionResolution {
    Finalized(ExecutionConclusion),
    PoolRejected {
        reason: String,
        replacement_hash: Option<Hash32>,
    },
}

/// 安全终端投影；签名材料和签名的外在留在核心/商店内。 / Safe terminal projection; signing material and the signed extrinsic stay inside Core/store.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionExecutionCompleted {
    execution_id: TransactionExecutionId,
    source_account_id: AccountId32,
    call_data_hash: Hash32,
    transaction_hash: Hash32,
    resolution: TransactionExecutionResolution,
}

impl TransactionExecutionCompleted {
    pub fn new(
        execution_id: TransactionExecutionId,
        source_account_id: AccountId32,
        call_data_hash: Hash32,
        transaction_hash: Hash32,
        resolution: TransactionExecutionResolution,
    ) -> Self {
        Self {
            execution_id,
            source_account_id,
            call_data_hash,
            transaction_hash,
            resolution,
        }
    }

    pub const fn execution_id(&self) -> TransactionExecutionId {
        self.execution_id
    }
    pub const fn source_account_id(&self) -> AccountId32 {
        self.source_account_id
    }
    pub const fn call_data_hash(&self) -> Hash32 {
        self.call_data_hash
    }
    pub const fn transaction_hash(&self) -> Hash32 {
        self.transaction_hash
    }
    pub const fn resolution(&self) -> &TransactionExecutionResolution {
        &self.resolution
    }
}

/// 由应用程序提供的有界不透明的SCALE RuntimeCall。 / Bounded opaque SCALE RuntimeCall supplied by an application.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpaqueTransactionCall(Vec<u8>);

impl OpaqueTransactionCall {
    pub fn try_new(call_data: Vec<u8>) -> ContractResult<Self> {
        if call_data.is_empty() || call_data.len() > MAX_TRANSACTION_CALL_DATA_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "transaction callData 必须包含 1..1MiB 字节",
            ));
        }
        Ok(Self(call_data))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    pub fn hash(&self) -> ContractResult<Hash32> {
        Ok(Hash32::from_bytes(blake2_256(&self.0)?))
    }
}

/// 一个引擎拥有的交易准备的公开、非敏感的事实。 / Public, non-sensitive facts for one Engine-owned transaction preparation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedTransactionSummary {
    preparation_id: TransactionPreparationId,
    source_account_id: AccountId32,
    call_data_hash: Hash32,
    best_block: VerifiedBlockRef,
    runtime_version: RuntimeVersion,
    nonce: u64,
}

impl PreparedTransactionSummary {
    pub fn try_new(
        preparation_id: TransactionPreparationId,
        source_account_id: AccountId32,
        call_data_hash: Hash32,
        best_block: VerifiedBlockRef,
        runtime_version: RuntimeVersion,
        nonce: u64,
    ) -> ContractResult<Self> {
        if best_block.is_finalized() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "transaction preparation 必须绑定准确 best 块",
            ));
        }
        Ok(Self {
            preparation_id,
            source_account_id,
            call_data_hash,
            best_block,
            runtime_version,
            nonce,
        })
    }

    pub const fn preparation_id(self) -> TransactionPreparationId {
        self.preparation_id
    }

    pub const fn source_account_id(self) -> AccountId32 {
        self.source_account_id
    }

    pub const fn call_data_hash(self) -> Hash32 {
        self.call_data_hash
    }

    pub const fn best_block(self) -> VerifiedBlockRef {
        self.best_block
    }

    pub const fn runtime_version(self) -> RuntimeVersion {
        self.runtime_version
    }

    pub const fn nonce(self) -> u64 {
        self.nonce
    }
}

// 定义持久交易执行、公开历史分页及容量预算合同。 / Define persistent transaction execution, public history paging and capacity budget contracts.

use std::collections::BTreeSet;

pub const MAX_TRANSACTION_HISTORY_RECORDS: usize = 4096;
pub const MAX_TRANSACTION_HISTORY_PAGE_SIZE: usize = 100;
pub const MAX_TRANSACTION_HISTORY_SYNC_BATCH: usize = 32;
pub const MAX_TRANSACTION_POOL_REASON_BYTES: usize = 512;
/// 通用恢复材料与保守固定开销的总预算；低于 32 MiB host payload 并保留 1 MiB 余量。 / The total budget of general recovery materials and conservative fixed expenses; less than 32 MiB host payload and keep 1 MiB margin.
pub const MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES: usize = 31 * 1024 * 1024;
/// 覆盖 execution 固定字段以及所有通用状态变体的保守逐条开销。 / Override the execution fixed field and the conservative one-by-line overhead of all general state variants.
const TRANSACTION_HISTORY_RECORD_FIXED_WEIGHT_BYTES: usize = 1024;

/// SDK提交的交易的持久状态。 包容不是成功。 / Durable state of an SDK-submitted transaction. Inclusion is not success.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HistoryTransactionStatus {
    Pending,
    InBlock {
        block: VerifiedBlockRef,
    },
    PoolRejected {
        reason: String,
        replacement_hash: Option<Hash32>,
    },
    /// 只有最终确定的、相同索引的系统结果才能持久。 / Only a finalized, same-index System outcome is persistable.
    Execution(ExecutionConclusion),
}

impl HistoryTransactionStatus {
    pub fn try_pool_rejected(reason: impl Into<String>) -> ContractResult<Self> {
        Self::try_pool_rejected_with_replacement(reason, None)
    }

    pub fn try_pool_rejected_with_replacement(
        reason: impl Into<String>,
        replacement_hash: Option<Hash32>,
    ) -> ContractResult<Self> {
        let reason = reason.into();
        if reason.trim().is_empty() || reason.len() > MAX_TRANSACTION_POOL_REASON_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "交易池拒绝原因必须包含 1..512 个 UTF-8 字节",
            ));
        }
        Ok(Self::PoolRejected {
            reason,
            replacement_hash,
        })
    }

    pub fn pool_rejection_reason(&self) -> Option<&str> {
        match self {
            Self::PoolRejected { reason, .. } => Some(reason),
            _ => None,
        }
    }

    pub const fn replacement_hash(&self) -> Option<Hash32> {
        match self {
            Self::PoolRejected {
                replacement_hash, ..
            } => *replacement_hash,
            _ => None,
        }
    }

    pub const fn is_chain_terminal(&self) -> bool {
        match self {
            Self::Execution(ExecutionConclusion::Success { block, .. })
            | Self::Execution(ExecutionConclusion::Failed { block, .. }) => block.is_finalized(),
            _ => false,
        }
    }

    pub const fn is_retention_terminal(&self) -> bool {
        self.is_chain_terminal() || matches!(self, Self::PoolRejected { .. })
    }

    pub fn persisted_name(&self) -> Option<&'static str> {
        match self {
            Self::Pending => Some("pending"),
            Self::InBlock { .. } => Some("inBlock"),
            Self::PoolRejected { reason, .. } if !reason.trim().is_empty() => Some("poolRejected"),
            Self::Execution(ExecutionConclusion::Success { block, .. }) if block.is_finalized() => {
                Some("finalizedSuccess")
            }
            Self::Execution(ExecutionConclusion::Failed { block, .. }) if block.is_finalized() => {
                Some("finalizedFailed")
            }
            _ => None,
        }
    }

    /// 证据只能加强。 池子拒绝以后可能会被取代 通过在对账期间发现的精确最终执行。
    /// Evidence can only strengthen. A pool rejection may later be superseded
    /// by an exact finalized execution discovered during reconciliation.
    pub fn allows_transition_to(&self, next: &Self) -> bool {
        if self == next {
            return true;
        }
        match (self, next) {
            (
                Self::Pending,
                Self::InBlock { .. } | Self::PoolRejected { .. } | Self::Execution(_),
            )
            | (
                Self::InBlock { .. },
                Self::InBlock { .. } | Self::PoolRejected { .. } | Self::Execution(_),
            )
            | (Self::PoolRejected { .. }, Self::Execution(_)) => true,
            (Self::Execution(_), _) => false,
            _ => false,
        }
    }
}

fn status_is_persistable(status: &HistoryTransactionStatus) -> bool {
    match status {
        HistoryTransactionStatus::Execution(ExecutionConclusion::Success { block, .. })
        | HistoryTransactionStatus::Execution(ExecutionConclusion::Failed { block, .. }) => {
            block.is_finalized()
        }
        HistoryTransactionStatus::Execution(ExecutionConclusion::Unverified { .. }) => false,
        HistoryTransactionStatus::PoolRejected { reason, .. } => {
            !reason.trim().is_empty() && reason.len() <= MAX_TRANSACTION_POOL_REASON_BYTES
        }
        _ => true,
    }
}

/// 在调用 provider 之前写入的完整持久授权。 / Complete durable authorization written before the provider is called.
///
/// `call_data`和`signed_extrinsic`是私人回收材料。 同好 历史投影是明确的字段白名单，永远不会暴露它们。
/// `call_data` and `signed_extrinsic` are private recovery material. Public
/// history projection is an explicit field whitelist and never exposes them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionExecutionRecord {
    execution_id: TransactionExecutionId,
    account_id: AccountId32,
    call_data_hash: Hash32,
    call_data: Vec<u8>,
    transaction_hash: Hash32,
    signed_extrinsic: SignedExtrinsic,
    block: VerifiedBlockRef,
    runtime_version: RuntimeVersion,
    genesis_hash: Hash32,
    nonce: u64,
    status: HistoryTransactionStatus,
    created_at_millis: u64,
    updated_at_millis: u64,
}

impl TransactionExecutionRecord {
    #[allow(clippy::too_many_arguments)]
    pub fn try_new(
        execution_id: TransactionExecutionId,
        account_id: AccountId32,
        call_data_hash: Hash32,
        call_data: Vec<u8>,
        transaction_hash: Hash32,
        signed_extrinsic: SignedExtrinsic,
        block: VerifiedBlockRef,
        runtime_version: RuntimeVersion,
        genesis_hash: Hash32,
        nonce: u64,
        status: HistoryTransactionStatus,
        created_at_millis: u64,
        updated_at_millis: u64,
    ) -> ContractResult<Self> {
        if call_data.is_empty() || call_data.len() > MAX_TRANSACTION_CALL_DATA_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易恢复 callData 必须包含 1..1MiB 字节",
            ));
        }
        if Hash32::from_bytes(crate::sign::blake2_256(&call_data)?) != call_data_hash {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "通用交易恢复 callData hash 不一致",
            ));
        }
        if signed_extrinsic.as_bytes().len() > MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易恢复 signed extrinsic 超过固定上限",
            ));
        }
        if updated_at_millis < created_at_millis || !status_is_persistable(&status) {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易恢复状态或时间无效",
            ));
        }
        Ok(Self {
            execution_id,
            account_id,
            call_data_hash,
            call_data,
            transaction_hash,
            signed_extrinsic,
            block,
            runtime_version,
            genesis_hash,
            nonce,
            status,
            created_at_millis,
            updated_at_millis,
        })
    }

    pub const fn execution_id(&self) -> TransactionExecutionId {
        self.execution_id
    }
    pub const fn account_id(&self) -> AccountId32 {
        self.account_id
    }
    pub const fn call_data_hash(&self) -> Hash32 {
        self.call_data_hash
    }
    pub fn call_data(&self) -> &[u8] {
        &self.call_data
    }
    pub const fn transaction_hash(&self) -> Hash32 {
        self.transaction_hash
    }
    pub const fn signed_extrinsic(&self) -> &SignedExtrinsic {
        &self.signed_extrinsic
    }
    pub const fn block(&self) -> VerifiedBlockRef {
        self.block
    }
    pub const fn runtime_version(&self) -> RuntimeVersion {
        self.runtime_version
    }
    pub const fn genesis_hash(&self) -> Hash32 {
        self.genesis_hash
    }
    pub const fn nonce(&self) -> u64 {
        self.nonce
    }
    pub const fn status(&self) -> &HistoryTransactionStatus {
        &self.status
    }
    pub const fn created_at_millis(&self) -> u64 {
        self.created_at_millis
    }
    pub const fn updated_at_millis(&self) -> u64 {
        self.updated_at_millis
    }

    /// 用于持久化 admission 的通用资源权重；不包含任何 App 业务分类。 / General resource weight for persistent admission; does not include any App business classification.
    pub fn durable_weight_bytes(&self) -> usize {
        // try_new 已把两段变长输入限制在固定上限；最大总和远低于 32 位 / try_new has limited the two-segment variable-length input to a fixed upper limit; the maximum sum is far below 32 bits.
        // usize，已构造记录的 getter 不再引入 panic 或重复的失败分支。 / Usize, the getter that has been constructed will no longer introduce panic or repeated failure branches.
        TRANSACTION_HISTORY_RECORD_FIXED_WEIGHT_BYTES
            + self.call_data.len()
            + self.signed_extrinsic.as_bytes().len()
    }

    /// 在签名前用已经冻结的 extrinsic template 长度执行精确资源准入。 / Perform precise resource access with the frozen extrinsic template length before signing.
    pub fn try_durable_weight_for_lengths(
        call_data_bytes: usize,
        signed_extrinsic_bytes: usize,
    ) -> ContractResult<usize> {
        if !(1..=MAX_TRANSACTION_CALL_DATA_BYTES).contains(&call_data_bytes)
            || !(1..=MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES).contains(&signed_extrinsic_bytes)
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易恢复材料长度超出固定资源合同",
            ));
        }
        TRANSACTION_HISTORY_RECORD_FIXED_WEIGHT_BYTES
            .checked_add(call_data_bytes)
            .and_then(|weight| weight.checked_add(signed_extrinsic_bytes))
            .ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "通用交易恢复材料资源权重溢出",
                )
            })
    }

    pub fn require_same_submission_facts(&self, other: &Self) -> ContractResult<()> {
        if self.execution_id != other.execution_id
            || self.account_id != other.account_id
            || self.call_data_hash != other.call_data_hash
            || self.call_data != other.call_data
            || self.transaction_hash != other.transaction_hash
            || self.signed_extrinsic != other.signed_extrinsic
            || self.block != other.block
            || self.runtime_version != other.runtime_version
            || self.genesis_hash != other.genesis_hash
            || self.nonce != other.nonce
        {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "同一 executionId 的通用交易提交事实不一致",
            ));
        }
        Ok(())
    }

    pub fn try_with_status(
        &self,
        status: HistoryTransactionStatus,
        updated_at_millis: u64,
    ) -> ContractResult<Self> {
        if !self.status.allows_transition_to(&status) {
            return Err(ContractError::new(
                ContractErrorCode::InvalidState,
                "通用交易状态不能倒退或改写终态",
            ));
        }
        Self::try_new(
            self.execution_id,
            self.account_id,
            self.call_data_hash,
            self.call_data.clone(),
            self.transaction_hash,
            self.signed_extrinsic.clone(),
            self.block,
            self.runtime_version,
            self.genesis_hash,
            self.nonce,
            status,
            self.created_at_millis,
            updated_at_millis,
        )
    }
}

/// 一次持久执行的安全公共白名单投影。 / Safe public whitelist projection of one durable execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionHistoryRecord {
    execution_id: TransactionExecutionId,
    source_account_id: AccountId32,
    call_data_hash: Hash32,
    transaction_hash: Hash32,
    status: HistoryTransactionStatus,
    created_at_millis: u64,
    updated_at_millis: u64,
}

impl From<&TransactionExecutionRecord> for TransactionHistoryRecord {
    fn from(record: &TransactionExecutionRecord) -> Self {
        Self {
            execution_id: record.execution_id(),
            source_account_id: record.account_id(),
            call_data_hash: record.call_data_hash(),
            transaction_hash: record.transaction_hash(),
            status: record.status().clone(),
            created_at_millis: record.created_at_millis(),
            updated_at_millis: record.updated_at_millis(),
        }
    }
}

impl TransactionHistoryRecord {
    pub const fn execution_id(&self) -> TransactionExecutionId {
        self.execution_id
    }
    pub const fn source_account_id(&self) -> AccountId32 {
        self.source_account_id
    }
    pub const fn call_data_hash(&self) -> Hash32 {
        self.call_data_hash
    }
    pub const fn transaction_hash(&self) -> Hash32 {
        self.transaction_hash
    }
    pub const fn status(&self) -> &HistoryTransactionStatus {
        &self.status
    }
    pub const fn created_at_millis(&self) -> u64 {
        self.created_at_millis
    }
    pub const fn updated_at_millis(&self) -> u64 {
        self.updated_at_millis
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionHistoryPage {
    revision: u64,
    records: Vec<TransactionHistoryRecord>,
    next_before_execution_id: Option<TransactionExecutionId>,
}

impl TransactionHistoryPage {
    pub fn new(
        revision: u64,
        records: Vec<TransactionHistoryRecord>,
        next_before_execution_id: Option<TransactionExecutionId>,
    ) -> Self {
        Self {
            revision,
            records,
            next_before_execution_id,
        }
    }
    pub const fn revision(&self) -> u64 {
        self.revision
    }
    pub fn records(&self) -> &[TransactionHistoryRecord] {
        &self.records
    }
    pub const fn next_before_execution_id(&self) -> Option<TransactionExecutionId> {
        self.next_before_execution_id
    }
}

/// O（1）仅执行存储的汇总事实。 / O(1) aggregate facts for the execution-only store.
///
/// 主机只能索引这些与产品无关的资源事实。 帐户ID， 调用数据和签名的外在值保持在不透明的每记录值内。
/// Hosts may index only these product-independent resource facts. Account IDs,
/// call data and signed extrinsics remain inside the opaque per-record value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransactionHistoryIndex {
    revision: u64,
    record_count: usize,
    durable_weight_bytes: usize,
    open_count: usize,
    open_weight_bytes: usize,
}

impl TransactionHistoryIndex {
    pub fn try_new(
        revision: u64,
        record_count: usize,
        durable_weight_bytes: usize,
        open_count: usize,
        open_weight_bytes: usize,
    ) -> ContractResult<Self> {
        if record_count > MAX_TRANSACTION_HISTORY_RECORDS {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史超过 4096 条固定上限",
            ));
        }
        if durable_weight_bytes > MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史超过 31 MiB 持久化资源预算",
            ));
        }
        if open_count > record_count || open_weight_bytes > durable_weight_bytes {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史 open 汇总超过总汇总",
            ));
        }
        Ok(Self {
            revision,
            record_count,
            durable_weight_bytes,
            open_count,
            open_weight_bytes,
        })
    }

    pub const fn empty() -> Self {
        Self {
            revision: 0,
            record_count: 0,
            durable_weight_bytes: 0,
            open_count: 0,
            open_weight_bytes: 0,
        }
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }
    pub const fn record_count(&self) -> usize {
        self.record_count
    }
    pub const fn durable_weight_bytes(&self) -> usize {
        self.durable_weight_bytes
    }
    pub const fn open_count(&self) -> usize {
        self.open_count
    }
    pub const fn open_weight_bytes(&self) -> usize {
        self.open_weight_bytes
    }
}

impl Default for TransactionHistoryIndex {
    fn default() -> Self {
        Self::empty()
    }
}

/// 稳定的记录位置。 订购总是包括执行ID，所以相等 时间戳不能在页面之间复制或省略记录。
/// Stable record position. Ordering always includes the execution ID so equal
/// timestamps cannot duplicate or omit records between pages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransactionHistoryCursor {
    created_at_millis: u64,
    execution_id: TransactionExecutionId,
}

impl TransactionHistoryCursor {
    pub const fn new(created_at_millis: u64, execution_id: TransactionExecutionId) -> Self {
        Self {
            created_at_millis,
            execution_id,
        }
    }
    pub const fn created_at_millis(&self) -> u64 {
        self.created_at_millis
    }
    pub const fn execution_id(&self) -> TransactionExecutionId {
        self.execution_id
    }
}

/// 通用历史存储的查询词汇闭集。 / Closed query vocabulary for generic history storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransactionHistoryQueryKind {
    Newest,
    OldestRetentionTerminal,
    OldestReconcilable,
}

/// 一个修订的记录查询。 / One revision-fenced record lookup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionHistoryRecordSnapshot {
    index: TransactionHistoryIndex,
    record: Option<TransactionExecutionRecord>,
}

impl TransactionHistoryRecordSnapshot {
    pub const fn new(
        index: TransactionHistoryIndex,
        record: Option<TransactionExecutionRecord>,
    ) -> Self {
        Self { index, record }
    }
    pub const fn index(&self) -> TransactionHistoryIndex {
        self.index
    }
    pub const fn record(&self) -> Option<&TransactionExecutionRecord> {
        self.record.as_ref()
    }
    pub fn into_record(self) -> Option<TransactionExecutionRecord> {
        self.record
    }
}

/// 最多来自一个确切商店修订版的公共记录页面。 / At most one public page of records from one exact store revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionHistoryRecordBatch {
    index: TransactionHistoryIndex,
    records: Vec<TransactionExecutionRecord>,
    has_more: bool,
}

impl TransactionHistoryRecordBatch {
    pub fn try_new(
        index: TransactionHistoryIndex,
        records: Vec<TransactionExecutionRecord>,
        has_more: bool,
    ) -> ContractResult<Self> {
        if records.len() > MAX_TRANSACTION_HISTORY_PAGE_SIZE
            || records.len() > index.record_count()
            || (records.is_empty() && has_more)
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史查询批次无效",
            ));
        }
        let ids = records
            .iter()
            .map(TransactionExecutionRecord::execution_id)
            .collect::<BTreeSet<_>>();
        if ids.len() != records.len() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史查询批次包含重复 executionId",
            ));
        }
        Ok(Self {
            index,
            records,
            has_more,
        })
    }
    pub const fn index(&self) -> TransactionHistoryIndex {
        self.index
    }
    pub fn records(&self) -> &[TransactionExecutionRecord] {
        &self.records
    }
    pub const fn has_more(&self) -> bool {
        self.has_more
    }
}

/// 一次原子修正过渡。 删除和不插入变得可见 下一个总索引，或者它们都没有。
/// One atomic revision transition. Deletes and upserts become visible with the
/// next aggregate index or none of them do.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionHistoryMutation {
    expected_revision: u64,
    next_index: TransactionHistoryIndex,
    deletes: Vec<TransactionExecutionId>,
    upserts: Vec<TransactionExecutionRecord>,
}

impl TransactionHistoryMutation {
    pub fn try_new(
        expected_revision: u64,
        next_index: TransactionHistoryIndex,
        deletes: Vec<TransactionExecutionId>,
        upserts: Vec<TransactionExecutionRecord>,
    ) -> ContractResult<Self> {
        if next_index.revision()
            != expected_revision.checked_add(1).ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::InvalidState,
                    "通用交易历史 revision 已耗尽",
                )
            })?
            || deletes.len() > MAX_TRANSACTION_HISTORY_RECORDS
            || upserts.len() > MAX_TRANSACTION_HISTORY_PAGE_SIZE
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史 mutation 形状无效",
            ));
        }
        let delete_ids = deletes.iter().copied().collect::<BTreeSet<_>>();
        let upsert_ids = upserts
            .iter()
            .map(TransactionExecutionRecord::execution_id)
            .collect::<BTreeSet<_>>();
        if delete_ids.len() != deletes.len()
            || upsert_ids.len() != upserts.len()
            || !delete_ids.is_disjoint(&upsert_ids)
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "通用交易历史 mutation executionId 重复或冲突",
            ));
        }
        Ok(Self {
            expected_revision,
            next_index,
            deletes,
            upserts,
        })
    }
    pub const fn expected_revision(&self) -> u64 {
        self.expected_revision
    }
    pub const fn next_index(&self) -> TransactionHistoryIndex {
        self.next_index
    }
    pub fn deletes(&self) -> &[TransactionExecutionId] {
        &self.deletes
    }
    pub fn upserts(&self) -> &[TransactionExecutionRecord] {
        &self.upserts
    }
}

/// 定向真机交易诊断只输出编译期阶段名与耗时，不接收账户、签名或错误描述。 / The directional real machine transaction diagnosis only outputs the stage name and time consumption of the compilation period, and does not receive accounts, signatures or error descriptions.
/// 默认关闭；诊断进程显式启用后，失败和取消也由作用域析构记录，避免漏掉慢阶段。 / Closed by default; after the diagnostic process is explicitly enabled, failure and cancellation are also deconstructed and recorded by the scope to avoid missing the slow stage.
pub(crate) mod diagnostic {
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    pub(crate) struct Span {
        stage: &'static str,
        started: Option<Instant>,
        completed: bool,
    }

    pub(crate) fn event(stage: &'static str) {
        if enabled() {
            eprintln!("CITIZENSDK_TX_DIAG at_ms={} stage={stage}", timestamp());
        }
    }

    fn enabled() -> bool {
        std::env::var_os("CITIZENSDK_TRANSACTION_DIAGNOSTICS").as_deref()
            == Some(std::ffi::OsStr::new("1"))
    }

    fn timestamp() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_millis())
    }

    /// 记录已有阶段的耗时，保持原记录格式。 / Record the time consumption of the existing stage and maintain the original record format.
    pub(crate) fn elapsed(stage: &'static str, elapsed: std::time::Duration) {
        if enabled() {
            let at_ms = timestamp();
            eprintln!(
                "CITIZENSDK_TX_DIAG at_ms={at_ms} stage={stage} elapsed_us={}",
                elapsed.as_micros()
            );
        }
    }

    impl Span {
        pub(crate) fn start(stage: &'static str) -> Self {
            let started = enabled().then(Instant::now);
            if started.is_some() {
                event(stage);
            }
            Self {
                stage,
                started,
                completed: false,
            }
        }

        pub(crate) fn finish(mut self) {
            self.completed = true;
        }
    }

    impl Drop for Span {
        fn drop(&mut self) {
            if let Some(started) = self.started {
                eprintln!(
                    "CITIZENSDK_TX_DIAG at_ms={} stage={} elapsed_us={} completed={}",
                    timestamp(),
                    self.stage,
                    started.elapsed().as_micros(),
                    self.completed
                );
            }
        }
    }
}

#[cfg(feature = "chain")]
pub mod execution;
#[cfg(feature = "chain")]
pub(crate) mod history;
#[cfg(feature = "chain")]
pub(crate) mod prepare;
#[cfg(feature = "chain")]
pub mod outcome;

#[cfg(test)]
mod build_tests {
    //! 验证永久交易签名载荷的账户、nonce、Runtime和链身份绑定。 / Verify the account, nonce, Runtime and chain identity binding of the permanent transaction signature load.

    use crate::chain::AccountId32;
    use crate::chain::AccountNonce;
    use crate::chain::ChainIdentity;
    use crate::error::ContractResult;
    use crate::chain::Hash32;
    use crate::transaction::ImmortalSigningPayload;
    use crate::chain::RuntimeContext;
    use crate::chain::RuntimeVersion;
    use crate::transaction::SignedExtrinsic;
    use crate::transaction::SignedTransactionBuild;
    use crate::sign::Sr25519PublicKey;
    use crate::sign::Sr25519Signature;
    use crate::chain::VerifiedBlockRef;

    fn value_or_panic<T>(result: ContractResult<T>) -> T {
        result.unwrap_or_else(|error| panic!("合同调用失败: {error}"))
    }

    fn valid_payload() -> ImmortalSigningPayload {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        let best = VerifiedBlockRef::best(Hash32::from_bytes([7; 32]), 51);
        let account_id = AccountId32::from_bytes([8; 32]);
        let runtime = value_or_panic(RuntimeContext::try_new(
            best,
            RuntimeVersion::new(42, 7),
            vec![0x6d, 0x65, 0x74, 0x61],
        ));
        let nonce = value_or_panic(AccountNonce::try_new(&identity, best, account_id, 9));
        value_or_panic(ImmortalSigningPayload::try_new(
            &identity,
            &runtime,
            nonce,
            account_id,
            Sr25519PublicKey::from_bytes(account_id.into_bytes()),
            vec![4, 0],
            vec![0xaa, 0xbb],
        ))
    }

    #[test]
    fn signing_payload_binds_account_nonce_runtime_and_genesis() {
        let payload = valid_payload();
        assert_eq!(payload.block().number(), 51);
        assert_eq!(payload.runtime_version().spec_version(), 42);
        assert_eq!(payload.runtime_version().transaction_version(), 7);
        assert_eq!(
            payload.genesis_hash(),
            crate::chain::assets::network("CN").unwrap().config.identity().clone().genesis_hash()
        );
        assert_eq!(
            payload.signer_account_id(),
            AccountId32::from_bytes([8; 32])
        );
        assert_eq!(payload.signer_public_key().as_bytes(), &[8; 32]);
        assert_eq!(payload.nonce(), 9);
        assert_eq!(payload.call_data(), &[4, 0]);
        assert_eq!(payload.signing_message(), &[0xaa, 0xbb]);
    }

    #[test]
    fn signing_payload_rejects_cross_block_cross_account_and_wrong_network() {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        let best = VerifiedBlockRef::best(Hash32::from_bytes([7; 32]), 51);
        let other_best = VerifiedBlockRef::best(Hash32::from_bytes([9; 32]), 52);
        let account_id = AccountId32::from_bytes([8; 32]);
        let runtime = value_or_panic(RuntimeContext::try_new(
            best,
            RuntimeVersion::new(42, 7),
            vec![1],
        ));
        let other_nonce = value_or_panic(AccountNonce::try_new(&identity, other_best, account_id, 0));
        assert!(ImmortalSigningPayload::try_new(
            &identity,
            &runtime,
            other_nonce,
            account_id,
            Sr25519PublicKey::from_bytes([8; 32]),
            vec![4, 0],
            vec![1],
        )
        .is_err());

        let nonce = value_or_panic(AccountNonce::try_new(&identity, best, account_id, 0));
        assert!(ImmortalSigningPayload::try_new(
            &identity,
            &runtime,
            nonce,
            account_id,
            Sr25519PublicKey::from_bytes([1; 32]),
            vec![4, 0],
            vec![1],
        )
        .is_err());

        let wrong = value_or_panic(ChainIdentity::try_new(
            "test-chain",
            "test-chain",
            Hash32::from_bytes([0; 32]),
        ));
        let nonce = value_or_panic(AccountNonce::try_new(&identity, best, account_id, 0));
        assert!(ImmortalSigningPayload::try_new(
            &wrong,
            &runtime,
            nonce,
            account_id,
            Sr25519PublicKey::from_bytes([8; 32]),
            vec![4, 0],
            vec![1],
        )
        .is_err());
    }

    #[test]
    fn signed_build_exposes_only_public_trace_signature_and_extrinsic() {
        let build = SignedTransactionBuild::new(
            valid_payload(),
            Sr25519Signature::from_bytes([3; 64]),
            value_or_panic(SignedExtrinsic::try_new(vec![0x04, 0x84, 0x01])),
        );
        assert_eq!(build.payload().nonce(), 9);
        assert_eq!(build.signature().as_bytes(), &[3; 64]);
        assert_eq!(build.extrinsic().as_bytes(), &[0x04, 0x84, 0x01]);
    }

    #[test]
    fn pq_payload_keeps_account_id_and_real_public_key_separate() {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        let best = VerifiedBlockRef::best(Hash32::from_bytes([7; 32]), 51);
        let public = mldsa::public_key(&[7; 32]);
        let account_id = AccountId32::from_bytes(mldsa::account_id(&public));
        let runtime = value_or_panic(RuntimeContext::try_new(
            best,
            RuntimeVersion::new(42, 7),
            vec![1],
        ));
        let nonce = value_or_panic(AccountNonce::try_new(&identity, best, account_id, 9));
        let payload = value_or_panic(ImmortalSigningPayload::try_new(
            &identity,
            &runtime,
            nonce,
            account_id,
            public.clone(),
            vec![4, 0],
            vec![1],
        ));

        assert_eq!(payload.signer_account_id(), account_id);
        assert_eq!(payload.signer_public_key().as_bytes(), public.0.as_slice());
        assert_eq!(
            payload.signer_public_key().as_bytes().len(),
            mldsa::PUBLIC_KEY_BYTES
        );
        assert_eq!(
            payload.signer_public_key().account_id(),
            account_id.into_bytes()
        );

        // 完整公钥必须派生到目标账户，不能用另一把 PQ 公钥代替。 / The complete public key must be derived to the target account and cannot be replaced by another PQ public key.
        assert!(ImmortalSigningPayload::try_new(
            &identity,
            &runtime,
            nonce,
            account_id,
            mldsa::public_key(&[8; 32]),
            vec![4, 0],
            vec![1],
        )
        .is_err());
    }
}

#[cfg(test)]
mod history_tests {
    //! Transaction history 的条数与持久化资源预算合同。 / The number of transactions history and the persistent resource budget contract.

    use crate::sign::blake2_256;
    use crate::chain::AccountId32;
    use crate::chain::ChainIdentity;
    use crate::error::ContractErrorCode;
    use crate::chain::Hash32;
    use crate::transaction::HistoryTransactionStatus;
    use crate::chain::RuntimeVersion;
    use crate::transaction::SignedExtrinsic;
    use crate::transaction::TransactionExecutionId;
    use crate::transaction::TransactionExecutionRecord;
    use crate::transaction::TransactionHistoryIndex;
    use crate::chain::VerifiedBlockRef;
    use crate::transaction::MAX_TRANSACTION_CALL_DATA_BYTES;
    use crate::transaction::MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES;
    use crate::transaction::MAX_TRANSACTION_HISTORY_RECORDS;
    use crate::transaction::MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES;

    fn execution(index: usize, maximum_sized: bool) -> TransactionExecutionRecord {
        let ordinal = u128::try_from(index + 1).expect("execution ordinal");
        let call_data = if maximum_sized {
            vec![0x41; MAX_TRANSACTION_CALL_DATA_BYTES]
        } else {
            vec![u8::try_from(index % 251).expect("call marker")]
        };
        let call_data_hash = Hash32::from_bytes(blake2_256(&call_data).expect("callData hash"));
        let signed_bytes = if maximum_sized {
            MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES
        } else {
            1
        };
        let mut transaction_hash = [0_u8; 32];
        transaction_hash[..16].copy_from_slice(&ordinal.to_le_bytes());
        TransactionExecutionRecord::try_new(
            TransactionExecutionId::try_new(ordinal.to_le_bytes()).expect("execution id"),
            AccountId32::from_bytes([0x11; 32]),
            call_data_hash,
            call_data,
            Hash32::from_bytes(transaction_hash),
            SignedExtrinsic::try_new(vec![0x84; signed_bytes]).expect("signed extrinsic"),
            VerifiedBlockRef::best(Hash32::from_bytes([0x41; 32]), 2),
            RuntimeVersion::new(1, 1),
            crate::chain::assets::network("CN").unwrap().config.identity().clone().genesis_hash(),
            u64::try_from(index).expect("nonce"),
            HistoryTransactionStatus::Pending,
            u64::try_from(index + 1).expect("created timestamp"),
            u64::try_from(index + 1).expect("updated timestamp"),
        )
        .expect("execution")
    }

    #[test]
    fn four_thousand_ninety_six_small_records_remain_valid() {
        let weight = execution(0, false).durable_weight_bytes();
        let index = TransactionHistoryIndex::try_new(
            1,
            MAX_TRANSACTION_HISTORY_RECORDS,
            weight * MAX_TRANSACTION_HISTORY_RECORDS,
            MAX_TRANSACTION_HISTORY_RECORDS,
            weight * MAX_TRANSACTION_HISTORY_RECORDS,
        )
        .expect("small history index at count limit");
        assert_eq!(index.record_count(), MAX_TRANSACTION_HISTORY_RECORDS);
        assert!(index.durable_weight_bytes() <= MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES);
    }

    #[test]
    fn aggregate_weight_rejects_before_the_host_record_limit() {
        let record_weight = execution(0, true).durable_weight_bytes();
        let fitting =
            TransactionHistoryIndex::try_new(1, 15, record_weight * 15, 15, record_weight * 15)
                .expect("15 maximum-sized records fit durable budget");
        assert!(fitting.durable_weight_bytes() <= MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES);

        let rejected =
            TransactionHistoryIndex::try_new(1, 16, record_weight * 16, 16, record_weight * 16)
                .err()
                .unwrap_or_else(|| panic!("16 maximum-sized records must fail admission"));
        assert_eq!(rejected.code(), ContractErrorCode::InvalidArgument);
    }
}

#[cfg(test)]
mod prepare_tests {
    //! 验证不透明调用、公开准备摘要和持久执行的单调状态合同。 / Verify the monotonous state contracts of non-transparent calls, public preparation summaries and persistent execution.

    use crate::sign::blake2_256;
    use crate::chain::AccountId32;
    use crate::transaction::ExecutionConclusion;
    use crate::chain::Hash32;
    use crate::transaction::HistoryTransactionStatus;
    use crate::transaction::OpaqueTransactionCall;
    use crate::transaction::PreparedTransactionSummary;
    use crate::chain::RuntimeVersion;
    use crate::transaction::SignedExtrinsic;
    use crate::transaction::TransactionExecutionId;
    use crate::transaction::TransactionExecutionRecord;
    use crate::transaction::TransactionHistoryIndex;
    use crate::transaction::TransactionHistoryMutation;
    use crate::transaction::TransactionPreparationId;
    use crate::chain::VerifiedBlockRef;
    use crate::transaction::MAX_TRANSACTION_CALL_DATA_BYTES;

    #[test]
    fn opaque_call_is_bounded_and_hashes_exact_bytes() {
        assert!(OpaqueTransactionCall::try_new(Vec::new()).is_err());
        assert!(OpaqueTransactionCall::try_new(vec![0; MAX_TRANSACTION_CALL_DATA_BYTES + 1]).is_err());
        let call = OpaqueTransactionCall::try_new(vec![4, 0, 7])
            .unwrap_or_else(|error| panic!("opaque call failed: {error}"));
        assert_eq!(call.as_bytes(), &[4, 0, 7]);
        assert_ne!(
            call.hash()
                .unwrap_or_else(|error| panic!("hash failed: {error}")),
            Hash32::from_bytes([0; 32])
        );
    }

    #[test]
    fn summary_accepts_only_best_block_and_exposes_no_payload() {
        let id = TransactionPreparationId::try_new([7; 16])
            .unwrap_or_else(|error| panic!("id failed: {error}"));
        assert!(TransactionPreparationId::try_new([0; 16]).is_err());
        let account = AccountId32::from_bytes([8; 32]);
        let best = VerifiedBlockRef::best(Hash32::from_bytes([9; 32]), 10);
        let summary = PreparedTransactionSummary::try_new(
            id,
            account,
            Hash32::from_bytes([11; 32]),
            best,
            RuntimeVersion::new(12, 13),
            14,
        )
        .unwrap_or_else(|error| panic!("summary failed: {error}"));
        assert_eq!(summary.preparation_id(), id);
        assert_eq!(summary.source_account_id(), account);
        assert_eq!(summary.best_block(), best);
        assert_eq!(summary.runtime_version(), RuntimeVersion::new(12, 13));
        assert_eq!(summary.nonce(), 14);
        assert!(PreparedTransactionSummary::try_new(
            id,
            account,
            Hash32::from_bytes([11; 32]),
            VerifiedBlockRef::finalized(Hash32::from_bytes([9; 32]), 10),
            RuntimeVersion::new(12, 13),
            14,
        )
        .is_err());
    }

    #[test]
    fn durable_generic_execution_binds_exact_opaque_authorization_and_monotonic_status() {
        assert!(TransactionExecutionId::try_new([0; 16]).is_err());
        let id = TransactionExecutionId::try_new([1; 16])
            .unwrap_or_else(|error| panic!("execution id failed: {error}"));
        let call_data = vec![4, 0, 7];
        let call_hash = Hash32::from_bytes(
            blake2_256(&call_data).unwrap_or_else(|error| panic!("call hash failed: {error}")),
        );
        let best = VerifiedBlockRef::best(Hash32::from_bytes([2; 32]), 3);
        let record = TransactionExecutionRecord::try_new(
            id,
            AccountId32::from_bytes([4; 32]),
            call_hash,
            call_data.clone(),
            Hash32::from_bytes([5; 32]),
            SignedExtrinsic::try_new(vec![8, 4, 0, 7])
                .unwrap_or_else(|error| panic!("extrinsic failed: {error}")),
            best,
            RuntimeVersion::new(6, 7),
            Hash32::from_bytes([8; 32]),
            9,
            HistoryTransactionStatus::Pending,
            10,
            10,
        )
        .unwrap_or_else(|error| panic!("record failed: {error}"));
        assert_eq!(record.call_data(), call_data);
        assert_eq!(record.call_data_hash(), call_hash);
        assert!(TransactionExecutionRecord::try_new(
            id,
            record.account_id(),
            Hash32::from_bytes([0; 32]),
            call_data,
            record.transaction_hash(),
            record.signed_extrinsic().clone(),
            best,
            record.runtime_version(),
            record.genesis_hash(),
            record.nonce(),
            HistoryTransactionStatus::Pending,
            10,
            10,
        )
        .is_err());

        let finalized = record
            .try_with_status(
                HistoryTransactionStatus::Execution(ExecutionConclusion::Success {
                    block: VerifiedBlockRef::finalized(Hash32::from_bytes([11; 32]), 12),
                    extrinsic_index: 1,
                }),
                13,
            )
            .unwrap_or_else(|error| panic!("terminal transition failed: {error}"));
        assert!(finalized
            .try_with_status(HistoryTransactionStatus::Pending, 14)
            .is_err());
    }

    #[test]
    fn durable_generic_mutation_rejects_duplicate_or_conflicting_execution_ids() {
        let record = execution_record([1; 16], [2; 32]);
        let index = TransactionHistoryIndex::try_new(
            1,
            1,
            record.durable_weight_bytes(),
            1,
            record.durable_weight_bytes(),
        )
        .expect("index");
        assert!(TransactionHistoryMutation::try_new(
            0,
            index,
            Vec::new(),
            vec![record.clone(), record.clone()],
        )
        .is_err());

        assert!(TransactionHistoryMutation::try_new(
            0,
            index,
            vec![record.execution_id()],
            vec![record],
        )
        .is_err());
    }

    fn execution_record(id: [u8; 16], transaction_hash: [u8; 32]) -> TransactionExecutionRecord {
        let call_data = vec![4, 0];
        let call_hash = Hash32::from_bytes(
            blake2_256(&call_data).unwrap_or_else(|error| panic!("call hash failed: {error}")),
        );
        TransactionExecutionRecord::try_new(
            TransactionExecutionId::try_new(id)
                .unwrap_or_else(|error| panic!("execution id failed: {error}")),
            AccountId32::from_bytes([6; 32]),
            call_hash,
            call_data,
            Hash32::from_bytes(transaction_hash),
            SignedExtrinsic::try_new(vec![4, 1])
                .unwrap_or_else(|error| panic!("extrinsic failed: {error}")),
            VerifiedBlockRef::best(Hash32::from_bytes([7; 32]), 8),
            RuntimeVersion::new(9, 10),
            Hash32::from_bytes([11; 32]),
            12,
            HistoryTransactionStatus::Pending,
            13,
            13,
        )
        .unwrap_or_else(|error| panic!("record failed: {error}"))
    }
}
