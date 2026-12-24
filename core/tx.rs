//! 定义交易准备、执行和历史事实，提供交易功能模块入口。 / Define transaction preparation, execution and historical facts, and provide the entrance to the transaction function module.

#![deny(unsafe_code)]

// 统一交易提交、签名构建、准备身份及执行结果的类型化声明。 / Unified transaction submission, signature construction, preparation of identity and typified declaration of execution results.

use crate::chain::AccountId32;
use crate::chain::AccountNonce;
use ::runtime::extrinsic::AccountPublicKey;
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
    Invalid { reason: String },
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

    pub(crate) fn finalized_inclusion(&self) -> Option<VerifiedBlockRef> {
        match self {
            Self::InBlock { block }
            | Self::Execution(ExecutionConclusion::Success { block, .. })
            | Self::Execution(ExecutionConclusion::Failed { block, .. }) if block.is_finalized() => {
                Some(*block)
            }
            _ => None,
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
            (Self::InBlock { block }, _) if block.is_finalized() => {
                next.is_chain_terminal() && next.finalized_inclusion() == Some(*block)
            }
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
    use std::cell::Cell;
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    #[derive(Clone, Copy)]
    struct RequestTrace {
        request_id: u64,
        transfer_id: [u8; 16],
    }

    thread_local! {
        static REQUEST: Cell<Option<RequestTrace>> = const { Cell::new(None) };
    }

    // The ABI worker drives both confirmation and execution on the calling thread.
    #[cfg(feature = "transactions")]
    pub(crate) fn with_request<T>(request_id: u64, transfer_id: [u8; 16], run: impl FnOnce() -> T) -> T {
        struct Restore(Option<RequestTrace>);
        impl Drop for Restore {
            fn drop(&mut self) {
                REQUEST.set(self.0);
            }
        }
        let _restore = Restore(REQUEST.replace(Some(RequestTrace { request_id, transfer_id })));
        run()
    }

    pub(crate) struct Span {
        stage: &'static str,
        started: Option<Instant>,
        completed: bool,
        trace: Option<RequestTrace>,
        subject: String,
    }

    fn record(stage: &'static str, trace: Option<RequestTrace>, fields: std::fmt::Arguments<'_>) {
        let now = wall_clock_micros();
        if let Some(trace) = trace {
            emit(format_args!(
                "CITIZENSDK_TX_DIAG at_ms={} at_us={now} stage={stage} request_id={} transfer_id=0x{} {fields}",
                now / 1_000, trace.request_id, hex::encode(trace.transfer_id),
            ));
        } else {
            emit(format_args!("CITIZENSDK_TX_DIAG at_ms={} at_us={now} stage={stage} {fields}", now / 1_000));
        }
    }

    pub(crate) fn point(stage: &'static str, fields: std::fmt::Arguments<'_>) {
        if enabled() {
            record(stage, REQUEST.get(), fields);
        }
    }

    pub(crate) fn in_request() -> bool {
        REQUEST.get().is_some()
    }

    pub(crate) fn event(stage: &'static str) {
        point(stage, format_args!(""));
    }

    pub(crate) async fn measure<T, E>(
        stage: &'static str, call: impl std::future::Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        Span::start(stage).observe(call).await
    }

    pub(crate) fn chain_event(stage: &'static str, fields: std::fmt::Arguments<'_>) {
        emit(format_args!(
            "CITIZENSDK_CHAIN_DIAG at_us={} stage={stage} {fields}",
            wall_clock_micros()
        ));
    }

    pub(crate) fn wall_clock_micros() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_micros())
    }

    #[cfg(not(target_os = "android"))]
    pub(crate) fn enabled() -> bool {
        std::env::var_os("CITIZENSDK_TRANSACTION_DIAGNOSTICS").as_deref()
            == Some(std::ffi::OsStr::new("1"))
    }

    #[cfg(target_os = "android")]
    const ANDROID_TAG: &std::ffi::CStr = c"CitizenSdkTx";

    #[cfg(target_os = "android")]
    const ANDROID_DEBUG: std::ffi::c_int = 3;

    #[cfg(target_os = "android")]
    #[allow(unsafe_code)]
    #[link(name = "log")]
    extern "C" {
        fn __android_log_is_loggable(
            priority: std::ffi::c_int,
            tag: *const std::ffi::c_char,
            default_priority: std::ffi::c_int,
        ) -> std::ffi::c_int;
        fn __android_log_write(
            priority: std::ffi::c_int,
            tag: *const std::ffi::c_char,
            text: *const std::ffi::c_char,
        ) -> std::ffi::c_int;
    }

    #[cfg(target_os = "android")]
    #[allow(unsafe_code)]
    pub(crate) fn enabled() -> bool {
        // Android 默认仅记录 INFO 及以上级别，设备可临时打开指定日志标签。
        unsafe { __android_log_is_loggable(ANDROID_DEBUG, ANDROID_TAG.as_ptr(), 4) != 0 }
    }

    #[cfg(not(target_os = "android"))]
    fn emit(message: std::fmt::Arguments<'_>) {
        eprintln!("{message}");
    }

    #[cfg(target_os = "android")]
    #[allow(unsafe_code)]
    fn emit(message: std::fmt::Arguments<'_>) {
        if let Ok(message) = std::ffi::CString::new(message.to_string()) {
            // 两个指针在同步 liblog 调用返回前都有效。
            unsafe { __android_log_write(ANDROID_DEBUG, ANDROID_TAG.as_ptr(), message.as_ptr()) };
        }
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
            emit(format_args!(
                "CITIZENSDK_TX_DIAG at_ms={at_ms} stage={stage} elapsed_us={}",
                elapsed.as_micros()
            ));
        }
    }

    impl Span {
        pub(crate) fn start(stage: &'static str) -> Self {
            Self::subject(stage, String::new)
        }

        pub(crate) fn subject(stage: &'static str, subject: impl FnOnce() -> String) -> Self {
            let started = enabled().then(Instant::now);
            let trace = REQUEST.get();
            let subject = started.map_or_else(String::new, |_| subject());
            if started.is_some() {
                record(stage, trace, format_args!("phase=start {subject}"));
            }
            Self { stage, started, completed: false, trace, subject }
        }

        pub(crate) async fn observe<T, E>(self, call: impl std::future::Future<Output = Result<T, E>>) -> Result<T, E> {
            let result = call.await;
            if result.is_ok() {
                self.finish();
            }
            result
        }

        pub(crate) fn finish(mut self) {
            self.completed = true;
        }
    }

    impl Drop for Span {
        fn drop(&mut self) {
            if let Some(started) = self.started {
                record(self.stage, self.trace, format_args!(
                    "phase=end elapsed_us={} completed={} {}",
                    started.elapsed().as_micros(), self.completed, self.subject,
                ));
            }
        }
    }
}

#[cfg(feature = "chain")]
pub mod execution {
    //! 先持久化待发交易，再提交并核验准确终态，协调取消和错误。 / First, make the pending transaction persistent, and then submit and verify the accurate final state, and coordinate the cancellation and error.

    use std::sync::Arc;

    use crate::error::ContractErrorCode;
    use crate::transaction::ExecutionConclusion;
    use crate::transaction::ExtrinsicWatchEvent;
    use crate::chain::Hash32;
    use crate::transaction::HistoryTransactionStatus;
    use crate::transaction::SignedExtrinsic;
    use crate::transaction::TransactionExecutionCompleted;
    use crate::transaction::TransactionExecutionId;
    use crate::transaction::TransactionExecutionResolution;
    use crate::chain::VerifiedChainClient;
    use futures::StreamExt;

    use crate::engine::MonitorCancellation;
    use crate::error::EngineError;
    use crate::chain::codec::SYSTEM_EVENTS_STORAGE_KEY;
    use crate::transaction::history::TransactionHistoryService;
    use crate::transaction::outcome::verify_transaction_outcome;
    use crate::transaction::outcome::TransactionEvidence;

    /// 取消进行中的交易执行。宿主已开始的写入仍会完成。
    ///
    /// 已输入的商店写入始终允许返回。 取消可以防止以后 广播，仅中断提供商读取/观看投票，并且从不删除持久事实。
    /// Store writes already entered are always allowed to return. Cancellation prevents a later
    /// broadcast, interrupts only provider reads/watch polling, and never deletes durable facts.
    #[derive(Clone, Debug, Default)]
    pub struct TransactionExecutionCancellation {
        signal: Arc<MonitorCancellation>,
    }

    impl TransactionExecutionCancellation {
        pub fn cancel(&self) {
            self.signal.cancel();
        }

        /// ABI在无效回扫后决定保留会话时读取同一个真实执行取消信号。 / ABI reads the same real execution cancellation signal when it decides to keep the session after invalid backsweeping.
        pub fn is_cancelled(&self) -> bool {
            self.signal.is_cancelled()
        }

        pub(crate) fn ensure_active(&self) -> Result<(), EngineError> {
            if self.signal.is_cancelled() {
                Err(cancelled())
            } else {
                Ok(())
            }
        }

