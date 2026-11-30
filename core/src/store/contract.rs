//! 定义五类真实存储接口、CAS快照、密文状态和持久容量契约。 / Define five types of real storage interfaces, CAS snapshots, cidtext status and persistent capacity contracts.

#![forbid(unsafe_code)]

// 只接受系统金库密文信封、写入所有权与永久删除墓碑的专用仓储。 / Dedicated storage accepts only system-vault ciphertext envelopes, write ownership, and permanent deletion tombstones.

use crate::chain::AccountId32;
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::ContractFuture;
use crate::error::ContractResult;
use crate::wallet::vault::EncryptedSecretEnvelope;
use crate::wallet::vault::SecretRef;

/// 一个 SecretRef 的持久状态。 / A persistent state of SecretRef.
///
/// `Tombstone` 必须永久保留：它是跨 Engine/跨进程阻止 provisioning late writer 在 / `Tombstone` must be kept permanently: it is a cross-Engine/cross-process blocking provisioning late writer in
/// cleanup 完成后复活密文的唯一持久屏障。SecretRef 本身不可复用，因此墓碑不需要回收。 / After cleanup is completed, the only lasting barrier to revive the ciphertext. SecretRef itself cannot be reused, so the tombstone does not need to be recycled.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncryptedSecretBlobState {
    Vacant,
    Sealed {
        provisioning_operation_id: [u8; 16],
        envelope: EncryptedSecretEnvelope,
    },
    Tombstone {
        cleanup_operation_id: [u8; 16],
    },
}

impl EncryptedSecretBlobState {
    pub fn envelope(&self) -> Option<&EncryptedSecretEnvelope> {
        match self {
            Self::Sealed { envelope, .. } => Some(envelope),
            Self::Vacant | Self::Tombstone { .. } => None,
        }
    }

    pub const fn is_tombstone(&self) -> bool {
        matches!(self, Self::Tombstone { .. })
    }
}

/// 单个精确 SecretRef 的 CAS 快照。 / A single accurate CAS snapshot of SecretRef.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EncryptedSecretBlobSnapshot {
    revision: u64,
    state: EncryptedSecretBlobState,
}

impl EncryptedSecretBlobSnapshot {
    pub const fn empty() -> Self {
        Self {
            revision: 0,
            state: EncryptedSecretBlobState::Vacant,
        }
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub const fn state(&self) -> &EncryptedSecretBlobState {
        &self.state
    }

    pub fn envelope(&self) -> Option<&EncryptedSecretEnvelope> {
        self.state.envelope()
    }

    pub const fn is_tombstone(&self) -> bool {
        self.state.is_tombstone()
    }

    /// 在不发明过渡历史的情况下进行严格的持久重建。 / Strict persistence reconstruction without inventing transition history.
    ///
    /// 插槽只能在修订版0时空置，在修订版1时密封，以及一个 修订版1（空置清理）或修订版2（密封清理）的墓碑。 这故意比通用零件构造器更窄，并且是 仅在主机编解码器验证其完整输入后使用。
    /// A slot can only be vacant at revision 0, sealed at revision 1, and a
    /// tombstone at revision 1 (vacant cleanup) or revision 2 (sealed cleanup).
    /// This is intentionally narrower than a generic parts constructor and is
    /// used only after the host codec has validated its complete input.
    pub fn try_from_persisted_parts(
        revision: u64,
        state: EncryptedSecretBlobState,
    ) -> ContractResult<Self> {
        let valid = matches!(
            (revision, &state),
            (0, EncryptedSecretBlobState::Vacant)
                | (1, EncryptedSecretBlobState::Sealed { .. })
                | (1 | 2, EncryptedSecretBlobState::Tombstone { .. })
        );
        if !valid {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "设备密文持久 revision 与单向状态不一致",
            ));
        }
        Ok(Self { revision, state })
    }

    /// 生成唯一合法的下一 revision。墓碑是终态，任何 late writer 都不能复活该槽。 / Generate the only legal next revision. The tombstone is the final state, and no late writer can revive the slot.
    pub fn try_advance(
        &self,
        next: EncryptedSecretBlobState,
    ) -> ContractResult<EncryptedSecretBlobSnapshot> {
        let allowed = matches!(
            (&self.state, &next),
            (
                EncryptedSecretBlobState::Vacant,
                EncryptedSecretBlobState::Sealed { .. }
                    | EncryptedSecretBlobState::Tombstone { .. }
            ) | (
                EncryptedSecretBlobState::Sealed { .. },
                EncryptedSecretBlobState::Tombstone { .. }
            )
        );
        if !allowed {
            return Err(ContractError::new(
                ContractErrorCode::Conflict,
                "设备密文状态不得覆盖 sealed 值或越过永久 tombstone",
            ));
        }
        let revision = self.revision.checked_add(1).ok_or_else(|| {
            ContractError::new(ContractErrorCode::InvalidState, "设备密文 revision 已耗尽")
        })?;
        Ok(Self {
            revision,
            state: next,
        })
    }
}

