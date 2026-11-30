//! 按随包链身份和生命周期校验轻节点数据库导入、启动及导出。 / Import, start and export the light node database according to the package chain identity and lifecycle verification.

use crate::chain::ChainIdentity;
use crate::chain::ExportedChainState;
use crate::chain::FinalizedBlockRef;

/// CitizenSDK 当前公开链数据库信封格式。 / CitizenSDK current public chain database envelope format.
pub const CHAIN_STATE_FORMAT_VERSION: u32 = 1;

/// 与状态导入相关的提供商生命周期。 进口只有在 引擎实例从未启动过其轻型客户端。
/// Provider lifecycle relevant to state import. Import is legal only while an
/// Engine instance has never started its light client.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineLifecycle {
    Created,
    ImportingState,
    Starting,
    Running,
    Stopped,
    StartFailed,
    Disposed,
}

/// 拒绝导入轻客户端状态时使用的稳定原因集，失败即拒绝。 / Stable, fail-closed reasons for rejecting imported light-client state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateImportRejection {
    ProviderAlreadyStarted,
    ChainIdentityMismatch,
    FormatVersionMismatch,
    DatabaseTooLarge,
    GenesisAnchorMismatch,
    FinalizedHeightRegression,
    FinalizedHashConflict,
    StartupAnchorRegression,
    ExportLifecycleInvalid,
    ExportAnchorMoved,
    ExportEnvelopeMismatch,
}

/// 与现有经过验证的CitizenSDK灯相同的公共数据库上限 客户实施。
/// Same public database ceiling as the existing verified CitizenSDK light
/// client implementation.
pub const MAX_CHAIN_DATABASE_BYTES: usize = 256 * 1024;

/// 从经过验证的捆绑链中建立的不可变的导入预期 清单和任何已经持续的最终锚点。
/// Immutable import expectations established from the verified bundled chain
/// manifest and any already persisted finalized anchor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StateImportPolicy {
    identity: ChainIdentity,
    format_version: u32,
    current_finalized: Option<FinalizedBlockRef>,
}

impl StateImportPolicy {
    /// 按当前发行包的链资料建立恢复策略，拒绝跨链缓存。 / Establish a recovery strategy according to the chain data of the current distribution package and reject cross-chain caching.
    pub fn new(identity: ChainIdentity, current_finalized: Option<FinalizedBlockRef>) -> Self {
        Self {
            identity,
            format_version: CHAIN_STATE_FORMAT_VERSION,
            current_finalized,
        }
    }

    pub fn identity(&self) -> &ChainIdentity {
        &self.identity
    }

    pub const fn format_version(&self) -> u32 {
        self.format_version
    }

    pub const fn current_finalized(&self) -> Option<FinalizedBlockRef> {
        self.current_finalized
    }
}

/// 在将其传递给`VerifiedChainClient::import_state`之前，先验证状态。 / Validate state before passing it to `VerifiedChainClient::import_state`.
pub fn validate_state_import(
    policy: &StateImportPolicy,
    lifecycle: EngineLifecycle,
    state: &ExportedChainState,
) -> Result<(), StateImportRejection> {
    if lifecycle != EngineLifecycle::Created {
        return Err(StateImportRejection::ProviderAlreadyStarted);
    }
    if state.identity() != policy.identity() {
        return Err(StateImportRejection::ChainIdentityMismatch);
    }
    if state.format_version() != policy.format_version() {
        return Err(StateImportRejection::FormatVersionMismatch);
    }
    if state.database().len() > MAX_CHAIN_DATABASE_BYTES {
        return Err(StateImportRejection::DatabaseTooLarge);
    }
    if state.finalized().number() == 0
        && state.finalized().hash() != policy.identity().genesis_hash()
    {
        return Err(StateImportRejection::GenesisAnchorMismatch);
    }
    if let Some(current) = policy.current_finalized() {
        let imported = state.finalized();
        if imported.number() < current.number() {
            return Err(StateImportRejection::FinalizedHeightRegression);
        }
        if imported.number() == current.number() && imported.hash() != current.hash() {
            return Err(StateImportRejection::FinalizedHashConflict);
        }
    }
    Ok(())
}

/// 在提供商开始后完成临时导入门，并且 暴露了其经过独立验证的最终标题。
/// Complete the provisional import gate after the provider has started and
/// exposed its independently verified finalized head.
pub fn validate_import_startup(
    receipt: FinalizedBlockRef,
    verified_finalized: FinalizedBlockRef,
) -> Result<(), StateImportRejection> {
    if verified_finalized.number() < receipt.number() {
        return Err(StateImportRejection::StartupAnchorRegression);
    }
    if verified_finalized.number() == receipt.number()
        && verified_finalized.hash() != receipt.hash()
    {
        return Err(StateImportRejection::FinalizedHashConflict);
    }
    Ok(())
}

/// 根据之前捕获的稳定最终锚验证导出的状态 以及序列化之后。 移动锚必须重修，永远不要坚持 仿佛它是一个原子快照。
/// Validate an exported state against stable finalized anchors captured before
/// and after serialization. A moving anchor must be retried, never persisted
/// as if it were an atomic snapshot.
pub fn validate_state_export(
    policy: &StateImportPolicy,
    lifecycle: EngineLifecycle,
    before: FinalizedBlockRef,
    state: &ExportedChainState,
    after: FinalizedBlockRef,
) -> Result<(), StateImportRejection> {
    if lifecycle != EngineLifecycle::Running {
        return Err(StateImportRejection::ExportLifecycleInvalid);
    }
    if before != after {
        return Err(StateImportRejection::ExportAnchorMoved);
    }
    if state.identity() != policy.identity()
        || state.format_version() != policy.format_version()
        || state.finalized() != before
        || state.database().len() > MAX_CHAIN_DATABASE_BYTES
    {
        return Err(StateImportRejection::ExportEnvelopeMismatch);
    }
    Ok(())
}