        async fn provider<T>(
            &self,
            future: impl std::future::Future<Output = T>,
        ) -> Result<T, EngineError> {
            let mut future = std::pin::pin!(future);
            std::future::poll_fn(|context| {
                if self.signal.poll_cancelled(context).is_ready() {
                    return std::task::Poll::Ready(Err(cancelled()));
                }
                future.as_mut().poll(context).map(Ok)
            })
            .await
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn persist_submit_and_verify_exact(
        chain: &dyn VerifiedChainClient,
        history: &TransactionHistoryService,
        execution_id: TransactionExecutionId,
        source: crate::chain::AccountId32,
        call_data_hash: Hash32,
        call_data: Vec<u8>,
        prepared_block: crate::chain::VerifiedBlockRef,
        runtime_context: crate::chain::RuntimeContext,
        genesis_hash: Hash32,
        nonce: u64,
        signed_extrinsic: SignedExtrinsic,
        cancellation: Option<&TransactionExecutionCancellation>,
        notify: Option<&(dyn Fn() + Sync)>,
    ) -> Result<TransactionExecutionCompleted, EngineError> {
        let _watching = history.watch_execution(execution_id)?;
        let execution_span = crate::transaction::diagnostic::Span::start("submit_and_observe");
        let persist_span = crate::transaction::diagnostic::Span::start("persist_before_broadcast");
        ensure_active(cancellation)?;
        let transaction_hash =
            crate::transaction::outcome::signed_extrinsic_hash(&runtime_context, &signed_extrinsic)?;
        if crate::transaction::diagnostic::enabled() {
            crate::transaction::diagnostic::point("signed_transaction", format_args!(
                "execution_id=0x{} tx_hash=0x{}", hex::encode(execution_id.as_bytes()), hex::encode(transaction_hash.as_bytes()),
            ));
        }
        history
            .record_execution_before_broadcast(
                execution_id,
                source,
                call_data_hash,
                call_data,
                transaction_hash,
                signed_extrinsic.clone(),
                prepared_block,
                runtime_context.version(),
                genesis_hash,
                nonce,
            )
            .await?;
        // 已经进入的存储调用必须在本检查前排空。在此处取消会保留准确授权的持久状态，同时保证本请求绝不进入 provider。
        // A store call already entered is drained before this check. Cancellation here leaves the
        // exact authorization durable but guarantees that this request never reaches the provider.
        ensure_active(cancellation)?;
        let (_, durable) = history.require_execution_snapshot(execution_id).await?;
        ensure_active(cancellation)?;
        if durable.account_id() != source
            || durable.call_data_hash() != call_data_hash
            || durable.transaction_hash() != transaction_hash
            || durable.signed_extrinsic() != &signed_extrinsic
            || !matches!(durable.status(), HistoryTransactionStatus::Pending)
        {
            return Err(integrity("通用交易 CAS 写后回读与待广播授权不一致"));
        }

        persist_span.finish();
        if let Some(notify) = notify {
            notify();
        }
        crate::transaction::diagnostic::event("watch_open");
        let mut watch = chain.watch_extrinsic(signed_extrinsic.clone());
        loop {
            let next = match cancellation {
                Some(token) => token.provider(watch.next()).await?,
                None => watch.next().await,
            };
            let Some(item) = next else { break };
            let item = item?;
            // 闭集事件名不携带区块、节点、账户或原始错误文本。 / The closed set of event names contains no blocks, nodes, accounts, or raw error text.
            crate::transaction::diagnostic::event(match &item {
                ExtrinsicWatchEvent::Ready => "watch_ready",
                ExtrinsicWatchEvent::Broadcast { .. } => "watch_broadcast",
                ExtrinsicWatchEvent::Future => "watch_future",
                ExtrinsicWatchEvent::InBlock { .. } => "watch_in_block",
                ExtrinsicWatchEvent::Invalid { .. } => "watch_invalid",
                ExtrinsicWatchEvent::Usurped { .. } => "watch_usurped",
                ExtrinsicWatchEvent::Finalized { .. } => "watch_finalized",
                _ => "watch_other",
            });
            match item {
                ExtrinsicWatchEvent::Ready
                | ExtrinsicWatchEvent::Broadcast { .. }
                | ExtrinsicWatchEvent::Future => {}
                ExtrinsicWatchEvent::InBlock { block } => {
                    history
                        .update_execution_status(
                            execution_id,
                            HistoryTransactionStatus::InBlock { block },
                        )
                        .await?;
                    ensure_active(cancellation)?;
                }
                event @ (ExtrinsicWatchEvent::Invalid { .. } | ExtrinsicWatchEvent::Usurped { .. }) => {
                    let (reason, replacement_hash) = match event {
                        ExtrinsicWatchEvent::Invalid { reason } => (reason.to_owned(), None),
                        ExtrinsicWatchEvent::Usurped { replacement_hash } => {
                            ("usurped".to_owned(), Some(replacement_hash))
                        }
                        _ => unreachable!(),
                    };
                    history
                        .update_execution_status(
                            execution_id,
                            HistoryTransactionStatus::try_pool_rejected_with_replacement(
                                reason.clone(),
                                replacement_hash,
                            )?,
                        )
                        .await?;
                    execution_span.finish();
                    return Ok(TransactionExecutionCompleted::new(
                        execution_id,
                        source,
                        call_data_hash,
                        transaction_hash,
                        TransactionExecutionResolution::PoolRejected {
                            reason,
                            replacement_hash,
                        },
                    ));
                }
                ExtrinsicWatchEvent::Finalized { block } => {
                    let proof_span = crate::transaction::diagnostic::Span::start("finalized_proof");
                    // 已观察到原交易入块，先持久化，恢复时禁止再次广播。
                    history.update_execution_status(
                        execution_id, HistoryTransactionStatus::InBlock { block: block.verified() },
                    ).await?;
                    let ancestry_span = crate::transaction::diagnostic::Span::start("finalized_ancestry");
                    let canonical = match provider(
                        cancellation,
                        chain.resolve_finalized_block(block.hash(), block.number()),
                    ).await? {
                        Ok(canonical) => { ancestry_span.finish(); canonical }
                        Err(error) if error.code() == ContractErrorCode::Network => {
                            drop(ancestry_span);
                            crate::transaction::diagnostic::event("finalized_ancestry_pending");
                            drop(watch);
                            if let Some(conclusion) = provider(cancellation,
                                history.wait_for_finalized_execution(execution_id, transaction_hash, block),
                            ).await?? {
                                return Ok(TransactionExecutionCompleted::new(
                                    execution_id, source, call_data_hash, transaction_hash,
                                    TransactionExecutionResolution::Finalized(conclusion),
                                ));
                            }
                            return Err(EngineError::contract(ContractErrorCode::Network,
                                "transaction_receipt_pending:finalized_ancestry"));
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if canonical != block {
                        return Err(integrity("provider finalized block 与 canonical 锚不一致"));
                    }
                    if crate::transaction::diagnostic::enabled() {
                        crate::transaction::diagnostic::point("finalized_anchor", format_args!(
                            "execution_id=0x{} tx_hash=0x{} block_height={} block_hash=0x{}",
                            hex::encode(execution_id.as_bytes()), hex::encode(transaction_hash.as_bytes()),
                            canonical.number(), hex::encode(canonical.hash().as_bytes()),
                        ));
                    }
                    history
                        .update_execution_status(
                            execution_id,
                            HistoryTransactionStatus::InBlock { block: canonical.verified() },
                        )
                        .await?;
                    ensure_active(cancellation)?;
                    let runtime_span = crate::transaction::diagnostic::Span::start("foreground_finalized_runtime");
                    let runtime = provider(cancellation, chain.get_finalized_runtime_context_at(canonical)).await?;
                    if runtime.is_ok() {
                        runtime_span.finish();
                    } else {
                        drop(runtime_span);
                    }
                    let conclusion = match runtime {
                        Ok(runtime) => {
                            use crate::transaction::diagnostic;
                            let body = diagnostic::measure("foreground_finalized_body", async {
                                Ok::<_, EngineError>(provider(cancellation, chain.get_finalized_block_extrinsics_at(canonical)).await??)
                            }).await?;
                            let events = diagnostic::measure("foreground_system_events", async {
                                Ok::<_, EngineError>(provider(cancellation, chain.get_finalized_storage_at(
                                    canonical, SYSTEM_EVENTS_STORAGE_KEY.to_vec(),
                                )).await??)
                            }).await?;
                            let conclusion = verify_transaction_outcome(TransactionEvidence {
                                block: canonical.verified(),
                                runtime_context: &runtime,
                                signed_extrinsic: &signed_extrinsic,
                                submitted_hash: transaction_hash,
                                block_extrinsics: &body,
                                system_events: events.as_deref(),
                            });
                            if !matches!(
                                conclusion,
                                ExecutionConclusion::Success { .. } | ExecutionConclusion::Failed { .. }
                            ) {
                                return Err(EngineError::contract(
                                    ContractErrorCode::Unavailable,
                                    "finalized 块尚未形成同 index Runtime 执行证明；保留待核验",
                                ));
                            }
                            history
                                .update_execution_status(
                                    execution_id,
                                    HistoryTransactionStatus::Execution(conclusion.clone()),
                                )
                                .await?;
                            proof_span.finish();
                            conclusion
                        }
                        Err(error) if error.code() == ContractErrorCode::Network => {
                            crate::transaction::diagnostic::point("foreground_proof_error",
                                format_args!("code=15 stage=Provider"),
                            );
                            drop(proof_span);
                            drop(watch);
                            let recovery_span = crate::transaction::diagnostic::Span::start(
                                "finalized_proof_recovery",
                            );
                            let recovered = provider(
                                cancellation,
                                history.wait_for_finalized_execution(
                                    execution_id, transaction_hash, canonical,
                                ),
                            )
                            .await??
                            .ok_or(error)?;
                            recovery_span.finish();
                            recovered
                        }
                        Err(error) => return Err(error.into()),
                    };
                    ensure_active(cancellation)?;
                    execution_span.finish();
                    return Ok(TransactionExecutionCompleted::new(
                        execution_id,
                        source,
                        call_data_hash,
                        transaction_hash,
                        TransactionExecutionResolution::Finalized(conclusion),
                    ));
                }
                ExtrinsicWatchEvent::Retracted { .. }
                | ExtrinsicWatchEvent::FinalityTimeout { .. }
                | ExtrinsicWatchEvent::Dropped => {
                    return Err(EngineError::contract(
                        ContractErrorCode::Network,
                        "交易观察在明确终态前中断；持久 Pending/InBlock 保留",
                    ));
                }
            }
        }
        Err(EngineError::contract(
            ContractErrorCode::Network,
            "交易观察流在明确终态前结束；持久 Pending/InBlock 保留",
        ))
    }

    fn ensure_active(
        cancellation: Option<&TransactionExecutionCancellation>,
    ) -> Result<(), EngineError> {
        cancellation.map_or(Ok(()), TransactionExecutionCancellation::ensure_active)
    }

    async fn provider<T>(
        cancellation: Option<&TransactionExecutionCancellation>,
        future: impl std::future::Future<Output = T>,
    ) -> Result<T, EngineError> {
        match cancellation {
            Some(token) => token.provider(future).await,
            None => Ok(future.await),
        }
    }

    fn cancelled() -> EngineError {
        EngineError::Cancelled
    }

    fn integrity(message: &str) -> EngineError {
        EngineError::contract(ContractErrorCode::Integrity, message)
    }

    #[cfg(test)]
    mod tests {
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
    }
}
#[cfg(feature = "chain")]
pub(crate) use crate::history;
#[cfg(feature = "chain")]
pub(crate) mod prepare {
    //! 将不透明RuntimeCall绑定准确链上下文，构造并登记不可变待签交易。 / Bind the opaque RuntimeCall to the exact chain context, and construct and register the immutiable pending transactions.

    use std::collections::HashMap;

    use crate::chain::AccountId32;
    use crate::chain::AccountNonce;
    use crate::chain::AccountNonceSource;
    use crate::chain::ChainIdentity;

    use ::runtime::extrinsic::AccountPublicKey;
    use crate::sign::AccountSignature;
    use crate::error::ContractErrorCode;
    use crate::chain::Hash32;
    use crate::transaction::ImmortalSigningPayload;
    use crate::transaction::OpaqueTransactionCall;
    use crate::transaction::PreparedTransactionSummary;
    use crate::chain::RuntimeContext;
    use crate::transaction::SignedExtrinsic;
    use crate::transaction::SignedTransactionBuild;
    use crate::sign::SigningIntent;
    use crate::sign::SigningTransform;
    use crate::transaction::TransactionExecutionRecord;
    use crate::transaction::TransactionPreparationId;
    use crate::chain::VerifiedChainClient;
    use crate::transaction::MAX_PREPARED_TRANSACTIONS;
    use subxt_core::ext::codec::Compact;
    use subxt_core::ext::codec::Decode;
    use zeroize::Zeroize;
    use zeroize::Zeroizing;

    use crate::chain::account::verified_identity;
    use crate::chain::account::verified_runtime_context;
    use crate::error::EngineError;
    use crate::chain::codec::signed_extension_identifiers;
    use crate::chain::codec::validate_opaque_runtime_call;
    use crate::chain::codec::decode_metadata_strict;

    /// 永远不能投射到语言绑定中的引擎拥有的材料。 / Engine-owned material that must never be projected into language bindings.
    pub(crate) struct PreparedTransaction {
        summary: PreparedTransactionSummary,
        identity: ChainIdentity,
        runtime_context: RuntimeContext,
        nonce: AccountNonce,
        call_data: Zeroizing<Vec<u8>>,
        full_signing_payload: Zeroizing<Vec<u8>>,
        extension_bytes: Vec<u8>,
        pq_registered: bool,
        signed_extensions: Vec<String>,
        generation: u64,
        /// 仅自助换绑持有签名前的公开目录；不进入签名、ABI或持久交易格式。 / Only self-service bind the public directory before holding the signature; do not enter the signature, ABI or persistent transaction format.
        rebind_wallet: Option<crate::wallet::WalletStateSnapshot>,
    }

    impl core::fmt::Debug for PreparedTransaction {
        fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            formatter
                .debug_struct("PreparedTransaction")
                .field("summary", &self.summary)
                .field("signed_extensions", &self.signed_extensions)
                .field("generation", &self.generation)
                .finish_non_exhaustive()
        }
    }

    impl PreparedTransaction {
        /// 用真实 metadata 识别自助换绑；SCALE 仍由官方 Decode 完整消费。 / Use real metadata to identify self-service binding; SCALE is still completely consumed by the official Decode.
        pub(crate) fn rebind_parameters(
            &self,
        ) -> Result<Option<(Vec<u8>, Option<AccountId32>)>, EngineError> {
            let metadata = decode_metadata_strict(self.runtime_context.metadata())?;
            let bytes = self.call_data();
            let Some(pallet) = metadata.pallet_by_index(bytes[0]) else {
                return Ok(None);
            };
            let Some(call) = pallet.call_variant_by_index(bytes[1]) else {
                return Ok(None);
            };
            if pallet.name() != "Identity" {
                return Ok(None);
            }
            let mut remaining = &bytes[2..];
            let invalid = |error: subxt_core::ext::codec::Error| EngineError::InvalidMetadata(error.to_string());
            let (cid, slot, expires_at, target) = match call.name.as_str() {
                "self_rebind_cid_account_id" => {
                    let (cid, slot, expires_at, _) =
                        <(Vec<u8>, u8, u64, Vec<u8>)>::decode(&mut remaining).map_err(invalid)?;
                    (cid, slot, expires_at, None)
                }
                "dual_rebind_cid_account_id" => {
                    let (cid, slot, target, expires_at, _) =
                        <(Vec<u8>, u8, [u8; 32], u64, Vec<u8>)>::decode(&mut remaining).map_err(invalid)?;
                    (cid, slot, expires_at, Some(AccountId32::from_bytes(target)))
                }
                _ => return Ok(None),
            };
            if !remaining.is_empty() || cid.is_empty() || cid.len() > 32 || slot > 2
                || expires_at == 0
                || !call.fields.iter().any(|field| field.name.as_deref() == Some("expires_at"))
            {
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "自助换绑参数不完整",
                ));
            }
            Ok((slot == 0).then_some((cid, target)))
        }

        pub(crate) fn register_parameters(&self) -> Result<Option<(Vec<u8>, [[u8; 32]; 2])>, EngineError> {
            let metadata = decode_metadata_strict(self.runtime_context.metadata())?;
            let bytes = self.call_data();
            let Some(pallet) = metadata.pallet_by_index(bytes[0]).filter(|pallet| pallet.name() == "Identity") else {
                return Ok(None);
            };
            if !pallet.call_variant_by_index(bytes[1]).is_some_and(|call| call.name == "self_occupy_cid") {
                return Ok(None);
            }
            let mut pending = &bytes[2..];
            let (cid, backups, _, _) = <(Vec<u8>, [[u8; 32]; 2], u64, [Vec<u8>; 2])>::decode(&mut pending)
                .map_err(|error| EngineError::InvalidMetadata(error.to_string()))?;
            if !pending.is_empty() || cid.is_empty() || backups[0] == backups[1] {
                return Err(EngineError::contract(ContractErrorCode::Integrity, "三账户注册载荷不完整"));
            }
            Ok(Some((cid, backups)))
        }

        pub(crate) fn freeze_rebind_wallet(
            &mut self,
            wallet: crate::wallet::WalletStateSnapshot,
        ) {
            self.rebind_wallet = Some(wallet);
        }

        pub(crate) fn rebind_wallet(&self) -> Option<&crate::wallet::WalletStateSnapshot> {
            self.rebind_wallet.as_ref()
        }

        pub(crate) const fn summary(&self) -> PreparedTransactionSummary {
            self.summary
        }

        pub(crate) const fn generation(&self) -> u64 {
            self.generation
        }

        pub(crate) fn external_action(&self) -> Result<u16, EngineError> {
            let indices = self.call_data.get(..2).ok_or_else(|| {
                EngineError::contract(
                    ContractErrorCode::Integrity,
                    "RuntimeCall 缺少 pallet/call 索引",
                )
            })?;
            Ok(u16::from_be_bytes([indices[0], indices[1]]))
        }

        pub(crate) fn signing_intent(&self) -> Result<SigningIntent, EngineError> {
            Ok(SigningIntent::try_new(
                self.summary.source_account_id(),
                self.full_signing_payload.to_vec(),
                SigningTransform::SubstrateSigningPayload,
            )?)
        }

        pub(crate) fn call_data(&self) -> &[u8] {
            &self.call_data
        }
        /// 在签名器确定使用 sr 或 PQ 前，预留足够的交易历史容量。 / Reserve enough transaction history capacity before the signer determines the use of sr or PQ.
        pub(crate) fn signed_extrinsic_len(&self) -> usize {
            self.call_data.len()
                + self.extension_bytes.len()
                + ::runtime::mldsa::PUBLIC_KEY_BYTES
                + ::runtime::mldsa::SIGNATURE_BYTES
                + 40
        }
        pub(crate) const fn identity(&self) -> &ChainIdentity {
            &self.identity
        }
        pub(crate) const fn runtime_context(&self) -> &RuntimeContext {
            &self.runtime_context
        }
        pub(crate) const fn nonce(&self) -> AccountNonce {
            self.nonce
        }

        /// 核对签名账户与冻结消息后，完成热签或冷签交易组装。 / After checking the signed account and the frozen message, complete the hot signature or cold signature transaction assembly.
        pub(crate) fn complete_with_signature(
            self,

            signature: AccountSignature,
        ) -> Result<SignedTransactionBuild, EngineError> {
            let signer_account_id = self.summary.source_account_id();
            let message = crate::sign::signing_message_for_account(
                self.summary.source_account_id(),
                &self.full_signing_payload,
                &SigningTransform::SubstrateSigningPayload,
                signature.algorithm(),
            )?;
            if !crate::sign::verify(signer_account_id, &message, signature.clone())? {
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "transaction signature 与冻结 signer message/source 不一致",
                ));
            }
            self.finish(signature)
        }