/// 已加密秘密的精确身份仓储；API 在类型上拒绝 `SecretBuffer` 和普通明文字节。 / Encrypted secret precise identity warehousing; API rejects `SecretBuffer` and ordinary clear text segage in terms of type.
pub trait EncryptedSecretBlobStore: Send + Sync {
    /// 只读检查该账户在当前仓储全部钱包/代际/owner下是否仍有sealed秘密。 / Read-only check whether the account still has sealed secrets under all wallets/intergenerations/owners in the current storage.
    /// Vacant/Tombstone不算秘密；失败、取消或不可证明完整范围必须报错，不能返回false。 / Vacant/Tombstone is not a secret; failure, cancellation or unproof of the complete range must report an error and cannot return false.
    fn has_account_secret(&self, account_id: AccountId32) -> ContractFuture<'_, bool>;

    fn load(&self, secret_ref: SecretRef) -> ContractFuture<'_, EncryptedSecretBlobSnapshot>;

    /// 实现必须以 [`EncryptedSecretBlobSnapshot::try_advance`] 校验状态迁移；cleanup / The implementation must be migrated with [`EncryptedSecretBlobSnapshot::try_advance`] verification status; cleanup
    /// 必须写永久 `Tombstone`，不能物理删除成可再次写入的空槽。调用返回前必须回读 / Permanent `Tombstone` must be written, and cannot be physically deleted into an empty slot that can be written again. The call must be read back before returning.
    /// 确认完整候选状态。 / Confirm the complete candidate status.
    fn compare_and_swap(
        &self,
        secret_ref: SecretRef,
        expected_revision: u64,
        next: EncryptedSecretBlobState,
    ) -> ContractFuture<'_, EncryptedSecretBlobSnapshot>;
}

/// 带 CAS revision 的轻节点数据库快照。 / A snapshot of the light node database with CAS revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainDatabaseSnapshot {
    revision: u64,
    state: Option<ExportedChainState>,
}


impl ChainDatabaseSnapshot {
    pub const fn new(revision: u64, state: Option<ExportedChainState>) -> Self {
        Self { revision, state }
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn state(&self) -> Option<&ExportedChainState> {
        self.state.as_ref()
    }
}


/// 只保存公开轻节点数据库。钱包资料、历史、密文和明文秘密均不得进入本合同。 / Only save the public light node database. Wallet information, history, cytertext and plaintext secrets shall not be included in this contract.
pub trait ChainDatabaseStore: Send + Sync {
    fn load(&self) -> ContractFuture<'_, ChainDatabaseSnapshot>;

