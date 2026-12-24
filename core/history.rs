//! 以通用执行事实维护持久交易历史、分页、修订和并发更新。 / Maintain persistent transaction history, paging, revision and soncurrent updates with general execution facts.

use std::sync::Arc;
use std::sync::OnceLock;

use crate::chain::AccountId32;
use crate::error::ContractErrorCode;
use crate::chain::Hash32;
use crate::transaction::HistoryTransactionStatus;
use crate::chain::RuntimeVersion;
use crate::transaction::SignedExtrinsic;
use crate::transaction::TransactionExecutionId;
use crate::transaction::TransactionExecutionRecord;
use crate::transaction::TransactionHistoryCursor;
use crate::transaction::TransactionHistoryIndex;
use crate::transaction::TransactionHistoryMutation;
use crate::transaction::TransactionHistoryPage;
use crate::transaction::TransactionHistoryQueryKind;
use crate::transaction::TransactionHistoryRecord;
use crate::transaction::TransactionHistoryRecordBatch;
use crate::store::contract::TransactionHistoryStore;
use crate::chain::VerifiedBlockRef;
use crate::transaction::MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES;
use crate::transaction::MAX_TRANSACTION_HISTORY_PAGE_SIZE;
use crate::transaction::MAX_TRANSACTION_HISTORY_RECORDS;
use futures::lock::Mutex as AsyncMutex;

use crate::error::EngineError;
use crate::wallet::WalletClock;

const MAX_HISTORY_CAS_ATTEMPTS: usize = 8;
static HISTORY_MUTATION_GATE: OnceLock<AsyncMutex<()>> = OnceLock::new();

fn history_mutation_gate() -> &'static AsyncMutex<()> {
    HISTORY_MUTATION_GATE.get_or_init(|| AsyncMutex::new(()))
}

#[cfg(feature = "chain")]
#[derive(Default)]
pub(crate) struct HistoryCoordination {
    terminal_updates: tokio::sync::Notify,
    watching: parking_lot::Mutex<std::collections::HashSet<TransactionExecutionId>>,
}

#[cfg(feature = "chain")]
pub(crate) struct HistoryWatch<'a> {
    coordination: &'a HistoryCoordination,
    execution_id: TransactionExecutionId,
}

#[cfg(feature = "chain")]
impl Drop for HistoryWatch<'_> {
    fn drop(&mut self) {
        self.coordination.watching.lock().remove(&self.execution_id);
    }
}

#[derive(Clone)]
pub struct TransactionHistoryService {
    store: Arc<dyn TransactionHistoryStore>,
    clock: Arc<dyn WalletClock>,
    #[cfg(feature = "chain")]
    coordination: Option<Arc<HistoryCoordination>>,
}

impl TransactionHistoryService {
    pub fn new(store: Arc<dyn TransactionHistoryStore>, clock: Arc<dyn WalletClock>) -> Self {
        Self {
            store,
            clock,
            #[cfg(feature = "chain")]
            coordination: None,
        }
    }

    #[cfg(feature = "chain")]
    pub(crate) fn with_coordination(mut self, coordination: Arc<HistoryCoordination>) -> Self {
        self.coordination = Some(coordination);
        self
    }