        fn finish(self, signature: AccountSignature) -> Result<SignedTransactionBuild, EngineError> {
            let account = self.summary.source_account_id().into_bytes();
            let message = crate::sign::signing_message_for_account(
                self.summary.source_account_id(),
                &self.full_signing_payload,
                &SigningTransform::SubstrateSigningPayload,
                signature.algorithm(),
            )?;
            let proof = match &signature {
                AccountSignature::Sr25519(value) => ::runtime::extrinsic::Proof::Sr25519 {
                    account,
                    signature: *value.as_bytes(),
                },
                AccountSignature::Mldsa65(value) => {
                    ::runtime::extrinsic::transaction_proof(account, &value.0, &value.1, self.pq_registered)
                }
            };
            let encoded = ::runtime::extrinsic::encode_transaction(&proof, &self.extension_bytes, &self.call_data);
            let extrinsic = SignedExtrinsic::try_new(encoded)?;
            let signer_public_key = match &signature {
                AccountSignature::Sr25519(_) => AccountPublicKey::Sr25519(account),
                AccountSignature::Mldsa65(value) => AccountPublicKey::from(value.0.clone()),
            };
            let payload = ImmortalSigningPayload::try_new(
                &self.identity,
                &self.runtime_context,
                self.nonce,
                self.summary.source_account_id(),
                signer_public_key,
                self.call_data.to_vec(),
                message,
            )?;
            Ok(SignedTransactionBuild::new(payload, signature, extrinsic))
        }
    }

    impl Drop for PreparedTransaction {
        fn drop(&mut self) {
            self.signed_extensions.zeroize();
        }
    }

    #[derive(Debug, Default)]
    pub(crate) struct PreparedTransactionRegistry {
        sources: HashMap<AccountId32, TransactionPreparationId>,
        entries: HashMap<TransactionPreparationId, PreparedTransaction>,
    }

    impl PreparedTransactionRegistry {
        pub(crate) fn rebind_wallet(
            &self,
            id: TransactionPreparationId,
        ) -> Option<crate::wallet::WalletStateSnapshot> {
            self.entries
                .get(&id)
                .and_then(|prepared| prepared.rebind_wallet().cloned())
        }

        pub(crate) fn reserve(
            &mut self,
            source: AccountId32,
        ) -> Result<TransactionPreparationId, EngineError> {
            if self.sources.contains_key(&source) {
                return Err(EngineError::contract(
                    ContractErrorCode::Conflict,
                    "同一 source 已有在途或可消费的 transaction preparation",
                ));
            }
            if self.sources.len() >= MAX_PREPARED_TRANSACTIONS {
                return Err(EngineError::contract(
                    ContractErrorCode::Conflict,
                    "transaction preparation registry 已达到 256 项上限",
                ));
            }
            for _ in 0..32 {
                let mut bytes = [0_u8; 16];
                getrandom::fill(&mut bytes).map_err(|_| {
                    EngineError::contract(
                        ContractErrorCode::Unavailable,
                        "操作系统随机源无法生成 transaction preparation id",
                    )
                })?;
                let Ok(id) = TransactionPreparationId::try_new(bytes) else {
                    continue;
                };
                if !self.entries.contains_key(&id) && !self.sources.values().any(|value| *value == id) {
                    self.sources.insert(source, id);
                    return Ok(id);
                }
            }
            Err(EngineError::contract(
                ContractErrorCode::Internal,
                "transaction preparation id 随机碰撞次数超限",
            ))
        }

        pub(crate) fn commit(
            &mut self,
            source: AccountId32,
            id: TransactionPreparationId,
            prepared: PreparedTransaction,
        ) -> Result<PreparedTransactionSummary, EngineError> {
            if self.sources.get(&source) != Some(&id)
                || prepared.summary().preparation_id() != id
                || prepared.summary().source_account_id() != source
            {
                return Err(EngineError::contract(
                    ContractErrorCode::Conflict,
                    "transaction preparation reservation 已失效",
                ));
            }
            let summary = prepared.summary();
            if self.entries.insert(id, prepared).is_some() {
                return Err(EngineError::contract(
                    ContractErrorCode::Internal,
                    "transaction preparation id 发生 registry 冲突",
                ));
            }
            Ok(summary)
        }

        pub(crate) fn cancel(&mut self, id: TransactionPreparationId) -> Option<PreparedTransaction> {
            let source = self
                .sources
                .iter()
                .find_map(|(source, candidate)| (*candidate == id).then_some(*source));
            if let Some(source) = source {
                self.sources.remove(&source);
            }
            self.entries.remove(&id)
        }

        /// 将唯一的准备值转入执行，同时保留来源的 single-flight（同一时刻仅一项执行）准入门。 / Move the only prepared value into execution while keeping its source single-flight gate.
        pub(crate) fn claim(&mut self, id: TransactionPreparationId) -> Option<PreparedTransaction> {
            self.entries.remove(&id)
        }

        pub(crate) fn finish(&mut self, source: AccountId32, id: TransactionPreparationId) {
            if self.sources.get(&source) == Some(&id) {
                self.sources.remove(&source);
            }
        }

        pub(crate) fn release_reservation(
            &mut self,
            source: AccountId32,
            id: TransactionPreparationId,
        ) {
            if self.sources.get(&source) == Some(&id) && !self.entries.contains_key(&id) {
                self.sources.remove(&source);
            }
        }

        pub(crate) fn clear(&mut self) {
            self.entries.clear();
            self.sources.clear();
        }
    }

    /// 构造一项准确且未签名的交易准备资源，不接触任何钱包秘密。 / Build one exact, unsigned transaction preparation without touching any wallet secret.
    pub(crate) async fn build_prepared_transaction(
        chain_client: &dyn VerifiedChainClient,
        nonce_source: &dyn AccountNonceSource,
        preparation_id: TransactionPreparationId,
        generation: u64,
        source_account_id: AccountId32,
        call: OpaqueTransactionCall,
    ) -> Result<PreparedTransaction, EngineError> {
        let preparation_span = crate::transaction::diagnostic::Span::start("prepare_build");
        let identity = verified_identity(chain_client).await?;
        let best_span = crate::transaction::diagnostic::Span::start("prepare_best");
        let best = chain_client.get_best_head().await?;
        best_span.finish();
        let runtime_span = crate::transaction::diagnostic::Span::start("prepare_runtime");
        let runtime_context = verified_runtime_context(chain_client, best).await?;
        runtime_span.finish();
        let prepared = build_prepared_transaction_at(
            chain_client, nonce_source, preparation_id, generation, source_account_id,
            call, identity, runtime_context, None,
        ).await?;
        preparation_span.finish();
        Ok(prepared)
    }

    pub(crate) async fn build_prepared_transaction_at(
        chain_client: &dyn VerifiedChainClient,
        nonce_source: &dyn AccountNonceSource,
        preparation_id: TransactionPreparationId,
        generation: u64,
        source_account_id: AccountId32,
        call: OpaqueTransactionCall,
        identity: ChainIdentity,
        runtime_context: RuntimeContext,
        registered: Option<bool>,
    ) -> Result<PreparedTransaction, EngineError> {
        let best = runtime_context.block();
        let metadata_span = crate::transaction::diagnostic::Span::start("prepare_metadata_decode");
        let metadata = decode_metadata_strict(runtime_context.metadata())?;
        validate_opaque_runtime_call(&metadata, &call)?;
        metadata_span.finish();

        let nonce_span = crate::transaction::diagnostic::Span::start("prepare_nonce");
        let nonce = nonce_source
            .account_next_index(source_account_id, best)
            .await?;
        nonce_span.finish();
        if nonce.account_id() != source_account_id || nonce.best_block() != best {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "AccountNonceSource 返回了不同账户或不同 best 块的 nonce",
            ));
        }
        let payload_span = crate::transaction::diagnostic::Span::start("prepare_signing_payload");
        crate::chain::codec::native_extensions(&metadata)?;
        let pq_registered = match registered {
            Some(value) => value,
            None => {
                let key = ::runtime::extrinsic::pq_public_key_storage_key(source_account_id.as_bytes()).to_vec();
                let finalized = chain_client.get_finalized_head().await?;
                chain_client.get_finalized_storage_at(finalized, key).await?.is_some()
            }
        };
        let extensions = signed_extension_identifiers(&metadata);
        let (extension_bytes, implicit) = crate::chain::codec::native_extension_bytes(
            &metadata,
            identity.genesis_hash().into_bytes(),
            runtime_context.version().spec_version(),
            runtime_context.version().transaction_version(),
            nonce.value(),
        )?;
        let mut full_signing_payload = call.as_bytes().to_vec();
        full_signing_payload.extend_from_slice(&extension_bytes);
        full_signing_payload.extend_from_slice(&implicit);
        let summary = PreparedTransactionSummary::try_new(
            preparation_id,
            source_account_id,
            call.hash()?,
            best,
            runtime_context.version(),
            nonce.value(),
        )?;
        let prepared = PreparedTransaction {
            summary,
            identity,
            runtime_context,
            nonce,
            call_data: Zeroizing::new(call.into_bytes()),
            full_signing_payload: Zeroizing::new(full_signing_payload),
            extension_bytes,
            pq_registered,
            signed_extensions: extensions,
            generation,
            rebind_wallet: None,
        };
        payload_span.finish();
        Ok(prepared)
    }

    /// 根据不透明调用和准确的当前 Runtime，重建已持久化的通用授权。 / Reconstruct a persisted generic authorization from its opaque call and exact current runtime.
    ///
    /// 恢复流程绝不重新签名；本检查确认已存账户、调用、nonce、Runtime、签名及完整编码 extrinsic 与最初授权字节完全一致，之后才允许调用方重新提交这些字节。
    /// Recovery never signs again. This check proves that the stored account, call, nonce, runtime,
    /// signature and complete encoded extrinsic are the same bytes originally authorized before the
    /// caller is allowed to resubmit those bytes.
    pub(crate) async fn validate_persisted_transaction_execution(
        record: &TransactionExecutionRecord,
        identity: &ChainIdentity,
        runtime_context: &RuntimeContext,
        chain: &dyn VerifiedChainClient,
    ) -> Result<(), EngineError> {
        if identity.genesis_hash() != record.genesis_hash()
            || runtime_context.version() != record.runtime_version()
            || record.call_data_hash()
                != Hash32::from_bytes(crate::sign::blake2_256(record.call_data())?)
        {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "通用交易恢复的 chain/runtime/callData 身份不一致",
            ));
        }
        let metadata = decode_metadata_strict(runtime_context.metadata())?;
        validate_opaque_runtime_call(
            &metadata,
            &OpaqueTransactionCall::try_new(record.call_data().to_vec())?,
        )?;
        let (explicit, implicit) = crate::chain::codec::native_extension_bytes(
            &metadata,
            identity.genesis_hash().into_bytes(),
            runtime_context.version().spec_version(),
            runtime_context.version().transaction_version(),
            record.nonce(),
        )?;
        let mut body = record.signed_extrinsic().as_bytes();
        let declared = Compact::<u32>::decode(&mut body)
            .map_err(|e| EngineError::InvalidMetadata(e.to_string()))?
            .0 as usize;
        if declared != body.len() || !body.starts_with(&[0x45, ::runtime::extrinsic::EXTENSION_VERSION]) {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "恢复交易不符合唯一 V5 合同",
            ));
        }
        let proof = ::runtime::extrinsic::Proof::decode(&mut &body[2..])
            .map_err(|e| EngineError::InvalidMetadata(e.to_string()))?;
        let account = record.account_id().into_bytes();
        let implication = ::runtime::extrinsic::transaction_implication(record.call_data(), &explicit, &implicit);
        let message = ::runtime::extrinsic::transaction_message(&account, &implication);
        let valid = match &proof {
            ::runtime::extrinsic::Proof::Sr25519 {
                account: signer,
                signature,
            } => {
                *signer == account
                    && crate::sign::verify(
                        record.account_id(),
                        &message,
                        AccountSignature::from_bytes(*signature),
                    )?
            }
            ::runtime::extrinsic::Proof::First {
                account: signer,
                public,
                signature,
            } => {
                *signer == account
                    && ::runtime::mldsa::verify_account_signature(&account, public, &message, signature)
            }
            ::runtime::extrinsic::Proof::Stored {
                account: signer,
                signature,
            } => {
                let key = ::runtime::extrinsic::pq_public_key_storage_key(&account).to_vec();
                let bytes = chain
                    .get_storage_at(runtime_context.block(), key)
                    .await?
                    .ok_or_else(|| {
                        EngineError::contract(ContractErrorCode::Integrity, "缺少已登记 PQ 公钥")
                    })?;
                let mut remaining = bytes.as_slice();
                let public = ::runtime::mldsa::PublicKey::decode(&mut remaining)
                    .map_err(|e| EngineError::InvalidMetadata(e.to_string()))?;
                remaining.is_empty()
                    && *signer == account
                    && ::runtime::mldsa::verify_account_signature(&account, &public, &message, signature)
            }
        };
        if !valid
            || ::runtime::extrinsic::encode_transaction(&proof, &explicit, record.call_data())
                != record.signed_extrinsic().as_bytes()
        {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "恢复交易的账户、调用、nonce 或签名不一致",
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        //! 以实际Runtime向量验证交易准备、认证绑定、并发及篡改拒绝。 / Verify transaction preparation, authentication binding, concurrency and tampering rejection with the actual Runtime vector.

        use super::*;
        use subxt_core::ext::codec::{Decode, Encode};

        #[test]
        fn sdk_v16_messages_and_both_pq_envelopes_match_actual_frame_runtime() {
            let fixture: serde_json::Value =
                serde_json::from_str(crate::fixtures::FIXTURE_MLDSA_JSON).unwrap();
            let bytes = |name: &str| hex::decode(fixture[name].as_str().unwrap()).unwrap();
            let metadata = decode_metadata_strict(&bytes("metadata")).unwrap();
            let genesis: [u8; 32] = bytes("genesis").try_into().unwrap();
            let (explicit, implicit) =
                crate::chain::codec::native_extension_bytes(&metadata, genesis, 0, 0, 7).unwrap();
            assert_eq!(explicit, bytes("extensions"));
            let call = bytes("call");
            let mut review = call.clone();
            review.extend_from_slice(&explicit);
            review.extend_from_slice(&implicit);
            assert_eq!(review, bytes("review"));
            let child: [u8; 32] = bytes("child").try_into().unwrap();
            let public = ::runtime::mldsa::public_key(&child);
            let account = ::runtime::mldsa::account_id(&public);
            assert_eq!(account.as_slice(), bytes("account"));
            let message = ::runtime::extrinsic::review_message(&account, &review);
            assert_eq!(message.as_slice(), bytes("message"));
            let signature = ::runtime::mldsa::sign(&child, &message).unwrap();
            let first = ::runtime::extrinsic::Proof::First {
                account,
                public,
                signature: signature.clone(),
            };
            let stored = ::runtime::extrinsic::Proof::Stored { account, signature };
            assert_eq!(
                ::runtime::extrinsic::encode_transaction(&first, &explicit, &call),
                bytes("first")
            );
            assert_eq!(
                ::runtime::extrinsic::encode_transaction(&stored, &explicit, &call),
                bytes("stored")
            );
            let sr_account: [u8; 32] = bytes("sr_account").try_into().unwrap();
            let sr_signature: [u8; 64] = bytes("sr_signature").try_into().unwrap();
            let sr = ::runtime::extrinsic::Proof::Sr25519 {
                account: sr_account,
                signature: sr_signature,
            };
            assert_eq!(
                ::runtime::extrinsic::encode_transaction(&sr, &explicit, &call),
                bytes("sr_extrinsic")
            );
            assert!(crate::sign::verify(
                crate::chain::AccountId32::from_bytes(sr_account),
                &::runtime::extrinsic::review_message(&sr_account, &review),
                crate::sign::AccountSignature::from_bytes(sr_signature)
            )
            .unwrap());
        }

        #[test]
        fn registry_is_single_flight_per_source_and_bounded_across_sources() {
            let mut registry = PreparedTransactionRegistry::default();
            let first_source = AccountId32::from_bytes([1; 32]);
            let first = registry.reserve(first_source).expect("first reservation");
            assert_contract_code(
                registry.reserve(first_source).unwrap_err(),
                ContractErrorCode::Conflict,
            );
            registry.release_reservation(first_source, first);
            assert!(registry.reserve(first_source).is_ok());

            let mut bounded = PreparedTransactionRegistry::default();
            for index in 0..MAX_PREPARED_TRANSACTIONS {
                let mut source = [0_u8; 32];
                source[..8].copy_from_slice(&(index as u64 + 1).to_le_bytes());
                bounded
                    .reserve(AccountId32::from_bytes(source))
                    .expect("capacity reservation");
            }
            assert_contract_code(
                bounded
                    .reserve(AccountId32::from_bytes([0xff; 32]))
                    .unwrap_err(),
                ContractErrorCode::Conflict,
            );
        }

        fn assert_contract_code(error: EngineError, expected: ContractErrorCode) {
            match error {
                EngineError::Contract(error) => assert_eq!(error.code(), expected),
                other => panic!("expected contract error {expected:?}, got {other:?}"),
            }
        }

        #[test]
        fn v5_persisted_transactions_revalidate_authentication_and_reject_tampering() {
            use {crate::chain::AccountId32, crate::chain::ChainIdentity, crate::chain::ExportedChainState, crate::chain::FinalizedBlockRef, crate::chain::Hash32, crate::chain::RuntimeContext, crate::chain::RuntimeVersion, crate::chain::StateImportReceipt, crate::chain::VerifiedBlockRef, crate::chain::VerifiedChainClient, crate::transaction::ExtrinsicWatchEvent, crate::transaction::SignedExtrinsic, crate::transaction::SubmittedExtrinsic, crate::transaction::TransactionExecutionId, crate::transaction::HistoryTransactionStatus, crate::transaction::TransactionExecutionRecord, crate::ContractFuture, crate::ContractStream};
            use futures::executor::block_on;
            struct KeyClient {
                block: VerifiedBlockRef,
                key: Vec<u8>,
                public: Option<Vec<u8>>,
            }
            fn unused<T>() -> ContractFuture<'static, T> {
                Box::pin(async { panic!("unexpected provider call") })
            }
            impl VerifiedChainClient for KeyClient {
                fn identity(&self) -> ContractFuture<'_, ChainIdentity> {
                    unused()
                }
                fn get_best_head(&self) -> ContractFuture<'_, VerifiedBlockRef> {
                    unused()
                }
                fn get_finalized_head(&self) -> ContractFuture<'_, FinalizedBlockRef> {
                    unused()
                }
                fn get_runtime_context_at(
                    &self,
                    _: VerifiedBlockRef,
                ) -> ContractFuture<'_, RuntimeContext> {
                    unused()
                }
                fn get_storage_at(
                    &self,
                    block: VerifiedBlockRef,
                    key: Vec<u8>,
                ) -> ContractFuture<'_, Option<Vec<u8>>> {
                    assert_eq!(block, self.block);
                    assert_eq!(key, self.key);
                    Box::pin(async { Ok(self.public.clone()) })
                }
                fn get_storage_batch_at(
                    &self,
                    _: VerifiedBlockRef,
                    _: Vec<Vec<u8>>,
                ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>> {
                    unused()
                }
                fn get_block_extrinsics_at(&self, _: VerifiedBlockRef) -> ContractFuture<'_, Vec<Vec<u8>>> {
                    unused()
                }
                fn submit_extrinsic(&self, _: SignedExtrinsic) -> ContractFuture<'_, SubmittedExtrinsic> {
                    unused()
                }
                fn watch_extrinsic(&self, _: SignedExtrinsic) -> ContractStream<'_, ExtrinsicWatchEvent> {
                    Box::pin(futures::stream::empty())
                }
                fn export_state(&self) -> ContractFuture<'_, ExportedChainState> {
                    unused()
                }
                fn import_state(&self, _: ExportedChainState) -> ContractFuture<'_, StateImportReceipt> {
                    unused()
                }
            }
            block_on(async {
                let fixture: serde_json::Value =
                    serde_json::from_str(crate::fixtures::FIXTURE_MLDSA_JSON).unwrap();
                let bytes = |name: &str| hex::decode(fixture[name].as_str().unwrap()).unwrap();
                let block = VerifiedBlockRef::best(Hash32::from_bytes([0x41; 32]), 2);
                let context =
                    RuntimeContext::try_new(block, RuntimeVersion::new(0, 0), bytes("metadata")).unwrap();
                let identity = ChainIdentity::try_new(
                    "test-chain", "test-chain", Hash32::from_bytes(bytes("genesis").try_into().unwrap())
                ).unwrap();
                let account: [u8; 32] = bytes("account").try_into().unwrap();
                decode_metadata_strict(context.metadata()).expect("测试元数据必须可完整解码");
                let key = ::runtime::extrinsic::pq_public_key_storage_key(&account).to_vec();
                let public = ::runtime::mldsa::public_key(&[7; 32]).encode();
                let mut client = KeyClient {
                    block,
                    key,
                    public: Some(public),
                };
                let record = |extrinsic: Vec<u8>, nonce: u64| {
                    let mut body = extrinsic.as_slice();
                    let _ = Compact::<u32>::decode(&mut body).unwrap();
                    let proof = ::runtime::extrinsic::Proof::decode(&mut &body[2..]).unwrap();
                    let signer = match proof {
                        ::runtime::extrinsic::Proof::Sr25519 { account, .. }
                        | ::runtime::extrinsic::Proof::First { account, .. }
                        | ::runtime::extrinsic::Proof::Stored { account, .. } => account,
                    };
                    let call = bytes("call");
                    TransactionExecutionRecord::try_new(
                        TransactionExecutionId::try_new([1; 16]).unwrap(),
                        AccountId32::from_bytes(signer),
                        Hash32::from_bytes(crate::sign::blake2_256(&call).unwrap()),
                        call,
                        Hash32::from_bytes(crate::sign::blake2_256(&extrinsic).unwrap()),
                        SignedExtrinsic::try_new(extrinsic).unwrap(),
                        block,
                        context.version(),
                        identity.genesis_hash(),
                        nonce,
                        HistoryTransactionStatus::Pending,
                        1,
                        1,
                    )
                    .unwrap()
                };
                for kind in ["first", "stored", "sr_extrinsic"] {
                    let good = record(bytes(kind), 7);
                    validate_persisted_transaction_execution(&good, &identity, &context, &client)
                        .await
                        .unwrap();
                    let wrong_nonce = record(bytes(kind), 8);
                    assert!(validate_persisted_transaction_execution(
                        &wrong_nonce,
                        &identity,
                        &context,
                        &client
                    )
                    .await
                    .is_err());
                    let mut bad = bytes(kind);
                    bad[60] ^= 1;
                    assert!(validate_persisted_transaction_execution(
                        &record(bad, 7),
                        &identity,
                        &context,
                        &client
                    )
                    .await
                    .is_err());
                }
                client.public = None;
                assert!(validate_persisted_transaction_execution(
                    &record(bytes("stored"), 7),
                    &identity,
                    &context,
                    &client
                )
                .await
                .is_err());
            });
        }

        #[test]
        fn self_rebind_parameters_and_catalog_remain_instance_owned_and_single_use() {
            use crate::wallet::model::{citizen_cc58_address, ColdWalletAccount, WalletState};
            use crate::wallet::WalletStateSnapshot;
            let candidate = crate::fixtures::candidate_identity_metadata();
            let using_candidate = candidate.is_some();
            let metadata = candidate.unwrap_or_else(|| {
                let bytes = hex::decode(crate::fixtures::FIXTURE_REVIVE_HEX.trim().trim_start_matches("0x")).unwrap();
                let mut historical = frame_metadata::RuntimeMetadataPrefixed::decode(&mut bytes.as_slice()).unwrap();
                let frame_metadata::RuntimeMetadata::V15(metadata) = &mut historical.1 else {
                    panic!("V15 fixture")
                };
                let identity = metadata.pallets.iter_mut().find(|pallet| pallet.index == 10).unwrap();
                identity.name = "Identity".into();
                if let Some(storage) = &mut identity.storage {
                    storage.prefix = "Identity".into();
                }
                historical.encode()
            });
            let old = AccountId32::from_bytes([0xa1; 32]);
            let target = AccountId32::from_bytes([0xb2; 32]);
            let wallet = WalletState::try_from_catalog_parts(
                7,
                None,
                vec![
                    ColdWalletAccount::try_new(1, old, citizen_cc58_address(old, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()), "原账户", 0).unwrap(),
                    ColdWalletAccount::try_new(2, target, citizen_cc58_address(target, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()), "新账户", 0)
                        .unwrap(),
                ],
                vec![old, target],
                3,
                None,
                None,
                Vec::new(),
            )
            .unwrap();
            let snapshot = WalletStateSnapshot::from_state(&wallet).unwrap();
            for expires_at in [0u64, 100] {
                let call = [
                    vec![10, 9],
                    (b"CN583-CTZN2-763721825-2026".to_vec(), 0u8, expires_at, vec![1u8; 64]).encode(),
                ].concat();
                let mut registry = PreparedTransactionRegistry::default();
                let id = registry.reserve(target).unwrap();
                let block = crate::chain::VerifiedBlockRef::best(Hash32::from_bytes([3; 32]), 42);
                let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
                let mut prepared = PreparedTransaction {
                    summary: PreparedTransactionSummary::try_new(
                        id,
                        target,
                        OpaqueTransactionCall::try_new(call.clone())
                            .unwrap()
                            .hash()
                            .unwrap(),
                        block,
                        crate::chain::RuntimeVersion::new(0, 0),
                        1,
                    )
                    .unwrap(),
                    identity: identity.clone(),
                    runtime_context: RuntimeContext::try_new(
                        block,
                        crate::chain::RuntimeVersion::new(0, 0),
                        metadata.clone(),
                    )
                    .unwrap(),
                    nonce: AccountNonce::try_new(&identity, block, target, 1).unwrap(),
                    call_data: Zeroizing::new(call),
                    full_signing_payload: Zeroizing::new(Vec::new()),
                    extension_bytes: Vec::new(),
                    pq_registered: false,
                    signed_extensions: Vec::new(),
                    generation: 1,
                    rebind_wallet: None,
                };
                if !using_candidate || expires_at == 0 {
                    assert!(prepared.rebind_parameters().is_err());
                } else {
                    assert_eq!(
                        prepared.rebind_parameters().unwrap(),
                        Some((b"CN583-CTZN2-763721825-2026".to_vec(), None))
                    );
                }
                if expires_at == 0 {
                    continue;
                }
                prepared.freeze_rebind_wallet(snapshot.clone());
                registry.commit(target, id, prepared).unwrap();
                let claimed = registry.claim(id).unwrap();
                assert_eq!(claimed.rebind_wallet().unwrap(), &snapshot);
                assert!(registry.claim(id).is_none());
                assert_eq!(snapshot.ordered_account_ids(), &[old, target]);
            }
        }
    }
}
#[cfg(feature = "chain")]
pub mod outcome {
    //! 核验交易证据与原签名交易摘要，生成可信执行结论。 / Verify the transaction evidence and the original signed transaction summary to generate a credible execution conclusion.