    /// 以 revision 原子提交；实现必须处理“写已落盘后抛错”的回读收敛。 / Commit atomically using revision; implementations must reread and reconcile a write that reached persistent storage before throwing.
    fn compare_and_swap(
        &self,
        expected_revision: u64,
        state: Option<ExportedChainState>,
    ) -> ContractFuture<'_, ChainDatabaseSnapshot>;
}


/// 跨平台宿主最多持久化 64 个准确块的 runtime context。 / The cross-platform host can persist up to 64 accurate blocks of runtime context.
///
/// 这是可重建性能缓存的资源上限，不限制 Core 当前内存可使用的 runtime metadata。 / This is the resource limit that can rebuild the performance cache, and does not limit the available runtime metadata of Core's current memory.
pub const MAX_PERSISTED_RUNTIME_CONTEXTS: usize = 64;


/// 单条持久 runtime cache 记录允许承载的 metadata 字节数。 / A single persistent runtime cache record allows the number of metadata bytes allowed to be carried.
///
/// 四个平台把完整 host record 限制为 8 MiB；扣除 56-byte host envelope 与 / Four platforms limit the complete host record to 8 MiB; deduct 56-byte host envelope and
/// 55-byte typed runtime context 字段后，剩余字节才能用于 metadata。更大的、但仍符合 / After the 55-byte typed runtime context field, the remaining bytes can be used for metadata. Bigger, but still in line with
/// [`crate::chain::MAX_RUNTIME_METADATA_BYTES`] 的 metadata 可以在 Core 内存中使用，不进入持久缓存。 / The metadata of [`crate::chain::MAX_RUNTIME_METADATA_BYTES`] can be used in Core memory without entering the persistent cache.
pub const MAX_PERSISTED_RUNTIME_METADATA_BYTES: usize = (8 * 1024 * 1024) - 56 - 55;


/// Runtime cache 只能按准确块哈希命中，不能只按 specVersion 猜测块身份。 / Runtime cache can only hit according to the exact block hash, and cannot only guess the block identity according to specVersion.
pub trait RuntimeCacheStore: Send + Sync {
    fn load(&self, block_hash: Hash32) -> ContractFuture<'_, Option<RuntimeContext>>;

    /// 写入的 context 自带同块 runtime version、transaction version 与 metadata。 / The written context has the same runtime version, transaction version and metadata.
    ///
    /// 实现必须把插入/替换和 FIFO 淘汰放在同一事务中，提交后至多保留 / Implement insertion/replacement and FIFO eviction in the same transaction, retaining at most
    /// [`MAX_PERSISTED_RUNTIME_CONTEXTS`] 条；相同 block hash 的替换只占一条。 / [`MAX_PERSISTED_RUNTIME_CONTEXTS`] entries; replacement for the same block hash occupies only one entry.
    fn store(&self, context: RuntimeContext) -> ContractFuture<'_, ()>;

    fn delete(&self, block_hash: Hash32) -> ContractFuture<'_, ()>;
}


/// 只保存 `WalletState`。冷账户没有秘密引用；助记词、母种子、mini-secret、私钥和签名 / Only save `WalletState`. There is no secret reference in the cold account; mnemonic phrase, parent seed, mini-secret, private key and signature
/// 均不属于该类型。宿主必须把完整状态作为一个 CAS 单元，不能把账户顺序另存为影子真源。 / All of them do not belong to this type. The host must take the complete state as a CAS unit, and cannot save the account order as a shadow source.
pub trait WalletProfileStore: Send + Sync {
    fn load(&self) -> ContractFuture<'_, WalletState>;

    /// `next.revision` 必须等于 `expected_revision + 1`，并以底层原子 CAS 提交。 / `next.revision` must be equal to `expected_revision + 1` and submitted with the bottom atom CAS.
    /// 写后异常必须完整回读：等于候选状态才收敛为成功，否则报告冲突/存储错误。 / After a write throws, reread the complete state: succeed only if it equals the candidate; otherwise report a conflict or storage error.
    fn compare_and_swap(
        &self,
        expected_revision: u64,
        next: WalletState,
    ) -> ContractFuture<'_, WalletState>;
}

pub trait TransactionHistoryStore: Send + Sync {
    fn load_index(&self) -> ContractFuture<'_, TransactionHistoryIndex>;

    fn load_record(
        &self,
        expected_revision: u64,
        execution_id: TransactionExecutionId,
    ) -> ContractFuture<'_, TransactionHistoryRecordSnapshot>;

    fn load_page(
        &self,
        expected_revision: u64,
        kind: TransactionHistoryQueryKind,
        before: Option<TransactionHistoryCursor>,
        limit: usize,
    ) -> ContractFuture<'_, TransactionHistoryRecordBatch>;

    fn compare_and_swap(
        &self,
        mutation: TransactionHistoryMutation,
    ) -> ContractFuture<'_, TransactionHistoryIndex>;
}
use crate::chain::{Hash32, RuntimeContext, ExportedChainState};
use crate::wallet::model::WalletState;
use crate::transaction::{TransactionHistoryIndex, TransactionHistoryRecordSnapshot, TransactionHistoryRecordBatch, TransactionHistoryMutation, TransactionExecutionId};

use crate::transaction::{TransactionHistoryQueryKind, TransactionHistoryCursor};