    /// 原执行正在提交或观察时，后台只核验，不重复广播。
    #[cfg(feature = "chain")]
    pub(crate) fn watch_execution(
        &self,
        execution_id: TransactionExecutionId,
    ) -> Result<Option<HistoryWatch<'_>>, EngineError> {
        let Some(coordination) = &self.coordination else {
            return Ok(None);
        };
        if !coordination.watching.lock().insert(execution_id) {
            return Err(conflict("原交易仍在提交或观察"));
        }
        Ok(Some(HistoryWatch { coordination, execution_id }))
    }

    /// 热钱包解锁或冷签二维码会话之前执行只读准入检查。提交 pending 记录前，在变更准入门内再次执行相同检查。
    /// Performs read-only admission before a hot-wallet unlock or cold QR
    /// session. The same checks are repeated under the mutation gate before a
    /// pending record is committed.
    pub(crate) async fn preflight_execution_before_signing(
        &self,
        account_id: AccountId32,
        call_data_bytes: usize,
        signed_extrinsic_bytes: usize,
    ) -> Result<(), EngineError> {
        use crate::transaction::diagnostic;
        let wait = diagnostic::Span::start("sign_history_gate_wait");
        let _guard = history_mutation_gate().lock().await;
        wait.finish();
        let index = diagnostic::measure("sign_history_index", self.index()).await?;
        diagnostic::measure("sign_history_open_check",
            self.require_no_open_account_or_duplicate_hash(index, account_id, None),
        ).await?;
        let candidate_weight = TransactionExecutionRecord::try_durable_weight_for_lengths(
            call_data_bytes,
            signed_extrinsic_bytes,
        )?;
        if index.open_count() >= MAX_TRANSACTION_HISTORY_RECORDS
            || index
                .open_weight_bytes()
                .checked_add(candidate_weight)
                .is_none_or(|weight| weight > MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES)
        {
            return Err(error(
                ContractErrorCode::Conflict,
                "transaction history 资源预算不足且 open record 不可驱逐",
            ));
        }
        Ok(())
    }

    /// 在提供者之前，原子地持续精确的回收材料 打电话。 开放的记录永远不会被驱逐；只有最古老的保留- 终端记录在同一修订过渡中被删除。
    /// Atomically persists exact recovery material before the provider is
    /// called. Open records are never evicted; only the oldest retention-
    /// terminal records are deleted in the same revision transition.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_execution_before_broadcast(
        &self,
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
    ) -> Result<TransactionHistoryIndex, EngineError> {
        let _guard = history_mutation_gate().lock().await;
        let now = self.clock.now_millis()?;
        let candidate = TransactionExecutionRecord::try_new(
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
            HistoryTransactionStatus::Pending,
            now,
            now,
        )?;

        for _ in 0..MAX_HISTORY_CAS_ATTEMPTS {
            let current = self.index().await?;
            if let Some(existing) = self.record_at(current, candidate.execution_id()).await? {
                existing.require_same_submission_facts(&candidate)?;
                return if matches!(existing.status(), HistoryTransactionStatus::Pending) {
                    Ok(current)
                } else {
                    Err(error(
                        ContractErrorCode::InvalidState,
                        "通用交易已离开 Pending",
                    ))
                };
            }
            self.require_no_open_account_or_duplicate_hash(
                current,
                account_id,
                Some(transaction_hash),
            )
            .await?;
            let deletes = self.make_room(current, &candidate).await?;
            let removed_weight = deletes.iter().try_fold(0_usize, |total, record| {
                total
                    .checked_add(record.durable_weight_bytes())
                    .ok_or_else(|| integrity("transaction history 驱逐资源权重溢出"))
            })?;
            let next_count = current
                .record_count()
                .checked_sub(deletes.len())
                .and_then(|count| count.checked_add(1))
                .ok_or_else(|| integrity("transaction history 记录数量溢出"))?;
            let next_weight = current
                .durable_weight_bytes()
                .checked_sub(removed_weight)
                .and_then(|weight| weight.checked_add(candidate.durable_weight_bytes()))
                .ok_or_else(|| integrity("transaction history 资源权重溢出"))?;
            let next_index = TransactionHistoryIndex::try_new(
                next_revision(current.revision())?,
                next_count,
                next_weight,
                current
                    .open_count()
                    .checked_add(1)
                    .ok_or_else(|| integrity("transaction history open 数量溢出"))?,
                current
                    .open_weight_bytes()
                    .checked_add(candidate.durable_weight_bytes())
                    .ok_or_else(|| integrity("transaction history open 权重溢出"))?,
            )?;
            let mutation = TransactionHistoryMutation::try_new(
                current.revision(),
                next_index,
                deletes
                    .iter()
                    .map(TransactionExecutionRecord::execution_id)
                    .collect(),
                vec![candidate.clone()],
            )?;
            match self.commit(mutation).await {
                Ok(index) => return Ok(index),
                Err(failure) if failure.contract_code() == Some(ContractErrorCode::Conflict) => {
                    continue
                }
                Err(failure) => return Err(failure),
            }
        }
        Err(conflict("交易历史 CAS 超过 8 次仍冲突"))
    }

    pub(crate) async fn require_execution_snapshot(
        &self,
        execution_id: TransactionExecutionId,
    ) -> Result<(TransactionHistoryIndex, TransactionExecutionRecord), EngineError> {
        let index = self.index().await?;
        let record = self
            .record_at(index, execution_id)
            .await?
            .ok_or_else(|| error(ContractErrorCode::NotFound, "通用交易恢复记录不存在"))?;
        Ok((index, record))
    }

    /// 等待后台写入最终结果。先注册通知，再读取同一条持久记录。
    #[cfg(feature = "chain")]
    pub(crate) async fn wait_for_finalized_execution(
        &self,
        execution_id: TransactionExecutionId,
        transaction_hash: Hash32,
        block: crate::chain::FinalizedBlockRef,
    ) -> Result<Option<ExecutionConclusion>, EngineError> {
        let Some(coordination) = &self.coordination else {
            return Ok(None);
        };
        // 原生 SDK 由 provider 的 Tokio 运行时驱动，后台线程独立写入结果。
        if tokio::runtime::Handle::try_current().is_err() {
            return Ok(None);
        }
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let changed = coordination.terminal_updates.notified();
                let (_, record) = {
                    let _guard = history_mutation_gate().lock().await;
                    self.require_execution_snapshot(execution_id).await?
                };
                if record.transaction_hash() != transaction_hash
                    || record.status().finalized_inclusion() != Some(block.verified())
                {
                    return Err(integrity("后台核验结果与原交易或最终块不一致"));
                }
                if let HistoryTransactionStatus::Execution(conclusion) = record.status() {
                    return Ok(Some(conclusion.clone()));
                }
                changed.await;
            }
        })
        .await;
        result.unwrap_or(Ok(None))
    }

    /// 验证底层提交路径不能绕过已持久化的待处理授权。此少见保护只扫描有界页面，绝不物化或改写完整历史值。
    /// Verifies that the low-level submit path cannot bypass a durable pending
    /// authorization. This uncommon guard scans bounded pages without ever
    /// materializing or rewriting the complete history value.
    pub(crate) async fn require_recorded_before_broadcast(
        &self,
        transaction_hash: Hash32,
    ) -> Result<TransactionExecutionRecord, EngineError> {
        let index = self.index().await?;
        let mut before = None;
        let mut found = None;
        loop {
            let batch = self
                .batch_at(
                    index,
                    TransactionHistoryQueryKind::Newest,
                    before,
                    MAX_TRANSACTION_HISTORY_PAGE_SIZE,
                )
                .await?;
            for record in batch.records() {
                if record.transaction_hash() == transaction_hash {
                    if found.is_some() {
                        return Err(integrity("transactionHash 对应多条通用交易记录"));
                    }
                    found = Some(record.clone());
                }
            }
            if !batch.has_more() {
                break;
            }
            before = batch.records().last().map(record_cursor);
        }
        match found {
            Some(record) if matches!(record.status(), HistoryTransactionStatus::Pending) => {
                Ok(record)
            }
            Some(record) => Err(error(
                ContractErrorCode::InvalidState,
                format!(
                    "通用交易已经离开 Pending：{}",
                    record.status().persisted_name().unwrap_or("invalid")
                ),
            )),
            None => Err(error(
                ContractErrorCode::InvalidState,
                "通用交易必须先持久化再广播",
            )),
        }
    }

    pub(crate) async fn update_execution_status(
        &self,
        execution_id: TransactionExecutionId,
        status: HistoryTransactionStatus,
    ) -> Result<TransactionHistoryIndex, EngineError> {
        let _guard = history_mutation_gate().lock().await;
        let now = self.clock.now_millis()?;
        for _ in 0..MAX_HISTORY_CAS_ATTEMPTS {
            let current = self.index().await?;
            let record = self
                .record_at(current, execution_id)
                .await?
                .ok_or_else(|| error(ContractErrorCode::NotFound, "通用交易恢复记录不存在"))?;
            if record.status() == &status {
                return Ok(current);
            }
            // 前台观察落后于后台时，保留已验证的最终块和执行结果。
            if let (Some(finalized), HistoryTransactionStatus::InBlock { block }) =
                (record.status().finalized_inclusion(), &status)
            {
                if !block.is_finalized() || *block == finalized {
                    return Ok(current);
                }
            }
            let next_record = record.try_with_status(status.clone(), now)?;
            let became_terminal = !record.status().is_retention_terminal()
                && next_record.status().is_retention_terminal();
            let (open_count, open_weight) = if became_terminal {
                (
                    current
                        .open_count()
                        .checked_sub(1)
                        .ok_or_else(|| integrity("transaction history open 数量下溢"))?,
                    current
                        .open_weight_bytes()
                        .checked_sub(record.durable_weight_bytes())
                        .ok_or_else(|| integrity("transaction history open 权重下溢"))?,
                )
            } else {
                (current.open_count(), current.open_weight_bytes())
            };
            let next_index = TransactionHistoryIndex::try_new(
                next_revision(current.revision())?,
                current.record_count(),
                current.durable_weight_bytes(),
                open_count,
                open_weight,
            )?;
            let mutation = TransactionHistoryMutation::try_new(
                current.revision(),
                next_index,
                Vec::new(),
                vec![next_record],
            )?;
            match self.commit(mutation).await {
                Ok(index) => {
                    #[cfg(feature = "chain")]
                    if let (true, Some(coordination)) = (status.is_chain_terminal(), &self.coordination) {
                        coordination.terminal_updates.notify_waiters();
                    }
                    return Ok(index);
                }
                Err(failure) if failure.contract_code() == Some(ContractErrorCode::Conflict) => {
                    continue
                }
                Err(failure) => return Err(failure),
            }
        }
        Err(conflict("交易历史 CAS 超过 8 次仍冲突"))
    }

    pub(crate) async fn index(&self) -> Result<TransactionHistoryIndex, EngineError> {
        self.store.load_index().await.map_err(EngineError::from)
    }

    pub(crate) async fn page(
        &self,
        before: Option<TransactionExecutionId>,
        limit: usize,
    ) -> Result<TransactionHistoryPage, EngineError> {
        if !(1..=MAX_TRANSACTION_HISTORY_PAGE_SIZE).contains(&limit) {
            return Err(error(
                ContractErrorCode::InvalidArgument,
                "transaction history limit 必须为 1..100",
            ));
        }
        let index = self.index().await?;
        let before = match before {
            None => None,
            Some(execution_id) => Some(record_cursor(
                &self.record_at(index, execution_id).await?.ok_or_else(|| {
                    error(
                        ContractErrorCode::NotFound,
                        "beforeExecutionId 不属于当前 transaction history 快照",
                    )
                })?,
            )),
        };
        let batch = self
            .batch_at(index, TransactionHistoryQueryKind::Newest, before, limit)
            .await?;
        let records = batch
            .records()
            .iter()
            .map(TransactionHistoryRecord::from)
            .collect::<Vec<_>>();
        let next = batch
            .has_more()
            .then(|| records.last().map(TransactionHistoryRecord::execution_id))
            .flatten();
        Ok(TransactionHistoryPage::new(index.revision(), records, next))
    }

    pub(crate) async fn open_batch(
        &self,
        limit: usize,
    ) -> Result<(TransactionHistoryIndex, Vec<TransactionExecutionRecord>), EngineError> {
        if !(1..=MAX_TRANSACTION_HISTORY_PAGE_SIZE).contains(&limit) {
            return Err(error(
                ContractErrorCode::InvalidArgument,
                "transaction history recovery limit 必须为 1..100",
            ));
        }
        let index = self.index().await?;
        let batch = self
            .batch_at(
                index,
                TransactionHistoryQueryKind::OldestReconcilable,
                None,
                limit,
            )
            .await?;
        Ok((index, batch.records().to_vec()))
    }

    pub(crate) async fn execution_page(
        &self,
        id: TransactionExecutionId,
    ) -> Result<TransactionHistoryPage, EngineError> {
        let index = self.index().await?;
        let records = self.record_at(index, id).await?
            .map(|record| TransactionHistoryRecord::from(&record))
            .into_iter().collect();
        Ok(TransactionHistoryPage::new(index.revision(), records, None))
    }

    async fn record_at(
        &self,
        index: TransactionHistoryIndex,
        execution_id: TransactionExecutionId,
    ) -> Result<Option<TransactionExecutionRecord>, EngineError> {
        let snapshot = self
            .store
            .load_record(index.revision(), execution_id)
            .await?;
        if snapshot.index() != index {
            return Err(integrity("transaction history record 查询汇总不一致"));
        }
        if snapshot
            .record()
            .is_some_and(|record| record.execution_id() != execution_id)
        {
            return Err(integrity(
                "transaction history record 查询返回错误 executionId",
            ));
        }
        Ok(snapshot.into_record())
    }

    async fn batch_at(
        &self,
        index: TransactionHistoryIndex,
        kind: TransactionHistoryQueryKind,
        before: Option<TransactionHistoryCursor>,
        limit: usize,
    ) -> Result<TransactionHistoryRecordBatch, EngineError> {
        let batch = self
            .store
            .load_page(index.revision(), kind, before, limit)
            .await?;
        if batch.index() != index {
            return Err(integrity("transaction history page 查询汇总不一致"));
        }
        validate_batch(kind, before, batch.records())?;
        Ok(batch)
    }

    async fn require_no_open_account_or_duplicate_hash(
        &self,
        index: TransactionHistoryIndex,
        account_id: AccountId32,
        transaction_hash: Option<Hash32>,
    ) -> Result<(), EngineError> {
        let mut before = None;
        loop {
            let batch = self
                .batch_at(
                    index,
                    TransactionHistoryQueryKind::Newest,
                    before,
                    MAX_TRANSACTION_HISTORY_PAGE_SIZE,
                )
                .await?;
            for record in batch.records() {
                if record.account_id() == account_id && !record.status().is_retention_terminal() {
                    return Err(conflict("同一账户已有 Pending/InBlock 交易"));
                }
                if transaction_hash.is_some_and(|hash| record.transaction_hash() == hash) {
                    return Err(error(
                        ContractErrorCode::InvalidArgument,
                        "transactionHash 已属于另一通用 execution",
                    ));
                }
            }
            if !batch.has_more() {
                return Ok(());
            }
            before = batch.records().last().map(record_cursor);
        }
    }

    async fn make_room(
        &self,
        index: TransactionHistoryIndex,
        candidate: &TransactionExecutionRecord,
    ) -> Result<Vec<TransactionExecutionRecord>, EngineError> {
        if candidate.durable_weight_bytes() > MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES {
            return Err(error(
                ContractErrorCode::InvalidArgument,
                "单条通用交易超过 transaction history 持久化资源预算",
            ));
        }
        let mut next_count = index.record_count();
        let mut next_weight = index.durable_weight_bytes();
        let mut deletes = Vec::new();
        let mut before = None;
        loop {
            if next_count < MAX_TRANSACTION_HISTORY_RECORDS
                && next_weight
                    .checked_add(candidate.durable_weight_bytes())
                    .is_some_and(|weight| weight <= MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES)
            {
                return Ok(deletes);
            }
            let batch = self
                .batch_at(
                    index,
                    TransactionHistoryQueryKind::OldestRetentionTerminal,
                    before,
                    MAX_TRANSACTION_HISTORY_PAGE_SIZE,
                )
                .await?;
            if batch.records().is_empty() {
                return Err(conflict(
                    "transaction history 条数或资源预算已满且没有可驱逐的终态记录",
                ));
            }
            for record in batch.records() {
                deletes.push(record.clone());
                next_count = next_count
                    .checked_sub(1)
                    .ok_or_else(|| integrity("transaction history 记录数量下溢"))?;
                next_weight = next_weight
                    .checked_sub(record.durable_weight_bytes())
                    .ok_or_else(|| integrity("transaction history 资源权重下溢"))?;
                if next_count < MAX_TRANSACTION_HISTORY_RECORDS
                    && next_weight
                        .checked_add(candidate.durable_weight_bytes())
                        .is_some_and(|weight| {
                            weight <= MAX_TRANSACTION_HISTORY_DURABLE_WEIGHT_BYTES
                        })
                {
                    return Ok(deletes);
                }
            }
            if !batch.has_more() {
                return Err(conflict(
                    "transaction history 资源预算不足且 open record 不可驱逐",
                ));
            }
            before = batch.records().last().map(record_cursor);
        }
    }

    async fn commit(
        &self,
        mutation: TransactionHistoryMutation,
    ) -> Result<TransactionHistoryIndex, EngineError> {
        let expected = mutation.next_index();
        match self.store.compare_and_swap(mutation.clone()).await {
            Ok(observed) if observed == expected => Ok(observed),
            Ok(_) => Err(integrity("交易历史 mutation 返回的 index 与候选不一致")),
            Err(write_error) => {
                let observed = self.store.load_index().await;
                if observed.as_ref().is_ok_and(|index| index == &expected)
                    && self.mutation_visible(expected, &mutation).await?
                {
                    Ok(expected)
                } else {
                    Err(EngineError::from(write_error))
                }
            }
        }
    }

    async fn mutation_visible(
        &self,
        index: TransactionHistoryIndex,
        mutation: &TransactionHistoryMutation,
    ) -> Result<bool, EngineError> {
        for execution_id in mutation.deletes() {
            if self.record_at(index, *execution_id).await?.is_some() {
                return Ok(false);
            }
        }
        for candidate in mutation.upserts() {
            if self
                .record_at(index, candidate.execution_id())
                .await?
                .as_ref()
                != Some(candidate)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn record_cursor(record: &TransactionExecutionRecord) -> TransactionHistoryCursor {
    TransactionHistoryCursor::new(record.created_at_millis(), record.execution_id())
}

fn validate_batch(
    kind: TransactionHistoryQueryKind,
    before: Option<TransactionHistoryCursor>,
    records: &[TransactionExecutionRecord],
) -> Result<(), EngineError> {
    for record in records {
        match kind {
            TransactionHistoryQueryKind::Newest => {}
            TransactionHistoryQueryKind::OldestRetentionTerminal
                if !record.status().is_retention_terminal() =>
            {
                return Err(integrity("history terminal 查询返回非终态记录"));
            }
            TransactionHistoryQueryKind::OldestReconcilable
                if record.status().is_chain_terminal() =>
            {
                return Err(integrity("history recovery 查询返回链终态记录"));
            }
            _ => {}
        }
    }
    for pair in records.windows(2) {
        let left = record_cursor(&pair[0]);
        let right = record_cursor(&pair[1]);
        let ordered = match kind {
            TransactionHistoryQueryKind::Newest => {
                (left.created_at_millis(), left.execution_id())
                    > (right.created_at_millis(), right.execution_id())
            }
            _ => {
                (left.created_at_millis(), left.execution_id())
                    < (right.created_at_millis(), right.execution_id())
            }
        };
        if !ordered {
            return Err(integrity("history page 排序或 executionId 唯一性无效"));
        }
    }
    if let (Some(cursor), Some(first)) = (before, records.first()) {
        let first = record_cursor(first);
        let after_cursor = match kind {
            TransactionHistoryQueryKind::Newest => {
                (first.created_at_millis(), first.execution_id())
                    < (cursor.created_at_millis(), cursor.execution_id())
            }
            _ => {
                (first.created_at_millis(), first.execution_id())
                    > (cursor.created_at_millis(), cursor.execution_id())
            }
        };
        if !after_cursor {
            return Err(integrity("history page 没有严格越过请求游标"));
        }
    }
    Ok(())
}

fn next_revision(revision: u64) -> Result<u64, EngineError> {
    revision
        .checked_add(1)
        .ok_or_else(|| error(ContractErrorCode::InvalidState, "交易历史 revision 已耗尽"))
}

fn conflict(message: impl Into<String>) -> EngineError {
    error(ContractErrorCode::Conflict, message)
}

fn integrity(message: impl Into<String>) -> EngineError {
    error(ContractErrorCode::Integrity, message)
}

fn error(code: ContractErrorCode, message: impl Into<String>) -> EngineError {
    EngineError::contract(code, message)
}

// 按准确区块和System结果确认已提交交易，并有界恢复原始交易广播。 / Confirm that the transaction has been submitted according to the accurate block and System results, and restore the original transaction broadcast with a boundary.

#[cfg(feature = "chain")]
use std::collections::BTreeMap;
#[cfg(feature = "chain")]
use std::collections::BTreeSet;

#[cfg(feature = "chain")]
use crate::chain::validated_finalized_block_range_len;

#[cfg(feature = "chain")]
use crate::transaction::ExecutionConclusion;
#[cfg(feature = "chain")]
use crate::chain::VerifiedChainClient;
#[cfg(feature = "chain")]
use crate::chain::MAX_FINALIZED_BLOCKS_PER_BATCH;
#[cfg(feature = "chain")]
use crate::transaction::MAX_TRANSACTION_HISTORY_SYNC_BATCH;

#[cfg(feature = "chain")]
use crate::chain::account::verified_identity;
#[cfg(feature = "chain")]
use crate::chain::account::verified_runtime_context;
#[cfg(feature = "chain")]
use crate::transaction::outcome::signed_extrinsic_hash;
#[cfg(feature = "chain")]
use crate::chain::codec::SYSTEM_EVENTS_STORAGE_KEY;
#[cfg(feature = "chain")]
use crate::transaction::outcome::verify_transaction_outcome;
#[cfg(feature = "chain")]
use crate::transaction::outcome::TransactionEvidence;
#[cfg(feature = "chain")]
use crate::transaction::prepare::validate_persisted_transaction_execution;

/// Engine 生命周期栅栏；每次外部 await 之后都执行此检查。 / Engine lifecycle fence; every external await is followed by this check.
#[cfg(feature = "chain")]
pub(crate) trait FinalizedHistoryRunGuard: Send + Sync {
    fn ensure_current(&self) -> Result<(), EngineError>;
    fn poll_cancelled(&self, _: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        std::task::Poll::Pending
    }
}

/// 取消只包裹 provider 工作；存储 CAS 操作始终排空。 / Cancellation wraps provider work only. Store CAS operations always drain.
#[cfg(feature = "chain")]
pub(crate) async fn cancellable_chain<T>(
    future: impl std::future::Future<Output = T>,
    guard: &dyn FinalizedHistoryRunGuard,
) -> Result<T, EngineError> {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|context| {
        if guard.poll_cancelled(context).is_ready() {
            return std::task::Poll::Ready(Err(invalid_state(
                "transaction history generation was cancelled",
            )));
        }
        future.as_mut().poll(context).map(Ok)
    })
    .await
}

#[cfg(feature = "chain")]
pub(crate) struct FinalizedHistoryRuntime {
    chain_client: Arc<dyn VerifiedChainClient>,
    history: TransactionHistoryService,
}

#[cfg(feature = "chain")]
impl FinalizedHistoryRuntime {
    pub(crate) const fn new(
        chain_client: Arc<dyn VerifiedChainClient>,
        history: TransactionHistoryService,
    ) -> Self {
        Self {
            chain_client,
            history,
        }
    }

    pub(crate) async fn reconcile_generic_execution_batch(
        &self,
        positions: &mut BTreeMap<TransactionExecutionId, u64>,
        rebroadcasted: &mut BTreeSet<TransactionExecutionId>,

        guard: &dyn FinalizedHistoryRunGuard,
    ) -> Result<TransactionHistoryIndex, EngineError> {
        guard.ensure_current()?;
        let (initial_index, candidates) = self
            .history
            .open_batch(MAX_TRANSACTION_HISTORY_SYNC_BATCH)
            .await?;
        guard.ensure_current()?;
        let candidate_ids = candidates
            .iter()
            .map(|record| record.execution_id())
            .collect::<BTreeSet<_>>();
        positions.retain(|id, _| candidate_ids.contains(id));
        rebroadcasted.retain(|id| candidate_ids.contains(id));
        if candidates.is_empty() {
            return Ok(initial_index);
        }

        let finalized_head =
            cancellable_chain(self.chain_client.get_finalized_head(), guard).await??;
        guard.ensure_current()?;
        for record in &candidates {
            if let Some(block) = record.status().finalized_inclusion() {
                positions.insert(record.execution_id(), block.number());
                continue;
            }
            let floor = match record.status() {
                HistoryTransactionStatus::InBlock { block } => block.number(),
                _ => record.block().number(),
            };
            positions.entry(record.execution_id()).or_insert(floor);
        }

        let mut reached_head = true;
        if let Some(start) = positions
            .values()
            .copied()
            .filter(|height| *height <= finalized_head.number())
            .min()
        {
            let end = finalized_head
                .number()
                .min(start.saturating_add(MAX_FINALIZED_BLOCKS_PER_BATCH - 1));
            reached_head = end == finalized_head.number();
            let blocks =
                cancellable_chain(self.chain_client.get_finalized_blocks_at(start, end), guard)
                    .await??;
            if blocks.len() != validated_finalized_block_range_len(start, end)? {
                return Err(integrity(
                    "generic execution recovery returned a partial block batch",
                ));
            }
            for (offset, block) in blocks.into_iter().enumerate() {
                let offset = u64::try_from(offset)
                    .map_err(|_| integrity("generic recovery block offset overflowed"))?;
                if block.number() != start.saturating_add(offset) {
                    return Err(integrity("generic recovery block order mismatch"));
                }
                self.reconcile_block(block, &candidate_ids, guard).await?;
                for position in positions.values_mut() {
                    if *position <= block.number() {
                        *position = block.number().saturating_add(1);
                    }
                }
            }
        }

        let state = self.history.index().await?;
        guard.ensure_current()?;
        if !reached_head {
            return Ok(state);
        }

        let identity =
            cancellable_chain(verified_identity(self.chain_client.as_ref()), guard).await??;
        for execution_id in &candidate_ids {
            let record = match self.history.require_execution_snapshot(*execution_id).await {
                Ok((_, record)) => record,
                Err(error) if error.contract_code() == Some(ContractErrorCode::NotFound) => {
                    continue
                }
                Err(error) => return Err(error),
            };
            if !matches!(
                record.status(),
                HistoryTransactionStatus::Pending | HistoryTransactionStatus::InBlock { .. }
            ) {
                continue;
            }
            // 已经观察到入块的原交易只补回执，证明下载中断也不能触发重投。
            if matches!(record.status(), HistoryTransactionStatus::InBlock { .. })
                || record.status().finalized_inclusion().is_some()
                || rebroadcasted.contains(&record.execution_id())
                || self.history.coordination.as_ref().is_some_and(|coordination| {
                    coordination.watching.lock().contains(&record.execution_id())
                })
            {
                continue;
            }
            let best = cancellable_chain(self.chain_client.get_best_head(), guard).await??;
            let runtime = cancellable_chain(
                verified_runtime_context(self.chain_client.as_ref(), best),
                guard,
            )
            .await??;
            validate_persisted_transaction_execution(&record, &identity, &runtime, self.chain_client.as_ref()).await?;
            if signed_extrinsic_hash(&runtime, record.signed_extrinsic())?
                != record.transaction_hash()
            {
                return Err(integrity("generic recovery transaction hash changed"));
            }
            let submitted = cancellable_chain(
                self.chain_client
                    .submit_extrinsic(record.signed_extrinsic().clone()),
                guard,
            )
            .await??;
            guard.ensure_current()?;
            if submitted.hash() != record.transaction_hash() {
                return Err(integrity(
                    "provider returned a different generic recovery hash",
                ));
            }
            rebroadcasted.insert(record.execution_id());
        }
        self.history.index().await
    }

    async fn reconcile_block(
        &self,
        block: crate::chain::FinalizedBlockRef,
        candidates: &BTreeSet<TransactionExecutionId>,
        guard: &dyn FinalizedHistoryRunGuard,
    ) -> Result<(), EngineError> {
        use crate::transaction::diagnostic::Span;
        guard.ensure_current()?;
        let subject = || format!("block_height={} block_hash=0x{}", block.number(), hex::encode(block.hash().as_bytes()));
        let runtime = Span::subject("background_finalized_runtime", subject).observe(async {
            Ok::<_, EngineError>(cancellable_chain(self.chain_client.get_finalized_runtime_context_at(block), guard).await??)
        }).await?;
        let body = Span::subject("background_finalized_body", subject).observe(async {
            Ok::<_, EngineError>(cancellable_chain(self.chain_client.get_finalized_block_extrinsics_at(block), guard).await??)
        }).await?;
        let events = Span::subject("background_system_events", subject).observe(async {
            Ok::<_, EngineError>(cancellable_chain(self.chain_client.get_finalized_storage_at(block, SYSTEM_EVENTS_STORAGE_KEY.to_vec()), guard).await??)
        }).await?;
        guard.ensure_current()?;

        let mut decoded_body = Vec::with_capacity(body.len());
        for bytes in &body {
            let extrinsic = SignedExtrinsic::try_new(bytes.clone())?;
            decoded_body.push((signed_extrinsic_hash(&runtime, &extrinsic)?, extrinsic));
        }
        for execution_id in candidates {
            let record = match self.history.require_execution_snapshot(*execution_id).await {
                Ok((_, record)) => record,
                Err(error) if error.contract_code() == Some(ContractErrorCode::NotFound) => {
                    continue
                }
                Err(error) => return Err(error),
            };
            if record.status().is_chain_terminal() {
                continue;
            }
            if let Some(expected) = record.status().finalized_inclusion() {
                if expected.number() != block.number() {
                    continue;
                }
                if expected != block.verified() {
                    return Err(integrity("后台核验区块与已记录的最终块不一致"));
                }
            }
            let matches = decoded_body
                .iter()
                .enumerate()
                .filter_map(|(index, (hash, extrinsic))| {
                    (*hash == record.transaction_hash()).then_some((index, extrinsic))
                })
                .collect::<Vec<_>>();
            match matches.as_slice() {
                [] => {}
                [(index, extrinsic)] => {
                    let inclusion = Span::subject("history_exact_inclusion", || format!(
                        "{} execution_id=0x{} tx_hash=0x{} index={index}", subject(),
                        hex::encode(record.execution_id().as_bytes()), hex::encode(record.transaction_hash().as_bytes()),
                    ));
                    let conclusion = verify_transaction_outcome(TransactionEvidence {
                        block: block.verified(),
                        runtime_context: &runtime,
                        signed_extrinsic: extrinsic,
                        submitted_hash: record.transaction_hash(),
                        block_extrinsics: &body,
                        system_events: events.as_deref(),
                    });
                    if !matches!(
                        conclusion,
                        ExecutionConclusion::Success { .. } | ExecutionConclusion::Failed { .. }
                    ) {
                        return Err(EngineError::InvalidEvents(format!(
                            "generic execution matched finalized extrinsic index {index} without exact System outcome"
                        )));
                    }
                    self.history
                        .update_execution_status(
                            record.execution_id(),
                            HistoryTransactionStatus::Execution(conclusion),
                        )
                        .await?;
                    inclusion.finish();
                }
                _ => {
                    return Err(integrity(
                        "generic transaction hash matched multiple extrinsics",
                    ))
                }
            }
        }
        Ok(())
    }
}

#[cfg(feature = "chain")]
fn invalid_state(message: impl Into<String>) -> EngineError {
    EngineError::contract(ContractErrorCode::InvalidState, message)
}



#[allow(unsafe_code)]
pub(crate) mod abi {
    use std::ptr;

    use crate::abi::error::{FfiError, FfiResult};
    use crate::abi::ownership::{self, ResultPayload};
    use crate::abi::value::{CitizenSdkAccountId, CitizenSdkErrorCode, CitizenSdkHandle,
        CitizenSdkRequestId, CitizenSdkResultHandle, CitizenSdkTransactionExecutionId,
        CitizenSdkTransactionHistoryPageInfo, CitizenSdkTransactionHistoryRecordInfo,
        CitizenSdkTransactionHistoryStatus};
    use crate::abi::{accept_and_write, block_to_abi, copy_to_host, execution_to_abi, ffi_status,
        validate_output_versioned, wrong_result};
    use crate::transaction::{ExecutionConclusion, HistoryTransactionStatus, TransactionExecutionId,
        TransactionHistoryRecord, MAX_TRANSACTION_HISTORY_PAGE_SIZE};

    #[no_mangle]
    /// 读取独立于产品的SDK交易事实的确定性页面。 空光标从最新的记录开始；非空光标是专属的。
    /// Reads one deterministic page of product-independent SDK transaction facts.
    /// A null cursor starts at the newest record; a non-null cursor is exclusive.
    ///
    /// # 安全 `before_execution_id`，非空时，必须对16字节和 `out_request_id`必须是可写的，以便接听电话。
    /// # Safety
    /// `before_execution_id`, when non-null, must be readable for 16 bytes and
    /// `out_request_id` must be writable for the accepting call.
    pub unsafe extern "C" fn citizensdk_get_transaction_history(
        handle: CitizenSdkHandle,
        before_execution_id: *const CitizenSdkTransactionExecutionId,
        limit: u32,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "history"))]
        {
            let _ = (handle, before_execution_id, limit, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含交易历史模块",
                ))
            })
        }
        #[cfg(feature = "history")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let before = if before_execution_id.is_null() {
                    None
                } else {
                    Some(TransactionExecutionId::try_new(
                        (*before_execution_id).bytes,
                    )?)
                };
                let limit = usize::try_from(limit)
                    .map_err(|_| FfiError::invalid("transaction history limit is too large"))?;
                if !(1..=MAX_TRANSACTION_HISTORY_PAGE_SIZE).contains(&limit) {
                    return Err(FfiError::invalid(
                        "transaction history limit must be within 1..100",
                    ));
                }
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    let page =
                        runtime.drive(runtime.engine().get_transaction_history(before, limit))??;
                    Ok(ResultPayload::TransactionHistoryPage(page))
                })
            })
        }
    }

    #[no_mangle]
    /// 核对SDK提交的有界批次执行，并返回 最新的公共页面。 它从不扫描帐户或解码应用程序事件。
    /// Reconciles a bounded batch of SDK-submitted executions and returns the
    /// newest public page. It never scans accounts or decodes application events.
    ///
    /// # 安全 `out_request_id`必须是可写的，以便接听电话。
    /// # Safety
    /// `out_request_id` must be writable for the accepting call.
    pub unsafe extern "C" fn citizensdk_sync_transaction_history(
        handle: CitizenSdkHandle,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "history"))]
        {
            let _ = (handle, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含交易历史模块",
                ))
            })
        }
        #[cfg(feature = "history")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_provider_capabilities()?;
                    let _ = runtime.drive(runtime.engine().sync_transaction_history())??;
                    let page = runtime.drive(
                        runtime
                            .engine()
                            .get_transaction_history(None, MAX_TRANSACTION_HISTORY_PAGE_SIZE),
                    )??;
                    Ok(ResultPayload::TransactionHistoryPage(page))
                })
            })
        }
    }

    #[no_mangle]
    /// 复制通用交易历史页面的固定标题。 / Copies the fixed header of a generic transaction-history page.
    ///
    /// # 安全 `out_info`必须包含受支持的ABI前缀，并且是可写的。
    /// # Safety
    /// `out_info` must contain a supported ABI prefix and be writable.
    pub unsafe extern "C" fn citizensdk_result_get_transaction_history_page(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkTransactionHistoryPageInfo,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "transaction history page info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::TransactionHistoryPage(page) = owned.payload else {
                return Err(wrong_result("transaction history page"));
            };
            let next = page.next_before_execution_id();
            ptr::write(
                out_info,
                CitizenSdkTransactionHistoryPageInfo {
                    revision: page.revision(),
                    record_count: u32::try_from(page.records().len())
                        .map_err(|_| FfiError::internal("transaction history count exceeds u32"))?,
                    has_next_before_execution_id: u32::from(next.is_some()),
                    next_before_execution_id: CitizenSdkTransactionExecutionId {
                        bytes: next.map_or([0; 16], TransactionExecutionId::into_bytes),
                    },
                    ..CitizenSdkTransactionHistoryPageInfo::default()
                },
            );
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制一个安全的通用历史记录及其可选的池拒绝文本。 仅恢复callData，故意缺少外在字节和nonce。
    /// Copies one safe generic history record plus its optional pool-rejection text.
    /// Recovery-only callData, extrinsic bytes and nonce are deliberately absent.
    ///
    /// # 安全 每个输出指针都遵循记录在案的CitizenSDK复制合同。
    /// # Safety
    /// Every output pointer follows the documented CitizenSDK copy contract.
    pub unsafe extern "C" fn citizensdk_result_get_transaction_history_record(
        result: CitizenSdkResultHandle,
        index: u32,
        out_info: *mut CitizenSdkTransactionHistoryRecordInfo,
        reason_buffer: *mut u8,
        reason_capacity: u64,
        out_reason_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "transaction history record info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::TransactionHistoryPage(page) = owned.payload else {
                return Err(wrong_result("transaction history page"));
            };
            let record = page
                .records()
                .get(index as usize)
                .ok_or_else(|| FfiError::invalid("transaction history record index is out of range"))?;
            let (status, block, execution, reason, replacement_hash) =
                transaction_history_status(record)?;
            copy_to_host(
                reason.as_bytes(),
                reason_buffer,
                reason_capacity,
                out_reason_required,
            )?;
            ptr::write(
                out_info,
                CitizenSdkTransactionHistoryRecordInfo {
                    execution_id: CitizenSdkTransactionExecutionId {
                        bytes: record.execution_id().into_bytes(),
                    },
                    source_account_id: CitizenSdkAccountId {
                        bytes: record.source_account_id().into_bytes(),
                    },
                    call_data_hash: record.call_data_hash().into_bytes(),
                    transaction_hash: record.transaction_hash().into_bytes(),
                    status,
                    has_block: u32::from(block.is_some()),
                    block: block.map(block_to_abi).unwrap_or_default(),
                    has_execution: u32::from(execution.is_some()),
                    has_replacement_hash: u32::from(replacement_hash.is_some()),
                    execution: execution
                        .as_ref()
                        .map(execution_to_abi)
                        .unwrap_or_else(|| CitizenSdkTransactionHistoryRecordInfo::default().execution),
                    replacement_hash: replacement_hash
                        .map_or([0; 32], crate::chain::Hash32::into_bytes),
                    created_at_millis: record.created_at_millis(),
                    updated_at_millis: record.updated_at_millis(),
                    pool_rejection_reason_len: reason.len() as u64,
                    ..CitizenSdkTransactionHistoryRecordInfo::default()
                },
            );
            Ok(())
        })
    }

    fn transaction_history_status(
        record: &TransactionHistoryRecord,
    ) -> FfiResult<TransactionHistoryStatusProjection<'_>> {
        match record.status() {
            HistoryTransactionStatus::Pending => Ok((
                CitizenSdkTransactionHistoryStatus::Pending as u32,
                None,
                None,
                "",
                None,
            )),
            HistoryTransactionStatus::InBlock { block } => Ok((
                CitizenSdkTransactionHistoryStatus::InBlock as u32,
                Some(*block),
                None,
                "",
                None,
            )),
            HistoryTransactionStatus::PoolRejected {
                reason,
                replacement_hash,
            } => Ok((
                CitizenSdkTransactionHistoryStatus::PoolRejected as u32,
                None,
                None,
                reason,
                *replacement_hash,
            )),
            HistoryTransactionStatus::Execution(
                conclusion @ ExecutionConclusion::Success { block, .. },
            ) => Ok((
                CitizenSdkTransactionHistoryStatus::FinalizedSuccess as u32,
                Some(*block),
                Some(conclusion.clone()),
                "",
                None,
            )),
            HistoryTransactionStatus::Execution(
                conclusion @ ExecutionConclusion::Failed { block, .. },
            ) => Ok((
                CitizenSdkTransactionHistoryStatus::FinalizedFailed as u32,
                Some(*block),
                Some(conclusion.clone()),
                "",
                None,
            )),
            HistoryTransactionStatus::Execution(ExecutionConclusion::Unverified { .. }) => {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Integrity,
                    "persisted transaction history contains an unverified execution",
                ))
            }
        }
    }

    type TransactionHistoryStatusProjection<'a> = (
        u32,
        Option<crate::chain::VerifiedBlockRef>,
        Option<ExecutionConclusion>,
        &'a str,
        Option<crate::chain::Hash32>,
    );
}