    use crate::chain::blake2b;
    use crate::transaction::DispatchFailure;
    use crate::transaction::ExecutionConclusion;
    use crate::chain::Hash32;
    use crate::transaction::ModuleDispatchFailure;
    use crate::chain::RuntimeContext;
    use crate::transaction::SignedExtrinsic;
    use crate::transaction::UnverifiedReason;
    use crate::chain::VerifiedBlockRef;

    use crate::error::EngineError;
    use crate::chain::codec::decode_metadata_strict;
    use crate::chain::codec::DecodedDispatchFailure;
    use crate::chain::codec::DecodedSystemOutcome;

    /// 决定一笔交易所需的所有经过验证的块状证据 运行时执行结果。
    /// All already-verified block evidence required to decide one transaction's
    /// runtime execution result.
    pub struct TransactionEvidence<'a> {
        pub block: VerifiedBlockRef,
        pub runtime_context: &'a RuntimeContext,
        pub signed_extrinsic: &'a SignedExtrinsic,
        pub submitted_hash: Hash32,
        pub block_extrinsics: &'a [Vec<u8>],
        pub system_events: Option<&'a [u8]>,
    }

    /// 验证完整的外在身份、精确的块索引和相同的索引 `System`结果。 每条不完整或矛盾的道路都是明确的 `Unverified`；仅块包含永远无法产生`Success`。
    /// Verify full extrinsic identity, exact block index, and the same-index
    /// `System` outcome. Every incomplete or contradictory path is explicit
    /// `Unverified`; block inclusion alone can never produce `Success`.
    pub fn verify_transaction_outcome(evidence: TransactionEvidence<'_>) -> ExecutionConclusion {
        if evidence.runtime_context.block() != evidence.block {
            return unverified(
                Some(evidence.block),
                None,
                UnverifiedReason::RuntimeContextUnavailable,
            );
        }
        if decode_metadata_strict(evidence.runtime_context.metadata()).is_err() {
            return unverified(
                Some(evidence.block),
                None,
                UnverifiedReason::MetadataDecodeFailed,
            );
        }
        let local_hash = Hash32::from_bytes(blake2b(evidence.signed_extrinsic.as_bytes()));
        if local_hash != evidence.submitted_hash {
            return unverified(
                Some(evidence.block),
                None,
                UnverifiedReason::ExtrinsicHashMismatch,
            );
        }

        let matching_indices: Vec<_> = evidence
            .block_extrinsics
            .iter()
            .enumerate()
            .filter_map(|(index, extrinsic)| {
                let hash = Hash32::from_bytes(blake2b(extrinsic));
                (hash == evidence.submitted_hash).then_some(index)
            })
            .collect();
        let index = match matching_indices.as_slice() {
            [] => {
                return unverified(
                    Some(evidence.block),
                    None,
                    UnverifiedReason::ExtrinsicNotFound,
                );
            }
            [index] => *index,
            _ => {
                return unverified(
                    Some(evidence.block),
                    None,
                    UnverifiedReason::MultipleExtrinsicMatches,
                );
            }
        };
        let Ok(extrinsic_index) = u32::try_from(index) else {
            return unverified(
                Some(evidence.block),
                None,
                UnverifiedReason::ExtrinsicNotFound,
            );
        };
        if evidence.block_extrinsics[index].as_slice() != evidence.signed_extrinsic.as_bytes() {
            return unverified(
                Some(evidence.block),
                Some(extrinsic_index),
                UnverifiedReason::ExtrinsicHashMismatch,
            );
        }
        let Some(events) = evidence.system_events.filter(|events| !events.is_empty()) else {
            return unverified(
                Some(evidence.block),
                Some(extrinsic_index),
                UnverifiedReason::SystemEventsUnavailable,
            );
        };
        match crate::chain::codec::decode_system_outcome(
            evidence.runtime_context.metadata(),
            events,
            extrinsic_index,
        ) {
            Ok(Some(DecodedSystemOutcome::Success)) => ExecutionConclusion::Success {
                block: evidence.block,
                extrinsic_index,
            },
            Ok(Some(DecodedSystemOutcome::Failed(failure))) => {
                let Some(failure) = contract_failure(failure) else {
                    return unverified(
                        Some(evidence.block),
                        Some(extrinsic_index),
                        UnverifiedReason::OutcomeEventAmbiguous,
                    );
                };
                ExecutionConclusion::Failed {
                    block: evidence.block,
                    extrinsic_index,
                    failure,
                }
            }
            Ok(None) => unverified(
                Some(evidence.block),
                Some(extrinsic_index),
                UnverifiedReason::OutcomeEventMissing,
            ),
            Err(EngineError::InvalidMetadata(_)) => unverified(
                Some(evidence.block),
                Some(extrinsic_index),
                UnverifiedReason::MetadataDecodeFailed,
            ),
            Err(EngineError::InvalidEvents(reason)) if reason.contains("multiple System") => {
                unverified(
                    Some(evidence.block),
                    Some(extrinsic_index),
                    UnverifiedReason::OutcomeEventAmbiguous,
                )
            }
            Err(EngineError::InvalidEvents(_)) => unverified(
                Some(evidence.block),
                Some(extrinsic_index),
                UnverifiedReason::SystemEventsMalformed,
            ),
            Err(_) => unverified(
                Some(evidence.block),
                Some(extrinsic_index),
                UnverifiedReason::ProviderFailure,
            ),
        }
    }

    /// 计算官方的CitizenChain/Substrate Blake2-256身份 使用精确块元数据上下文完成有符号的外在字节。
    /// Calculate the official CitizenChain/Substrate Blake2-256 identity of the
    /// complete signed extrinsic bytes using the exact-block metadata context.
    pub fn signed_extrinsic_hash(
        runtime_context: &RuntimeContext,
        extrinsic: &SignedExtrinsic,
    ) -> Result<Hash32, EngineError> {
        decode_metadata_strict(runtime_context.metadata())?;
        Ok(Hash32::from_bytes(blake2b(extrinsic.as_bytes())))
    }

    fn contract_failure(decoded: DecodedDispatchFailure) -> Option<DispatchFailure> {
        let variant = decoded.variant_index;
        let module = if variant == 3 {
            Some(ModuleDispatchFailure::new(
                decoded.module_index?,
                decoded.error_index?,
                decoded.pallet_name,
                decoded.error_name,
            ))
        } else {
            None
        };
        Some(DispatchFailure::new(variant, module))
    }

    const fn unverified(
        block: Option<VerifiedBlockRef>,
        extrinsic_index: Option<u32>,
        reason: UnverifiedReason,
    ) -> ExecutionConclusion {
        ExecutionConclusion::Unverified {
            block,
            extrinsic_index,
            reason,
        }
    }
}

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
        let public = ::runtime::mldsa::public_key(&[7; 32]);
        let account_id = AccountId32::from_bytes(::runtime::mldsa::account_id(&public));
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
            ::runtime::mldsa::PUBLIC_KEY_BYTES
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
            ::runtime::mldsa::public_key(&[8; 32]),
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
    fn finalized_ancestry_pending_keeps_original_authorization_and_blocks_rebroadcast() {
        let original = execution_record([1; 16], [2; 32]);
        let block = VerifiedBlockRef::finalized(Hash32::from_bytes([3; 32]), 1685);
        let pending = original.try_with_status(
            HistoryTransactionStatus::InBlock { block }, 20,
        ).expect("persist observed inclusion");
        assert_eq!(pending.execution_id(), original.execution_id());
        assert_eq!(pending.transaction_hash(), original.transaction_hash());
        assert_eq!(pending.signed_extrinsic(), original.signed_extrinsic());
        assert_eq!(pending.status().finalized_inclusion(), Some(block));
        assert!(pending.try_with_status(HistoryTransactionStatus::Pending, 21).is_err());
        let recovered = pending.try_with_status(
            HistoryTransactionStatus::Execution(ExecutionConclusion::Success {
                block, extrinsic_index: 1,
            }), 22,
        ).expect("original execution proof recovered");
        assert_eq!(recovered.execution_id(), original.execution_id());
        assert_eq!(recovered.transaction_hash(), original.transaction_hash());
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

#[cfg(feature = "chain")]
pub(crate) mod transfer {
    // CitizenChain transfer review and proof reads shared by both native hosts.

    use serde::Deserialize;
    use serde_json::{json, Value};

    use crate::chain::account::{
        decode_best_fee_snapshot, decode_finalized_account_balance, decode_integer_constant,
        system_account_storage_key, verified_runtime_context,
    };
    use crate::chain::codec::{chain_codec, decode_metadata_strict};
    use crate::chain::{
        AccountId32, ChainIdentity, FinalizedBlockRef, RuntimeContext, VerifiedChainClient,
    };
    use crate::error::{ContractErrorCode, EngineError};
    use crate::transaction::TransactionPreparationId;
    use crate::wallet::model::{citizen_cc58_address, parse_citizen_cc58_address};
    use subxt_core::ext::codec::{Decode, Encode};

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct TransferDraft {
        pub source_account_id: String,
        pub address: String,
        pub recipient_cid: Option<String>,
        pub payer_cid: Option<String>,
        pub amount_fen: String,
        pub remark: String,
    }

    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) enum TransferRequest {
        #[serde(rename_all = "camelCase")]
        Preview { draft: TransferDraft },
        #[serde(rename_all = "camelCase")]
        Confirm { transfer_id: String },
        #[serde(rename_all = "camelCase")]
        Cancel { transfer_id: String },
        #[serde(rename_all = "camelCase")]
        Record { transfer_id: String },
    }

    pub(crate) fn transfer_id(value: &str) -> Result<TransactionPreparationId, EngineError> {
        let mut bytes = [0; 16];
        hex::decode_to_slice(
            value
                .strip_prefix("0x")
                .ok_or_else(|| invalid("Invalid transfer ID"))?,
            &mut bytes,
        )
        .map_err(|_| invalid("Invalid transfer ID"))?;
        Ok(TransactionPreparationId::try_new(bytes)?)
    }

    fn field(kind: &str, value: impl serde::Serialize) -> Value {
        json!({"kind": kind, "value": value})
    }

    fn codec(context: &RuntimeContext, request: Value) -> Result<Vec<u8>, EngineError> {
        let request =
            serde_json::to_vec(&request).map_err(|_| invalid("Cannot encode transfer fields"))?;
        chain_codec(context.metadata(), &request)
    }

    fn invalid(message: &str) -> EngineError {
        EngineError::contract(ContractErrorCode::InvalidArgument, message)
    }

    pub(crate) fn needs_review() -> EngineError {
        EngineError::contract(
            ContractErrorCode::Conflict,
            "Transfer facts changed; review the transfer again",
        )
    }

    fn account(bytes: &[u8]) -> Result<AccountId32, EngineError> {
        Ok(AccountId32::from_bytes(
            bytes
                .try_into()
                .map_err(|_| invalid("Invalid transfer account"))?,
        ))
    }

    fn cid(value: &str) -> Result<&str, EngineError> {
        let value = value.trim();
        if value.is_empty() || value.len() > 32 {
            return Err(invalid("Invalid CID"));
        }
        Ok(value)
    }

    fn identity_key(metadata: &[u8], entry: &str, key: Value) -> Result<Vec<u8>, EngineError> {
        let request = json!({"op":"storage","pallet":"Identity","entry":entry,"keys":[key]});
        chain_codec(metadata, request.to_string().as_bytes())
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct Binding {
        account: AccountId32,
        backups: Vec<AccountId32>,
    }

    impl Binding {
        pub(crate) fn wire(&self) -> Value {
            json!({
                "account": self.account.as_bytes(),
                "backups": self.backups.iter().map(|account| account.as_bytes()).collect::<Vec<_>>(),
            })
        }
    }

    pub(crate) fn cid_binding_keys(
        metadata: &[u8],
        number: &str,
    ) -> Result<Vec<Vec<u8>>, EngineError> {
        let scale = cid(number)?.as_bytes().to_vec().encode();
        let key = |entry| identity_key(metadata, entry, field("encoded", &scale));
        // 旧块没有此条目的 metadata 时，仍可验证固定副账户存储键的缺失证明。
        let prefix = |name: &str| {
            chain_codec(
                metadata,
                json!({"op":"twox128","value":name}).to_string().as_bytes(),
            )
        };
        let mut backups = prefix("Identity")?;
        backups.extend(prefix("BackupAccountsByCid")?);
        backups.extend(crate::chain::blake2b::<16>(&scale));
        backups.extend(&scale);
        Ok(vec![
            key("AccountIdByCid")?,
            key("CidRegistry")?,
            backups,
        ])
    }

    pub(crate) fn decode_cid_binding(
        metadata: &[u8],
        rows: &[Option<Vec<u8>>],
    ) -> Result<Option<Binding>, EngineError> {
        let [Some(primary), Some(record), backups] = rows else {
            return Ok(None);
        };
        let Ok(primary) = account(primary) else {
            return Ok(None);
        };
        let request =
            json!({"op":"decode_storage","pallet":"Identity","entry":"CidRegistry","value":record});
        let decoded: Value =
            serde_json::from_slice(&chain_codec(metadata, request.to_string().as_bytes())?)
                .map_err(|_| invalid("Invalid CID registry value"))?;
        if decoded["status"]["variant"] != "Active"
            || decoded["revoked_at"]["variant"] != "None"
        {
            return Ok(None);
        }
        let mut members = Vec::new();
        if let Some(backups) = backups {
            let bytes: &[u8; 64] = backups
                .as_slice()
                .try_into()
                .map_err(|_| invalid("Invalid CID backups"))?;
            let first = account(&bytes[..32])?;
            let second = account(&bytes[32..])?;
            if primary == first || primary == second || first == second {
                return Err(invalid("CID accounts must be distinct"));
            }
            members.extend([first, second]);
        }
        Ok(Some(Binding {
            account: primary,
            backups: members,
        }))
    }

    pub(crate) fn verify_cid_reverse(
        number: &str,
        count: usize,
        rows: &[Option<Vec<u8>>],
    ) -> Result<bool, EngineError> {
        let id = cid(number)?;
        Ok((1..=3).contains(&count)
            && rows.len() == count
            && rows.iter().all(|raw| {
                let Some(mut input) = raw.as_deref() else {
                    return false;
                };
                Vec::<u8>::decode(&mut input).is_ok_and(|value| {
                    input.is_empty()
                        && value == id.as_bytes()
                })
            }))
    }

    async fn binding(
        chain: &dyn VerifiedChainClient,
        at: FinalizedBlockRef,
        runtime: &RuntimeContext,
        number: &str,
    ) -> Result<Binding, EngineError> {
        let metadata = runtime.metadata();
        let rows = chain
            .get_finalized_storage_batch_at(at, cid_binding_keys(metadata, number)?)
            .await?;
        let binding = decode_cid_binding(metadata, &rows)?
            .ok_or_else(|| invalid("CID has no active account"))?;
        let mut keys = Vec::with_capacity(binding.backups.len() + 1);
        for member in std::iter::once(&binding.account).chain(&binding.backups) {
            keys.push(identity_key(
                metadata,
                "CidByAccountId",
                field("bytes", member.as_bytes()),
            )?);
        }
        let count = keys.len();
        let reverse = chain.get_finalized_storage_batch_at(at, keys).await?;
        if !verify_cid_reverse(number, count, &reverse)? {
            return Err(invalid("CID reverse binding does not match"));
        }
        Ok(binding)
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Recipient {
        account: AccountId32,
        payer: Option<Binding>,
        recipient: Option<Binding>,
    }

    async fn recipient(
        chain: &dyn VerifiedChainClient,
        at: FinalizedBlockRef,
        runtime: &RuntimeContext,
        prefix: u16,
        draft: &TransferDraft,
        source: AccountId32,
    ) -> Result<Recipient, EngineError> {
        let payer = if let Some(value) = &draft.payer_cid {
            let value = super::diagnostic::measure(
                "transfer_payer_cid", binding(chain, at, runtime, value),
            ).await?;
            if value.account != source || draft.recipient_cid.is_none() {
                return Err(needs_review());
            }
            Some(value)
        } else {
            None
        };
        let recipient = if let Some(number) = &draft.recipient_cid {
            Some(super::diagnostic::measure(
                "transfer_recipient_cid", binding(chain, at, runtime, number),
            ).await?)
        } else {
            None
        };
        let address = draft.address.trim();
        let target = if let Some(bound) = &recipient {
            bound.account
        } else if address.starts_with("0x") {
            let evm = codec(runtime, json!({"op":"evm_address","address":address}))?;
            let key = codec(runtime, json!({"op":"evm_key","address":evm}))?;
            let rows = chain
                .get_finalized_storage_batch_at(
                    at,
                    vec![
                        key,
                        b":citizenchain:evm-account-mapping:progress:v1".to_vec(),
                    ],
                )
                .await?;
            match rows.as_slice() {
                [Some(mapped), _] => account(mapped)?,
                [None, None] => account(&[evm.as_slice(), &[0xee; 12]].concat())?,
                [None, Some(_)] => {
                    return Err(EngineError::contract(
                        ContractErrorCode::NotReady,
                        "EVM address mapping is being migrated",
                    ))
                }
                _ => return Err(invalid("Invalid EVM mapping proof")),
            }
        } else {
            parse_citizen_cc58_address(address, prefix)?
        };
        Ok(Recipient {
            account: target,
            payer,
            recipient,
        })
    }

    struct FinalizedFacts {
        block: FinalizedBlockRef,
        recipient: Recipient,
        free: u128,
        pq_registered: bool,
    }

    async fn finalized_facts(
        chain: &dyn VerifiedChainClient,
        identity: &ChainIdentity,
        at: FinalizedBlockRef,
        best: &RuntimeContext,
        prefix: u16,
        draft: &TransferDraft,
        source: AccountId32,
    ) -> Result<FinalizedFacts, EngineError> {
        let exact;
        let runtime = if at.hash() == best.block().hash() && at.number() == best.block().number() {
            best
        } else {
            exact = super::diagnostic::measure(
                "transfer_finalized_runtime", verified_runtime_context(chain, at.into()),
            ).await?;
            &exact
        };
        let metadata = decode_metadata_strict(runtime.metadata())?;
        let balance = system_account_storage_key(&metadata, source)?;
        let pq = ::runtime::extrinsic::pq_public_key_storage_key(source.as_bytes()).to_vec();
        let (rows, recipient) = futures_util::try_join!(
            async {
                Ok::<_, EngineError>(super::diagnostic::measure(
                    "transfer_balance_pq_proof", chain.get_finalized_storage_batch_at(at, vec![balance, pq]),
                ).await?)
            },
            super::diagnostic::measure(
                "transfer_recipient_resolution", recipient(chain, at, runtime, prefix, draft, source),
            ),
        )?;
        let [balance, pq] = rows.as_slice() else {
            return Err(invalid("Invalid finalized transfer proof"));
        };
        let free =
            decode_finalized_account_balance(identity, at, source, balance.as_deref())?.free_fen();
        Ok(FinalizedFacts {
            block: at,
            recipient,
            free,
            pq_registered: pq.is_some(),
        })
    }

    pub(crate) struct TransferReview {
        draft: TransferDraft,
        pub(crate) source: AccountId32,
        pub(crate) generation: u64,
        prefix: u16,
        identity: ChainIdentity,
        amount: u128,
        fee: u128,
        existential: u128,
        runtime: RuntimeContext,
        finalized: FinalizedFacts,
        call: Vec<u8>,
    }

    impl TransferReview {
        pub(crate) fn requires_default(&self) -> bool {
            self.draft.payer_cid.is_some()
        }

        pub(crate) async fn preview(
            chain: &dyn VerifiedChainClient,
            identity: ChainIdentity,
            prefix: u16,
            generation: u64,
            source: AccountId32,
            draft: TransferDraft,
        ) -> Result<Self, EngineError> {
            let amount = draft
                .amount_fen
                .parse::<u128>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| invalid("Invalid transfer amount"))?;
            let status = chain.get_sync_status().await?;
            if !status.is_usable() {
                return Err(EngineError::contract(
                    ContractErrorCode::NotReady,
                    "Light client is not ready",
                ));
            }
            let runtime = verified_runtime_context(chain, status.best()).await?;
            let metadata = decode_metadata_strict(runtime.metadata())?;
            let remark = draft.remark.as_bytes();
            if remark.len() as u128
                > decode_integer_constant(&metadata, "Onchain", "MaxTransferRemarkLen")?
            {
                return Err(invalid("Transfer memo exceeds runtime limit"));
            }
            let fees = decode_best_fee_snapshot(&identity, &runtime)?;
            let fee = fees
                .estimate_fee_fen(amount)?
                .checked_add(if remark.is_empty() {
                    0
                } else {
                    fees.FLAT_FEE()
                })
                .ok_or_else(|| invalid("Transfer fee overflow"))?;
            let existential = fees.existential_deposit_fen();
            let finalized = finalized_facts(
                chain,
                &identity,
                status.finalized(),
                &runtime,
                prefix,
                &draft,
                source,
            )
            .await?;
            verify_balance(finalized.free, amount, fee, existential)?;
            let call = codec(
                &runtime,
                json!({
                    "op":"call","pallet":"Onchain","method":"transfer_with_remark",
                    "args":field("sequence", [
                        field("bytes", finalized.recipient.account.as_bytes()),
                        field("integer", amount.to_string()),
                        field("bytes", remark),
                    ]),
                }),
            )?;
            Ok(Self {
                draft,
                source,
                generation,
                prefix,
                identity,
                amount,
                fee,
                existential,
                runtime,
                finalized,
                call,
            })
        }

        pub(crate) fn snapshot(&self, id: TransactionPreparationId) -> Result<Value, EngineError> {
            Ok(json!({
                "transferId": format!("0x{}", hex::encode(id.into_bytes())),
                "genesisHash": format!("0x{}", hex::encode(self.identity.genesis_hash().as_bytes())),
                "payerAccountId": self.source.to_string(),
                "payerAddress": citizen_cc58_address(self.source, self.prefix),
                "recipientAccountId": self.finalized.recipient.account.to_string(),
                "recipientAddress": citizen_cc58_address(self.finalized.recipient.account, self.prefix),
                "recipientCid": self.draft.recipient_cid.as_deref().map(str::trim),
                "sourceAddress": self.draft.address.trim(),
                "amountFen": self.amount.to_string(),
                "feeFen": self.fee.to_string(),
                "balanceFen": self.finalized.free.to_string(),
                "existentialDepositFen": self.existential.to_string(),
                "remark": self.draft.remark,
                "callDataHash": format!("0x{}", hex::encode(crate::sign::blake2_256(&self.call)?)),
            }))
        }

        pub(crate) async fn confirm(
            self,
            chain: &dyn VerifiedChainClient,
        ) -> Result<(ChainIdentity, RuntimeContext, Vec<u8>, bool), EngineError> {
            let status = super::diagnostic::measure("confirm_chain_snapshot", chain.get_sync_status()).await?;
            if super::diagnostic::in_request() {
                super::diagnostic::point("confirm_chain_heads", format_args!(
                    "best_height={} best_hash=0x{} finalized_height={} finalized_hash=0x{} runtime_reused={} finalized_facts_reused={}",
                    status.best().number(), hex::encode(status.best().hash().as_bytes()),
                    status.finalized().number(), hex::encode(status.finalized().hash().as_bytes()),
                    status.best() == self.runtime.block(), status.finalized() == self.finalized.block,
                ));
            }
            if !status.is_usable() {
                return Err(EngineError::contract(
                    ContractErrorCode::NotReady,
                    "Light client is not ready",
                ));
            }
            let runtime = if status.best() == self.runtime.block() {
                self.runtime.clone()
            } else {
                let current = super::diagnostic::measure(
                    "confirm_best_runtime", verified_runtime_context(chain, status.best()),
                ).await?;
                if current.version() != self.runtime.version()
                    || current.metadata() != self.runtime.metadata()
                {
                    return Err(needs_review());
                }
                current
            };
            let finalized = if status.finalized() == self.finalized.block {
                self.finalized
            } else {
                let current = super::diagnostic::measure("confirm_finalized_facts", finalized_facts(
                    chain,
                    &self.identity,
                    status.finalized(),
                    &runtime,
                    self.prefix,
                    &self.draft,
                    self.source,
                )).await?;
                if current.recipient != self.finalized.recipient {
                    return Err(needs_review());
                }
                verify_balance(current.free, self.amount, self.fee, self.existential)?;
                current
            };
            Ok((self.identity, runtime, self.call, finalized.pq_registered))
        }
    }

    fn verify_balance(
        free: u128,
        amount: u128,
        fee: u128,
        existential: u128,
    ) -> Result<(), EngineError> {
        let required = amount
            .checked_add(fee)
            .and_then(|value| value.checked_add(existential))
            .ok_or_else(|| invalid("Transfer total overflow"))?;
        if free < required {
            return Err(invalid("Insufficient available balance"));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::chain::{
            ChainSyncStatus, FinalizedBlockRef, Hash32, RuntimeVersion, VerifiedBlockRef,
        };
        use crate::ContractFuture;
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};

        struct Light {
            identity: ChainIdentity,
            metadata: Vec<u8>,
            height: AtomicU64,
            runtime_reads: AtomicUsize,
            state_reads: AtomicUsize,
            balance_reads: AtomicUsize,
        }

        impl Light {
            fn head(&self) -> (VerifiedBlockRef, FinalizedBlockRef) {
                let number = self.height.load(SeqCst);
                let hash = Hash32::from_bytes([number as u8; 32]);
                (
                    VerifiedBlockRef::best(hash, number),
                    FinalizedBlockRef::from_parts(hash, number),
                )
            }
        }

        impl VerifiedChainClient for Light {
            fn export_state(&self) -> ContractFuture<'_, crate::chain::ExportedChainState> {
                panic!("transfer must not export chain state")
            }

            fn import_state(
                &self,
                _: crate::chain::ExportedChainState,
            ) -> ContractFuture<'_, crate::chain::StateImportReceipt> {
                panic!("transfer must not import chain state")
            }

            fn identity(&self) -> ContractFuture<'_, ChainIdentity> {
                Box::pin(async { Ok(self.identity.clone()) })
            }

            fn get_best_head(&self) -> ContractFuture<'_, VerifiedBlockRef> {
                panic!("transfer must use the light client's combined snapshot")
            }

            fn get_finalized_head(&self) -> ContractFuture<'_, FinalizedBlockRef> {
                panic!("transfer must use the light client's combined snapshot")
            }

            fn get_sync_status(&self) -> ContractFuture<'_, ChainSyncStatus> {
                Box::pin(async move {
                    self.state_reads.fetch_add(1, SeqCst);
                    let (best, finalized) = self.head();
                    ChainSyncStatus::try_new(1, false, true, best, finalized)
                })
            }

            fn get_storage_at(
                &self,
                _: VerifiedBlockRef,
                _: Vec<u8>,
            ) -> ContractFuture<'_, Option<Vec<u8>>> {
                panic!("transfer proofs use the batch API")
            }

            fn get_storage_batch_at(
                &self,
                at: VerifiedBlockRef,
                keys: Vec<Vec<u8>>,
            ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>> {
                Box::pin(async move {
                    assert_eq!(at, self.head().1.verified());
                    assert_eq!(keys.len(), 2);
                    self.balance_reads.fetch_add(1, SeqCst);
                    let mut balance = vec![0; 48];
                    balance[16..32].copy_from_slice(&1_000_000_u128.to_le_bytes());
                    Ok(vec![Some(balance), None])
                })
            }

            fn get_runtime_context_at(
                &self,
                at: VerifiedBlockRef,
            ) -> ContractFuture<'_, RuntimeContext> {
                Box::pin(async move {
                    self.runtime_reads.fetch_add(1, SeqCst);
                    RuntimeContext::try_new(at, RuntimeVersion::new(0, 0), self.metadata.clone())
                })
            }

            fn get_block_extrinsics_at(
                &self,
                _: VerifiedBlockRef,
            ) -> ContractFuture<'_, Vec<Vec<u8>>> {
                panic!("review and preparation must not broadcast")
            }

            fn submit_extrinsic(
                &self,
                _: crate::transaction::SignedExtrinsic,
            ) -> ContractFuture<'_, crate::transaction::SubmittedExtrinsic> {
                panic!("review and preparation must not broadcast")
            }

            fn watch_extrinsic(
                &self,
                _: crate::transaction::SignedExtrinsic,
            ) -> crate::ContractStream<'_, crate::transaction::ExtrinsicWatchEvent> {
                panic!("review and preparation must not broadcast")
            }
        }

        #[test]
        fn native_review_reuses_exact_light_context_and_preserves_transfer_fields() {
            let vector: Value =
                serde_json::from_str(crate::fixtures::FIXTURE_TRANSFER_JSON).unwrap();
            let light = Light {
                identity: crate::chain::assets::network("CN")
                    .unwrap()
                    .config
                    .identity()
                    .clone(),
                metadata: hex::decode(
                    crate::fixtures::FIXTURE_PERSONAL_HEX
                        .trim()
                        .trim_start_matches("0x"),
                )
                .unwrap(),
                height: AtomicU64::new(77),
                runtime_reads: AtomicUsize::new(0),
                state_reads: AtomicUsize::new(0),
                balance_reads: AtomicUsize::new(0),
            };
            let prefix = crate::chain::assets::network("CN")
                .unwrap()
                .config
                .cc58_prefix();
            let to: AccountId32 = format!(
                "0x{}",
                vector["transfer"]["destination_account_id"]
                    .as_str()
                    .unwrap()
            )
            .parse()
            .unwrap();
            let draft = TransferDraft {
                source_account_id: format!(
                    "0x{}",
                    vector["transfer"]["source_account_id"].as_str().unwrap()
                ),
                address: citizen_cc58_address(to, prefix),
                recipient_cid: None,
                payer_cid: None,
                amount_fen: vector["transfer"]["amount_fen"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
                remark: vector["transfer"]["remark_utf8"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            };
            futures::executor::block_on(async {
                let source = draft.source_account_id.parse().unwrap();
                let review = TransferReview::preview(
                    &light,
                    light.identity.clone(),
                    prefix,
                    1,
                    source,
                    draft,
                )
                .await
                .unwrap();
                let (_, runtime, call, registered) = review.confirm(&light).await.unwrap();
                assert_eq!(runtime.block(), light.head().0);
                assert!(!registered);
                let mut expected =
                    hex::decode(vector["expected"]["call_data"].as_str().unwrap()).unwrap();
                let metadata = decode_metadata_strict(runtime.metadata()).unwrap();
                let pallet = metadata.pallet_by_name("Onchain").unwrap();
                let transfer = pallet.call_variant_by_name("transfer_with_remark").unwrap();
                expected[..2].copy_from_slice(&[pallet.index(), transfer.index]);
                assert_eq!(call, expected);
                assert_eq!(light.state_reads.load(SeqCst), 2);
                assert_eq!(light.runtime_reads.load(SeqCst), 1);
                assert_eq!(light.balance_reads.load(SeqCst), 1);
            });
        }
    }
}

#[allow(unsafe_code)]
pub mod abi {
    //! 提供不透明交易准备、冷热签执行、历史读取及绑定实例的安全结果复制接口。 / Provide a secure result replication interface for non-transparent transaction preparation, hot and cold signature execution, historical reading and binding instances.

    #[cfg(all(feature = "transactions", feature = "qr"))]
    const TRANSACTION_QR_TTL_SECONDS: u64 = qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS;

    use std::collections::HashMap;
    #[cfg(feature = "transactions")]
    use std::future::Future;
    use std::ptr;
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;
    use std::sync::MutexGuard;
    use std::sync::OnceLock;

    use crate::chain::AccountId32;
    use crate::error::ContractErrorCode;
    use crate::transaction::ExecutionConclusion;
    use crate::transaction::PreparedTransactionSummary;
    use crate::transaction::TransactionExecutionId;
    use crate::transaction::TransactionExecutionResolution;
    use crate::transaction::TransactionPreparationId;
    use crate::transaction::MAX_TRANSACTION_CALL_DATA_BYTES;

    use crate::abi::accept_and_write;
    use crate::abi::accept_and_write_watch;
    use crate::abi::block_to_abi;
    use crate::abi::copy_view;
    use crate::abi::error::FfiError;
    use crate::abi::error::FfiResult;
    use crate::abi::ffi_status;

    use crate::abi::ownership;
    use crate::abi::ownership::PreparedTransactionPayload;
    use crate::abi::ownership::ResultPayload;
    use crate::abi::ownership::TransactionExecutionPayload;
    use crate::abi::ownership::TransactionExternalSigningPending;
    use crate::abi::require_output;
    use crate::abi::value::CitizenSdkAccountId;
    use crate::abi::value::CitizenSdkBytesView;
    use crate::abi::value::CitizenSdkErrorCode;
    use crate::abi::value::CitizenSdkExternalSignerTransport;
    use crate::abi::value::CitizenSdkHandle;
    use crate::abi::value::CitizenSdkPreparedTransactionHandle;
    use crate::abi::value::CitizenSdkPreparedTransactionInfo;
    use crate::abi::value::CitizenSdkRequestId;
    use crate::abi::value::CitizenSdkResultHandle;
    use crate::abi::value::CitizenSdkTransactionExecutionId;
    use crate::abi::value::CitizenSdkTransactionExecutionInfo;
    use crate::abi::value::CitizenSdkTransactionExecutionStatus;
    use crate::abi::value::CITIZENSDK_ABI_VERSION;
    use crate::abi::validate_output_versioned;
    use crate::abi::wrong_result;

    #[derive(Clone, Copy, Debug)]
    struct PreparedTransactionEntry {
        owner: CitizenSdkHandle,
        preparation_id: TransactionPreparationId,
        summary: PreparedTransactionSummary,
    }

    static NEXT_PREPARED_TRANSACTION: AtomicU64 = AtomicU64::new(1);
    static PREPARED_TRANSACTIONS: OnceLock<
        Mutex<HashMap<CitizenSdkPreparedTransactionHandle, PreparedTransactionEntry>>,
    > = OnceLock::new();

    #[cfg(all(feature = "transactions", feature = "qr"))]
    #[derive(Clone, Debug)]
    struct ExternalExecutionEntry {
        owner: CitizenSdkHandle,
        session_id: String,
        attempt: u64,
        state: ExternalExecutionState,
    }

    /// 一次 QR_V1 交易执行只能沿这些由 ABI 拥有的状态单向推进。`AdmissionPending` 消除校验与有界观察池受理之间的竞态；`Active` 通过稳定执行 ID 保持长期请求可取消。
    /// One QR_V1 transaction execution moves monotonically through these ABI-owned states.
    /// `AdmissionPending` closes the race between validation and bounded watch-pool admission;
    /// `Active` keeps the long-lived request cancellable by the stable execution id.
    #[cfg(all(feature = "transactions", feature = "qr"))]
    #[derive(Clone, Debug)]
    enum ExternalExecutionState {
        AwaitingResponse,
        AdmissionPending,
        Active {
            request_id: CitizenSdkRequestId,
            cancellation: crate::transaction::execution::TransactionExecutionCancellation,
        },
    }

    #[cfg(all(feature = "transactions", feature = "qr"))]
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum ExternalAttemptFinish {
        Retry,
        Terminal,
        Stale,
    }

    /// 只收口当前轮次；取消已移除条目时不能恢复，旧轮迟到时不能清掉新轮。 / Finalize only the current generation; do not restore an entry removed by cancellation or let a late old generation clear a newer one.
    #[cfg(all(feature = "transactions", feature = "qr"))]
    fn finish_external_execution_attempt(
        id: TransactionExecutionId,
        owner: CitizenSdkHandle,
        session_id: &str,
        attempt: u64,
        retry: bool,
    ) -> ExternalAttemptFinish {
        let Ok(mut entries) = lock_external_executions() else {
            return ExternalAttemptFinish::Stale;
        };
        let Some(entry) = entries.get_mut(&id) else {
            return ExternalAttemptFinish::Terminal;
        };
        if entry.owner != owner || entry.session_id != session_id || entry.attempt != attempt {
            return ExternalAttemptFinish::Stale;
        }
        if retry {
            entry.state = ExternalExecutionState::AwaitingResponse;
            ExternalAttemptFinish::Retry
        } else {
            entries.remove(&id);
            ExternalAttemptFinish::Terminal
        }
    }

    #[cfg(all(feature = "transactions", feature = "qr"))]
    static EXTERNAL_EXECUTIONS: OnceLock<
        Mutex<HashMap<TransactionExecutionId, ExternalExecutionEntry>>,
    > = OnceLock::new();

    #[cfg(all(feature = "transactions", feature = "qr"))]
    fn external_executions() -> &'static Mutex<HashMap<TransactionExecutionId, ExternalExecutionEntry>>
    {
        EXTERNAL_EXECUTIONS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    #[cfg(all(feature = "transactions", feature = "qr"))]
    fn lock_external_executions(
    ) -> FfiResult<MutexGuard<'static, HashMap<TransactionExecutionId, ExternalExecutionEntry>>> {
        external_executions()
            .lock()
            .map_err(|_| FfiError::internal("transaction execution registry is poisoned"))
    }

    fn prepared_transactions(
    ) -> &'static Mutex<HashMap<CitizenSdkPreparedTransactionHandle, PreparedTransactionEntry>> {
        PREPARED_TRANSACTIONS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn lock_prepared_transactions() -> FfiResult<
        MutexGuard<'static, HashMap<CitizenSdkPreparedTransactionHandle, PreparedTransactionEntry>>,
    > {
        prepared_transactions()
            .lock()
            .map_err(|_| FfiError::internal("prepared transaction registry is poisoned"))
    }

    fn next_prepared_transaction_handle() -> FfiResult<CitizenSdkPreparedTransactionHandle> {
        NEXT_PREPARED_TRANSACTION
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                value.checked_add(1).filter(|next| *next != 0)
            })
            .map_err(|_| FfiError::internal("prepared transaction handle space is exhausted"))
    }

    fn insert_prepared_transaction(
        owner: CitizenSdkHandle,
        summary: PreparedTransactionSummary,
    ) -> FfiResult<CitizenSdkPreparedTransactionHandle> {
        let handle = next_prepared_transaction_handle()?;
        let entry = PreparedTransactionEntry {
            owner,
            preparation_id: summary.preparation_id(),
            summary,
        };
        if lock_prepared_transactions()?
            .insert(handle, entry)
            .is_some()
        {
            return Err(FfiError::internal(
                "monotonic prepared transaction handle collided with an existing slot",
            ));
        }
        Ok(handle)
    }

    pub(crate) fn drop_prepared_for_owner(owner: CitizenSdkHandle) {
        let mut registry = prepared_transactions()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.retain(|_, entry| entry.owner != owner);
        #[cfg(all(feature = "transactions", feature = "qr"))]
        if let Ok(mut executions) = lock_external_executions() {
            executions.retain(|_, entry| entry.owner != owner);
        }
    }

    #[no_mangle]
    /// 接受一个有界不透明的SCALE RuntimeCall，并根据精确的最佳链状态进行准备。 / Accepts one bounded opaque SCALE RuntimeCall and prepares it against exact best-chain state.
    ///
    /// # 安全 `source_account_id`、非空`call_data`和`out_request_id`必须保持可读/可写 对于这个接听电话。 在异步执行开始之前复制输入字节。
    /// # Safety
    /// `source_account_id`, non-empty `call_data`, and `out_request_id` must remain readable/writable
    /// for this accepting call. Input bytes are copied before asynchronous execution begins.
    pub unsafe extern "C" fn citizensdk_prepare_transaction(
        handle: CitizenSdkHandle,
        source_account_id: *const CitizenSdkAccountId,
        call_data: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "transactions"))]
        {
            let _ = (handle, source_account_id, call_data, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "transactions")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                if source_account_id.is_null() {
                    return Err(FfiError::invalid("source_account_id is null"));
                }
                // SAFETY：空值被上面拒绝，呼叫者合同保留此固定大小值 在接听电话期间可读。
                // SAFETY: null was rejected above and the caller contract keeps this fixed-size value
                // readable for the duration of the accepting call.
                let source_account_id = AccountId32::from_bytes(unsafe { (*source_account_id).bytes });
                let call_data = copy_view(
                    call_data,
                    "transaction callData",
                    MAX_TRANSACTION_CALL_DATA_BYTES,
                )?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_provider_capabilities()?;
                    let summary = runtime.drive(
                        runtime
                            .engine()
                            .prepare_transaction(source_account_id, call_data),
                    )??;
                    let prepared_handle = match insert_prepared_transaction(runtime.handle(), summary) {
                        Ok(prepared_handle) => prepared_handle,
                        Err(error) => {
                            // ABI 句柄表无法接纳对应的所有者作用域句柄时，不得使 Engine 拥有的签名材料失去回收者。
                            // Do not strand Engine-owned signer material if the ABI handle table cannot
                            // accept the corresponding owner-scoped handle.
                            let _ = runtime
                                .engine()
                                .cancel_prepared_transaction(summary.preparation_id());
                            return Err(error);
                        }
                    };
                    Ok(ResultPayload::PreparedTransaction(
                        PreparedTransactionPayload {
                            handle: prepared_handle,
                            summary,
                        },
                    ))
                })
            })
        }
    }

    #[no_mangle]
    /// 将一个实例拥有的交易准备资源恰好释放一次。 / Releases one instance-owned transaction preparation exactly once.
    pub extern "C" fn citizensdk_prepared_transaction_release(
        handle: CitizenSdkHandle,
        prepared_transaction: CitizenSdkPreparedTransactionHandle,
    ) -> i32 {
        #[cfg(not(feature = "transactions"))]
        {
            let _ = (handle, prepared_transaction);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "transactions")]
        {
            ffi_status(|| {
                if prepared_transaction == 0 {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared transaction handle 0 is invalid",
                    ));
                }
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let mut registry = lock_prepared_transactions()?;
                let entry = registry.remove(&prepared_transaction).ok_or_else(|| {
                    FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared transaction is unknown or already released",
                    )
                })?;
                if entry.owner != handle {
                    registry.insert(prepared_transaction, entry);
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared transaction belongs to another CitizenSDK instance",
                    ));
                }
                match runtime
                    .engine()
                    .cancel_prepared_transaction(entry.preparation_id)
                {
                    Ok(()) => Ok(()),
                    Err(crate::error::EngineError::Contract(error))
                        if error.code() == ContractErrorCode::NotFound =>
                    {
                        // stop/close 已使 Engine 条目失效；ABI 句柄仍恰好关闭一次。 / stop/close already invalidated the Engine entry; the ABI handle still closes once.
                        Ok(())
                    }
                    Err(error) => {
                        registry.insert(prepared_transaction, entry);
                        Err(FfiError::from(error))
                    }
                }
            })
        }
    }

    /// 热签执行与冷签回扫共用钱包变更通知；通知不能改写已完成的链上事实。 / Hot signature execution and cold signature back scan the common wallet change notice; the notification cannot rewrite the completed on-chain facts.
    #[cfg(feature = "transactions")]
    fn track_wallet_change(
        runtime: &std::sync::Arc<crate::runtime::Runtime>,
        before: Option<crate::wallet::WalletStateSnapshot>,
        operation: impl FnOnce() -> FfiResult<ResultPayload>,
    ) -> FfiResult<ResultPayload> {
        let Some(before) = before else { return operation() };
        let before = before.revision();
        let notification = runtime.reserve_wallet_changed()?;
        let outcome = operation();
        let after = runtime.drive_local(runtime.engine().wallet_state())
            .ok().and_then(Result::ok).map(|state| state.revision());
        if after != Some(before) {
            let _ = runtime.publish_wallet_changed(notification);
        }
        outcome
    }

    #[no_mangle]
    /// 消耗一个准备好的句柄并完成热签名或创建一个绑定的QR_V1执行。 / Consumes one prepared handle and completes hot signing or creates one bound QR_V1 execution.
    pub unsafe extern "C" fn citizensdk_execute_prepared_transaction(
        handle: CitizenSdkHandle,
        prepared_transaction: CitizenSdkPreparedTransactionHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "transactions"))]
        {
            let _ = (handle, prepared_transaction, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含交易模块",
                ))
            })
        }
        #[cfg(feature = "transactions")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                {
                    let registry = lock_prepared_transactions()?;
                    let entry = registry.get(&prepared_transaction).ok_or_else(|| {
                        FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "prepared transaction 已消费或不存在",
                        )
                    })?;
                    if entry.owner != handle {
                        return Err(FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "prepared transaction 属于另一实例",
                        ));
                    }
                }
                accept_and_write_watch(runtime, out_request_id, move |runtime, _, cancellation| {
                    let id = lock_prepared_transactions()?.get(&prepared_transaction)
                        .ok_or_else(|| FfiError::new(CitizenSdkErrorCode::InvalidHandle, "prepared transaction 已消费或不存在"))?.preparation_id;
                    let before = runtime.engine().transaction_rebind_wallet(id.into_bytes())?;
                    track_wallet_change(runtime, before, || {
                    // 请求成功入队后才消费准备句柄，并发确认只能消费一次。
                    let entry = {
                        let mut registry = lock_prepared_transactions()?;
                        let entry = registry.remove(&prepared_transaction).ok_or_else(|| {
                            FfiError::new(
                                CitizenSdkErrorCode::InvalidHandle,
                                "prepared transaction 已消费或不存在",
                            )
                        })?;
                        if entry.owner != runtime.handle() {
                            registry.insert(prepared_transaction, entry);
                            return Err(FfiError::new(
                                CitizenSdkErrorCode::InvalidHandle,
                                "prepared transaction 属于另一实例",
                            ));
                        }
                        entry
                    };
                    runtime.refresh_provider_capabilities()?;
                    execute_transaction(runtime, entry.preparation_id, cancellation)
                    })
                })
            })
        }
    }

    #[cfg(feature = "transactions")]
    fn execute_transaction(
        runtime: &std::sync::Arc<crate::runtime::Runtime>,
        id: TransactionPreparationId,
        cancellation: Option<crate::abi::requests::RequestCancellation>,
    ) -> FfiResult<ResultPayload> {
        use crate::transaction::execution::TransactionExecutionCancellation;
        let request = cancellation.ok_or_else(|| FfiError::internal("transaction cancellation channel is missing"))?;
        let cancellation = TransactionExecutionCancellation::default();
        let notify = || { let _ = runtime.publish_history_changed(); };
        let start = match runtime.drive(transaction_execution_or_cancellation(
            runtime.engine().execute_prepared_with_notification(id, Some(&cancellation), Some(&notify)),
            request,
            cancellation.clone(),
        ))? {
            Ok(start) => start,
            Err(error) => {
                let _ = runtime
                    .engine()
                    .cancel_prepared_transaction(id);
                return Err(FfiError::from(error));
            }
        };
        match start {
            crate::engine::TransactionExecutionStart::Completed(completed) => {
                Ok(ResultPayload::TransactionExecution(
                    TransactionExecutionPayload::Completed(completed),
                ))
            }
            crate::engine::TransactionExecutionStart::ExternalSigning {
                execution_id,
                source_account_id,
                call_data_hash,
                action,
                intent,
            } => {
                #[cfg(not(feature = "qr"))]
                {
                    let _ = (source_account_id, call_data_hash, action, intent);
                    let _ = runtime.engine().cancel_transaction_execution(execution_id);
                    Err(FfiError::new(
                        CitizenSdkErrorCode::Unsupported,
                        "当前构建不包含 QR_V1",
                    ))
                }
                #[cfg(feature = "qr")]
                {
                    let external = match crate::abi::qr::create_external_qr_session(
                        runtime.handle(),
                        action,
                        &intent,
                        TRANSACTION_QR_TTL_SECONDS,
                    ) {
                        Ok(external) => external,
                        Err(error) => {
                            let _ =
                                runtime.engine().cancel_transaction_execution(execution_id);
                            return Err(error);
                        }
                    };
                    let registry_entry = ExternalExecutionEntry {
                        owner: runtime.handle(),
                        session_id: external.session_id.clone(),
                        attempt: 0,
                        state: ExternalExecutionState::AwaitingResponse,
                    };
                    if lock_external_executions()?
                        .insert(execution_id, registry_entry)
                        .is_some()
                    {
                        let _ = crate::abi::qr::cancel_unified_signing_session(
                            runtime.handle(),
                            &external.session_id,
                        );
                        let _ = runtime.engine().cancel_transaction_execution(execution_id);
                        return Err(FfiError::internal(
                            "transaction execution id registry collision",
                        ));
                    }
                    Ok(ResultPayload::TransactionExecution(
                        TransactionExecutionPayload::ExternalPending(
                            TransactionExternalSigningPending {
                                execution_id,
                                source_account_id,
                                call_data_hash,
                                external,
                            },
                        ),
                    ))
                }
            }
        }
    }

    /// Drive a reviewed CitizenChain transfer on this SDK instance. Operations
    /// return a preview, a transaction execution, an acknowledgement or one history record.
    ///
    /// # Safety
    /// The request view and request-ID output must be valid during the call.
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_onchain_transfer(
        handle: CitizenSdkHandle,
        request: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "transactions"))]
        {
            let _ = (handle, request, out_request_id);
            ffi_status(|| Err(FfiError::new(CitizenSdkErrorCode::Unsupported, "Transactions unavailable")))
        }
        #[cfg(feature = "transactions")]
        {
            use crate::transaction::transfer::{transfer_id, TransferRequest};
            ffi_status(|| {
                let runtime = ownership::get_instance(handle)?;
                let request: TransferRequest = serde_json::from_slice(&copy_view(request, "transfer request", 4096)?)
                    .map_err(|_| FfiError::invalid("Invalid transfer request"))?;
                // 确认可能一直等待交易终态，预览和历史查询使用短队列。
                let accept = if matches!(&request, TransferRequest::Confirm { .. }) {
                    accept_and_write_watch
                } else {
                    accept_and_write
                };
                accept(runtime, out_request_id, move |runtime: &std::sync::Arc<crate::runtime::Runtime>, request_id, cancellation| {
                    match request {
                        TransferRequest::Preview { draft } => {
                            let preview = runtime.drive(runtime.engine().preview_onchain_transfer(draft))??;
                            let data = serde_json::to_vec(&preview)
                                .map_err(|_| FfiError::internal("Cannot encode transfer preview"))?;
                            Ok(ResultPayload::Storage(Some(data)))
                        }
                        TransferRequest::Confirm { transfer_id: value } => {
                            let id = transfer_id(&value)?;
                            let run = || {
                                let request = super::diagnostic::Span::start("confirm_request");
                                runtime.drive(runtime.engine().confirm_onchain_transfer(id))??;
                                let result = execute_transaction(runtime, id, cancellation);
                                if result.is_ok() {
                                    request.finish();
                                }
                                result
                            };
                            if super::diagnostic::enabled() {
                                super::diagnostic::with_request(request_id, id.into_bytes(), run)
                            } else {
                                run()
                            }
                        }
                        TransferRequest::Cancel { transfer_id: value } => {
                            runtime.engine().cancel_onchain_transfer(transfer_id(&value)?)?;
                            Ok(ResultPayload::Storage(None))
                        }
                        TransferRequest::Record { transfer_id: value } => {
                            let id = TransactionExecutionId::try_new(transfer_id(&value)?.into_bytes())?;
                            let page = runtime.drive_local(runtime.engine().onchain_transfer_record(id))??;
                            Ok(ResultPayload::TransactionHistoryPage(page))
                        }
                    }
                })
            })
        }
    }

    #[no_mangle]
    /// 复用已冻结交易句柄和最终块查询输出的公民付 ABI。
    pub unsafe extern "C" fn citizensdk_citizenpay(
        handle: CitizenSdkHandle,
        request: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "transactions"))]
        {
            let _ = (handle, request, out_request_id);
            ffi_status(|| Err(FfiError::new(CitizenSdkErrorCode::Unsupported, "CitizenPay unavailable")))
        }
        #[cfg(feature = "transactions")]
        {
            use crate::citizenpay::{Request, Response};
            ffi_status(|| {
                let runtime = ownership::get_instance(handle)?;
                let request: Request = serde_json::from_slice(&copy_view(request, "CitizenPay request", crate::qr::MAX_QR_JSON_BYTES)?)
                    .map_err(|_| FfiError::invalid("Invalid CitizenPay request"))?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_provider_capabilities()?;
                    match runtime.drive(runtime.engine().citizenpay(request))?? {
                        Response::Prepared(summary) => {
                            let handle = match insert_prepared_transaction(runtime.handle(), summary) {
                                Ok(handle) => handle,
                                Err(error) => {
                                    let _ = runtime.engine().cancel_prepared_transaction(summary.preparation_id());
                                    return Err(error);
                                }
                            };
                            Ok(ResultPayload::PreparedTransaction(PreparedTransactionPayload { handle, summary }))
                        }
                        Response::Finalized(value) => {
                            let bytes = serde_json::to_vec(&value).map_err(|_| FfiError::internal("Cannot encode CitizenPay result"))?;
                            Ok(ResultPayload::Storage(Some(bytes)))
                        }
                    }
                })
            })
        }
    }

    #[no_mangle]
    /// 消耗绑定到一个冷交易执行的确切QR_V1响应。 / Consumes the exact QR_V1 response bound to one cold transaction execution.
    pub unsafe extern "C" fn citizensdk_transaction_execution_consume_qr_response(
        handle: CitizenSdkHandle,
        execution_id: *const CitizenSdkTransactionExecutionId,
        response: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(all(feature = "transactions", feature = "qr")))]
        {
            let _ = (handle, execution_id, response, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含交易 QR_V1",
                ))
            })
        }
        #[cfg(all(feature = "transactions", feature = "qr"))]
        {
            ffi_status(|| {
                require_output(out_request_id, "out_request_id")?;
                if execution_id.is_null() {
                    return Err(FfiError::invalid("execution_id is null"));
                }
                let id = TransactionExecutionId::try_new((*execution_id).bytes)?;
                let response = String::from_utf8(copy_view(
                    response,
                    "QR_V1 response",
                    crate::qr::MAX_QR_JSON_BYTES,
                )?)
                .map_err(|_| FfiError::invalid("QR_V1 response 必须是 UTF-8"))?;
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let (session_id, attempt) = {
                    let mut entries = lock_external_executions()?;
                    let entry = entries.get_mut(&id).ok_or_else(|| {
                        FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "transaction execution 不存在或已消费",
                        )
                    })?;
                    if entry.owner != handle {
                        return Err(FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "transaction execution 属于另一实例",
                        ));
                    }
                    if !matches!(entry.state, ExternalExecutionState::AwaitingResponse) {
                        return Err(FfiError::new(
                            CitizenSdkErrorCode::Conflict,
                            "transaction execution 已在消费或观察",
                        ));
                    }
                    entry.attempt = entry
                        .attempt
                        .checked_add(1)
                        .ok_or_else(|| FfiError::internal("回扫尝试编号已耗尽"))?;
                    entry.state = ExternalExecutionState::AdmissionPending;
                    (entry.session_id.clone(), entry.attempt)
                };

                let execution_cancellation = crate::transaction::execution::TransactionExecutionCancellation::default();
                let worker_cancellation = execution_cancellation.clone();
                let worker_session_id = session_id.clone();
                let mut request_id = 0;
                // 冷签回扫和热签确认都在观察池等待链上终态。
                let admission = accept_and_write_watch(
                    runtime.clone(),
                    &mut request_id,
                    move |runtime, _, request_cancellation| {
                        let mut cancellation = request_cancellation;
                        let mut signature_accepted = false;
                        let before = runtime.engine().transaction_rebind_wallet(id.into_bytes())?;
                        let outcome = track_wallet_change(runtime, before, || {
                            if worker_cancellation.is_cancelled() {
                                return Err(FfiError::new(
                                    CitizenSdkErrorCode::Cancelled,
                                    "交易回扫已取消",
                                ));
                            }
                            let receiver = cancellation
                                .as_mut()
                                .ok_or_else(|| FfiError::internal("交易取消通道缺失"))?;
                            if !matches!(receiver.try_recv(), Ok(None)) {
                                worker_cancellation.cancel();
                                return Err(FfiError::new(
                                    CitizenSdkErrorCode::Cancelled,
                                    "交易回扫已取消",
                                ));
                            }
                            let completion = crate::abi::qr::consume_external_qr_session(
                                runtime.handle(),
                                &worker_session_id,
                                &response,
                            )?;
                            signature_accepted = true;
                            let request_cancellation = cancellation.take().ok_or_else(|| {
                                FfiError::internal(
                                    "transaction execution cancellation channel is missing",
                                )
                            })?;
                            let notify = || { let _ = runtime.publish_history_changed(); };
                            let completed = runtime.drive(transaction_execution_or_cancellation(
                                runtime.engine().complete_external_with_notification(
                                    id,
                                    completion.signature(),
                                    worker_cancellation.clone(),
                                    Some(&notify),
                                ),
                                request_cancellation,
                                worker_cancellation.clone(),
                            ))??;
                            Ok(ResultPayload::TransactionExecution(
                                TransactionExecutionPayload::Completed(completed),
                            ))
                        });
                        if cancellation
                            .as_mut()
                            .is_some_and(|receiver| !matches!(receiver.try_recv(), Ok(None)))
                        {
                            worker_cancellation.cancel();
                        }
                        // 错码/错签名只结束本次请求，原请求仍有效时允许重扫；实际过期、取消和 / Wrong code/wrong signature only ends this request, and re-scanning is allowed when the original request is still valid; actual expiration, cancellation and
                        // 正确签名是终态。时钟暂不可用不等于过期，不擅自删除仍未消费的请求。 / The correct signature is the final state. The temporary unavailability of the clock does not mean that it has expired. Do not delete the request that has not been consumed without authorization.
                        let retry = !signature_accepted
                            && !worker_cancellation.is_cancelled()
                            && crate::abi::qr::external_qr_session_pending(
                                runtime.handle(),
                                &worker_session_id,
                            )
                            .unwrap_or(true);
                        let finish = finish_external_execution_attempt(
                            id,
                            runtime.handle(),
                            &worker_session_id,
                            attempt,
                            retry,
                        );
                        if finish == ExternalAttemptFinish::Terminal
                            && (!signature_accepted || outcome.is_err())
                        {
                            let _ = crate::abi::qr::cancel_unified_signing_session(
                                runtime.handle(),
                                &worker_session_id,
                            );
                            let _ = runtime.engine().cancel_transaction_execution(id);
                        }
                        outcome
                    },
                );
                if let Err(error) = admission {
                    if let Some(entry) = lock_external_executions()?.get_mut(&id) {
                        if entry.owner == handle
                            && entry.session_id == session_id
                            && entry.attempt == attempt
                            && matches!(entry.state, ExternalExecutionState::AdmissionPending)
                        {
                            entry.state = ExternalExecutionState::AwaitingResponse;
                        }
                    }
                    return Err(error);
                }

                // 工作线程可能已经返回可重扫结果，甚至新一轮已接纳；旧轮绝不能覆盖新轮状态。 / The working thread may have returned the re-scannable result, or even a new round has been accepted; the old round must not cover the new round state.
                // 接纳已成功时必须交付原request_id，不能因后置登记变化而藏掉真实请求。 / Once admission succeeds, deliver the original request_id; later registration changes must not hide the actual request.
                if let Ok(mut entries) = lock_external_executions() {
                    if let Some(entry) = entries.get_mut(&id) {
                        if entry.owner == handle
                            && entry.session_id == session_id
                            && entry.attempt == attempt
                            && matches!(entry.state, ExternalExecutionState::AdmissionPending)
                        {
                            entry.state = ExternalExecutionState::Active {
                                request_id,
                                cancellation: execution_cancellation,
                            };
                        }
                    }
                }
                ptr::write(out_request_id, request_id);
                Ok(())
            })
        }
    }

    #[no_mangle]
    /// 取消一项尚未广播的冷签执行及其 QR_V1 会话。 / Cancels one not-yet-broadcast cold execution and its QR_V1 session.
    pub unsafe extern "C" fn citizensdk_transaction_execution_cancel(
        handle: CitizenSdkHandle,
        execution_id: *const CitizenSdkTransactionExecutionId,
    ) -> i32 {
        #[cfg(not(all(feature = "transactions", feature = "qr")))]
        {
            let _ = (handle, execution_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含交易 QR_V1",
                ))
            })
        }
        #[cfg(all(feature = "transactions", feature = "qr"))]
        {
            ffi_status(|| {
                if execution_id.is_null() {
                    return Err(FfiError::invalid("execution_id is null"));
                }
                let id = TransactionExecutionId::try_new((*execution_id).bytes)?;
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let entry = {
                    let mut entries = lock_external_executions()?;
                    let entry = entries.get(&id).ok_or_else(|| {
                        FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "transaction execution 不存在或已消费",
                        )
                    })?;
                    if entry.owner != handle {
                        return Err(FfiError::new(
                            CitizenSdkErrorCode::InvalidHandle,
                            "transaction execution 属于另一实例",
                        ));
                    }
                    if matches!(entry.state, ExternalExecutionState::AdmissionPending) {
                        return Err(FfiError::new(
                            CitizenSdkErrorCode::Conflict,
                            "transaction execution 正在接受响应",
                        ));
                    }
                    entries.remove(&id).ok_or_else(|| {
                        FfiError::internal("transaction execution disappeared while locked")
                    })?
                };
                match entry.state {
                    ExternalExecutionState::AwaitingResponse => {
                        crate::abi::qr::cancel_unified_signing_session(handle, &entry.session_id)?;
                        runtime.engine().cancel_transaction_execution(id)?;
                    }
                    ExternalExecutionState::Active {
                        request_id,
                        cancellation,
                    } => {
                        cancellation.cancel();
                        if let Err(error) = runtime.request_cancel(request_id) {
                            // 删除注册后，完成可能会赢得比赛。 引擎 令牌仍然被取消，无法启动进一步的提供商操作。
                            // Completion may have won the race after registry removal. The Engine
                            // token remains cancelled and no further provider operation can start.
                            if error.code != CitizenSdkErrorCode::NotFound {
                                return Err(error);
                            }
                        }
                    }
                    ExternalExecutionState::AdmissionPending => unreachable!("checked while locked"),
                }
                Ok(())
            })
        }
    }

    /// 等待已经进入的宿主操作返回，再释放请求所有权。
    #[cfg(feature = "transactions")]
    async fn transaction_execution_or_cancellation<F, T>(
        execution: F,
        cancellation: crate::abi::requests::RequestCancellation,
        execution_cancellation: crate::transaction::execution::TransactionExecutionCancellation,
    ) -> FfiResult<T>
    where
        F: Future<Output = Result<T, crate::error::EngineError>>,
    {
        use futures_util::FutureExt;

        let execution = execution.fuse();
        let cancellation = cancellation.fuse();
        futures_util::pin_mut!(execution, cancellation);
        futures_util::select_biased! {
            _ = cancellation => {
                execution_cancellation.cancel();
                let _ = execution.await;
                Err(FfiError::new(
                    CitizenSdkErrorCode::Cancelled,
                    "transaction execution was cancelled after draining; durable pending/in-block facts were retained",
                ))
            },
            result = execution => result.map_err(FfiError::from),
        }
    }

    #[no_mangle]
    /// 从完成结果复制安全摘要及具有独立所有权的准备句柄。 / Copies the safe summary and independently-owned prepared handle from a completion result.
    ///
    /// # 安全 `out_info`必须包含支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain the supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_prepared_transaction(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkPreparedTransactionInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "prepared transaction info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::PreparedTransaction(payload) = owned.payload else {
                return Err(wrong_result("prepared transaction"));
            };
            let entry = lock_prepared_transactions()?
                .get(&payload.handle)
                .copied()
                .ok_or_else(|| {
                    FfiError::new(
                        CitizenSdkErrorCode::InvalidHandle,
                        "prepared transaction result refers to a released handle",
                    )
                })?;
            if entry.owner != owned.owner || entry.summary != payload.summary {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Integrity,
                    "prepared transaction result does not match its registry entry",
                ));
            }
            let summary = payload.summary;
            ptr::write(
                out_info,
                CitizenSdkPreparedTransactionInfo {
                    struct_size: std::mem::size_of::<CitizenSdkPreparedTransactionInfo>() as u32,
                    abi_version: CITIZENSDK_ABI_VERSION,
                    prepared_transaction: payload.handle,
                    preparation_id: summary.preparation_id().into_bytes(),
                    source_account_id: CitizenSdkAccountId {
                        bytes: summary.source_account_id().into_bytes(),
                    },
                    call_data_hash: summary.call_data_hash().into_bytes(),
                    best_block: block_to_abi(summary.best_block()),
                    runtime_spec_number: summary.runtime_version().spec_version(),
                    transaction_format_number: summary.runtime_version().transaction_version(),
                    nonce: summary.nonce(),
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 原子复制安全事务执行投影及其有界文本字段。 / Atomically copies the safe transaction execution projection and its bounded text fields.
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "C" fn citizensdk_result_get_transaction_execution(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkTransactionExecutionInfo,
        session_id_buffer: *mut u8,
        session_id_capacity: u64,
        out_session_id_required: *mut u64,
        transport_request_buffer: *mut u8,
        transport_request_capacity: u64,
        out_transport_request_required: *mut u64,
        reason_buffer: *mut u8,
        reason_capacity: u64,
        out_reason_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "transaction execution info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::TransactionExecution(execution) = &owned.payload else {
                return Err(wrong_result("transaction execution"));
            };
            let (info, session, request, reason) = transaction_execution_info(execution)?;
            copy_three_atomic(
                session,
                session_id_buffer,
                session_id_capacity,
                out_session_id_required,
                request,
                transport_request_buffer,
                transport_request_capacity,
                out_transport_request_required,
                reason,
                reason_buffer,
                reason_capacity,
                out_reason_required,
            )?;
            ptr::write(out_info, info);
            Ok(())
        })
    }

    type TransactionExecutionInfo<'a> = (
        CitizenSdkTransactionExecutionInfo,
        &'a [u8],
        &'a [u8],
        &'a [u8],
    );

    fn transaction_execution_info(
        execution: &TransactionExecutionPayload,
    ) -> FfiResult<TransactionExecutionInfo<'_>> {
        match execution {
            TransactionExecutionPayload::ExternalPending(pending) => Ok((
                CitizenSdkTransactionExecutionInfo {
                    status: CitizenSdkTransactionExecutionStatus::ExternalPending as u32,
                    transport: CitizenSdkExternalSignerTransport::QrV1 as u32,
                    execution_id: pending.execution_id.into_bytes(),
                    source_account_id: CitizenSdkAccountId {
                        bytes: pending.source_account_id.into_bytes(),
                    },
                    call_data_hash: pending.call_data_hash.into_bytes(),
                    expires_at: pending.external.expires_at,
                    session_id_len: pending.external.session_id.len() as u64,
                    transport_request_len: pending.external.transport_request.len() as u64,
                    ..CitizenSdkTransactionExecutionInfo::default()
                },
                pending.external.session_id.as_bytes(),
                pending.external.transport_request.as_bytes(),
                &[],
            )),
            TransactionExecutionPayload::Completed(completed) => {
                let mut info = CitizenSdkTransactionExecutionInfo {
                    execution_id: completed.execution_id().into_bytes(),
                    source_account_id: CitizenSdkAccountId {
                        bytes: completed.source_account_id().into_bytes(),
                    },
                    call_data_hash: completed.call_data_hash().into_bytes(),
                    transaction_hash: completed.transaction_hash().into_bytes(),
                    ..CitizenSdkTransactionExecutionInfo::default()
                };
                let reason = match completed.resolution() {
                    TransactionExecutionResolution::Finalized(conclusion) => {
                        let (status, block, index, failure) = match conclusion {
                            ExecutionConclusion::Success {
                                block,
                                extrinsic_index,
                            } => (
                                CitizenSdkTransactionExecutionStatus::FinalizedSuccess,
                                *block,
                                *extrinsic_index,
                                None,
                            ),
                            ExecutionConclusion::Failed {
                                block,
                                extrinsic_index,
                                failure,
                            } => (
                                CitizenSdkTransactionExecutionStatus::FinalizedFailed,
                                *block,
                                *extrinsic_index,
                                Some(failure),
                            ),
                            ExecutionConclusion::Unverified { .. } => {
                                return Err(FfiError::new(
                                    CitizenSdkErrorCode::Integrity,
                                    "unverified execution cannot cross ABI",
                                ));
                            }
                        };
                        info.status = status as u32;
                        info.has_block = 1;
                        info.has_extrinsic_index = 1;
                        info.block = block_to_abi(block);
                        info.extrinsic_index = index;
                        if let Some(failure) = failure {
                            info.has_dispatch_failure = 1;
                            info.dispatch_variant = u32::from(failure.variant());
                            if let Some(module) = failure.module() {
                                info.has_module_failure = 1;
                                info.pallet_index = u32::from(module.pallet_index());
                                info.error_index = u32::from(module.error_index());
                            }
                        }
                        &[][..]
                    }
                    TransactionExecutionResolution::PoolRejected {
                        reason,
                        replacement_hash,
                    } => {
                        info.status = CitizenSdkTransactionExecutionStatus::PoolRejected as u32;
                        info.pool_rejection_reason_len = reason.len() as u64;
                        if let Some(hash) = replacement_hash {
                            info.has_replacement_hash = 1;
                            info.replacement_hash = hash.into_bytes();
                        }
                        reason.as_bytes()
                    }
                };
                Ok((info, &[], &[], reason))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn copy_three_atomic(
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
        require_output(first_required, "session_id_required")?;
        require_output(second_required, "transport_request_required")?;
        require_output(third_required, "reason_required")?;
        for (bytes, buffer, capacity, name) in [
            (first, first_buffer, first_capacity, "session_id"),
            (second, second_buffer, second_capacity, "transport_request"),
            (third, third_buffer, third_capacity, "reason"),
        ] {
            let capacity = usize::try_from(capacity)
                .map_err(|_| FfiError::invalid(format!("{name} capacity too large")))?;
            if !bytes.is_empty()
                && (buffer.is_null() && capacity != 0 || !buffer.is_null() && capacity < bytes.len())
            {
                return Err(FfiError::invalid(format!("{name} buffer is too small")));
            }
        }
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
    mod tests {
    //! 验证交易资源归属、尝试代次、取消及安全结果投影和设备期限。 / Verify the ownership of transaction resources, attempt generation, cancellation and security result projection and device period.

    use super::*;
    use crate::transaction::ExecutionConclusion;
    use crate::chain::Hash32;
    use crate::chain::RuntimeVersion;
    use crate::transaction::TransactionExecutionCompleted;
    use crate::transaction::TransactionExecutionResolution;
    use crate::chain::VerifiedBlockRef;

    fn summary(seed: u8) -> PreparedTransactionSummary {
        PreparedTransactionSummary::try_new(
            TransactionPreparationId::try_new([seed; 16]).expect("preparation id"),
            AccountId32::from_bytes([seed; 32]),
            Hash32::from_bytes([seed.wrapping_add(1); 32]),
            VerifiedBlockRef::best(Hash32::from_bytes([seed.wrapping_add(2); 32]), 42),
            RuntimeVersion::new(7, 9),
            11,
        )
        .expect("summary")
    }

    #[cfg(all(feature = "transactions", feature = "qr"))]
    #[test]
    fn response_retry_is_owner_and_attempt_scoped_and_cancel_cannot_be_resurrected() {
        let id = TransactionExecutionId::try_new([0xe7; 16]).unwrap();
        let owner = u64::MAX - 111;
        lock_external_executions().unwrap().insert(
            id,
            ExternalExecutionEntry {
                owner,
                session_id: "synthetic-session".into(),
                attempt: 2,
                state: ExternalExecutionState::AdmissionPending,
            },
        );
        assert_eq!(
            finish_external_execution_attempt(id, owner, "synthetic-session", 1, false),
            ExternalAttemptFinish::Stale
        );
        assert_eq!(
            finish_external_execution_attempt(id, owner + 1, "synthetic-session", 2, true),
            ExternalAttemptFinish::Stale
        );
        assert_eq!(
            finish_external_execution_attempt(id, owner, "synthetic-session", 2, true),
            ExternalAttemptFinish::Retry
        );
        assert!(matches!(
            lock_external_executions().unwrap().get(&id).unwrap().state,
            ExternalExecutionState::AwaitingResponse
        ));
        lock_external_executions().unwrap().remove(&id);
        assert_eq!(
            finish_external_execution_attempt(id, owner, "synthetic-session", 2, true),
            ExternalAttemptFinish::Terminal
        );
        assert!(!lock_external_executions().unwrap().contains_key(&id));
    }

    #[test]
    fn handles_are_monotonic_owner_scoped_and_destroy_cleanup_is_exact() {
        let owner = u64::MAX - 100;
        let first = insert_prepared_transaction(owner, summary(1)).expect("first handle");
        let second = insert_prepared_transaction(owner, summary(2)).expect("second handle");
        assert_ne!(first, 0);
        assert!(second > first);
        assert_eq!(
            lock_prepared_transactions()
                .expect("registry")
                .get(&first)
                .expect("first entry")
                .owner,
            owner
        );
        drop_prepared_for_owner(owner);
        let registry = lock_prepared_transactions().expect("registry after cleanup");
        assert!(!registry.contains_key(&first));
        assert!(!registry.contains_key(&second));
    }

    #[test]
    fn transaction_execution_projection_is_a_closed_safe_union() {
        let execution_id = TransactionExecutionId::try_new([1; 16]).expect("execution id");
        let source = AccountId32::from_bytes([2; 32]);
        let call_hash = Hash32::from_bytes([3; 32]);
        let pending = TransactionExecutionPayload::ExternalPending(TransactionExternalSigningPending {
            execution_id,
            source_account_id: source,
            call_data_hash: call_hash,
            external: crate::abi::ownership::ExternalSigningPending {
                account_id: source,
                payload_hash: Hash32::from_bytes([4; 32]),
                expires_at: 123,
                session_id: "abcdefghijklmnop".to_owned(),
                transport_request: "QR_V1".to_owned(),
            },
        });
        let (info, session, request, reason) =
            transaction_execution_info(&pending).expect("pending projection");
        assert_eq!(
            info.status,
            CitizenSdkTransactionExecutionStatus::ExternalPending as u32
        );
        assert_eq!(
            info.transport,
            CitizenSdkExternalSignerTransport::QrV1 as u32
        );
        assert_eq!(info.transaction_hash, [0; 32]);
        assert_eq!(session, b"abcdefghijklmnop");
        assert_eq!(request, b"QR_V1");
        assert!(reason.is_empty());

        let finalized_block = VerifiedBlockRef::finalized(Hash32::from_bytes([5; 32]), 6);
        let completed = TransactionExecutionPayload::Completed(TransactionExecutionCompleted::new(
            execution_id,
            source,
            call_hash,
            Hash32::from_bytes([7; 32]),
            TransactionExecutionResolution::Finalized(ExecutionConclusion::Success {
                block: finalized_block,
                extrinsic_index: 8,
            }),
        ));
        let (info, session, request, reason) =
            transaction_execution_info(&completed).expect("finalized projection");
        assert_eq!(
            info.status,
            CitizenSdkTransactionExecutionStatus::FinalizedSuccess as u32
        );
        assert_eq!(
            info.transport,
            CitizenSdkExternalSignerTransport::None as u32
        );
        assert_eq!((info.has_block, info.has_extrinsic_index), (1, 1));
        assert_eq!(info.extrinsic_index, 8);
        assert!(session.is_empty() && request.is_empty() && reason.is_empty());

        let pool = TransactionExecutionPayload::Completed(TransactionExecutionCompleted::new(
            execution_id,
            source,
            call_hash,
            Hash32::from_bytes([9; 32]),
            TransactionExecutionResolution::PoolRejected {
                reason: "usurped".to_owned(),
                replacement_hash: Some(Hash32::from_bytes([10; 32])),
            },
        ));
        let (info, session, request, reason) =
            transaction_execution_info(&pool).expect("pool projection");
        assert_eq!(
            info.status,
            CitizenSdkTransactionExecutionStatus::PoolRejected as u32
        );
        assert_eq!(info.has_replacement_hash, 1);
        assert_eq!(reason, b"usurped");
        assert!(session.is_empty() && request.is_empty());
    }

    /// 交易二维码使用协议的签名期限，取消后不保留可消费会话。 / Transaction QR uses the protocol signing window and is no longer consumable after cancellation.
    #[cfg(all(feature = "transactions", feature = "qr"))]
    #[test]
    fn native_transaction_qr_session_uses_protocol_deadline() {
        let owner = u64::MAX - 300;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let intent = crate::sign::SigningIntent::try_new(
            AccountId32::from_bytes([0x31; 32]),
            vec![10, 9, 1],
            crate::sign::SigningTransform::SubstrateSigningPayload,
        )
        .unwrap();
        let request = crate::abi::qr::create_external_qr_session(
            owner,
            0x0a09,
            &intent,
            TRANSACTION_QR_TTL_SECONDS,
        )
        .unwrap();
        let after = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(request.expires_at >= now + TRANSACTION_QR_TTL_SECONDS
            && request.expires_at <= after + TRANSACTION_QR_TTL_SECONDS);
        assert!(crate::abi::qr::cancel_unified_signing_session(owner, &request.session_id).is_ok());
    }

    }

}
