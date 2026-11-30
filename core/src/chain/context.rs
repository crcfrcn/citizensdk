//! 缓存准确块Runtime上下文，限制容量并维护可失效的best指针。 / Cache the accurate block Runtime context, limit the capacity and maintain the invalidable best pointer.

use crate::chain::BlockFinality;
use crate::error::ContractErrorCode;
use crate::chain::RuntimeContext;
use crate::chain::VerifiedBlockRef;

use crate::error::EngineError;

/// 进程内存中保留的最大精确块运行时上下文。 / Maximum exact-block runtime contexts retained in process memory.
///
/// 驱逐是决定性的FIFO，同时保护当前的最佳环境。 如果稍后提出请求，将获取并再次验证已驱逐的块。
/// Eviction is deterministic FIFO while protecting the current best context.
/// An evicted block is fetched and validated again if requested later.
pub const MAX_RUNTIME_CONTEXTS: usize = 64;
// 条数和metadata总字节同时受限，不改变合法读取结果的大小合同。 / The number of bars and the total byte of metadata are limited at the same time, and the size contract of the legal reading results does not change.
pub(crate) const MAX_RUNTIME_CONTEXT_BYTES: usize = 64 * 1024 * 1024;

/// 不透明的请求身份，用于保持飞行中延迟完成 替换较新的最佳头运行时上下文。
/// Opaque request identity used to keep late in-flight completions from
/// replacing a newer best-head runtime context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeContextRequest {
    block: VerifiedBlockRef,
    sequence: u64,
}

impl RuntimeContextRequest {
    pub const fn block(self) -> VerifiedBlockRef {
        self.block
    }
}

/// 精确块运行时缓存。 条目对于其经过验证的块是不可变的； `current_best`仅通过最新的请求身份进行提升。
/// Exact-block runtime cache. Entries are immutable for their verified block;
/// `current_best` is advanced only by the latest request identity.
#[derive(Debug, Default)]
pub struct RuntimeContextCache {
    next_sequence: u64,
    latest_best_request: Option<u64>,
    current_best: Option<VerifiedBlockRef>,
    contexts: Vec<RuntimeContext>,
}

impl RuntimeContextCache {
    pub const fn new() -> Self {
        Self {
            next_sequence: 0,
            latest_best_request: None,
            current_best: None,
            contexts: Vec::new(),
        }
    }

    pub fn begin(&mut self, block: VerifiedBlockRef) -> Result<RuntimeContextRequest, EngineError> {
        let sequence = self.next_sequence;
        let next_sequence = sequence.checked_add(1).ok_or_else(|| {
            EngineError::contract(
                ContractErrorCode::Internal,
                "runtime context request sequence exhausted",
            )
        })?;
        self.next_sequence = next_sequence;
        if block.finality() == BlockFinality::Best {
            self.latest_best_request = Some(sequence);
        }
        Ok(RuntimeContextRequest { block, sequence })
    }

    pub fn complete(
        &mut self,
        request: RuntimeContextRequest,
        context: RuntimeContext,
    ) -> Result<RuntimeContext, EngineError> {
        // 当相同的哈希/高度前进时，块的元数据是不可变的 从最好到最终确定。 仅重新绑定经过验证的最终标记； 任何哈希或高度差异仍然是一个硬上下文错误。
        // A block's metadata is immutable when the same hash/height advances
        // from best to finalized. Rebind only that verified finality marker;
        // any hash or height difference remains a hard context error.
        let context = if context.block() == request.block {
            context
        } else if context.block().hash() == request.block.hash()
            && context.block().number() == request.block.number()
        {
            RuntimeContext::try_new(
                request.block,
                context.version(),
                context.metadata().to_vec(),
            )
            .map_err(EngineError::from)?
        } else {
            return Err(EngineError::BlockContextMismatch(
                "runtime context does not match its request block".to_owned(),
            ));
        };
        if self.contexts.iter().any(|existing| {
            existing.block().hash() == context.block().hash()
                && existing.block().number() != context.block().number()
        }) {
            return Err(EngineError::BlockContextMismatch(
                "one block hash was associated with multiple heights".to_owned(),
            ));
        }
        if self.contexts.iter().any(|existing| {
            existing.block().hash() == context.block().hash()
                && existing.block().number() == context.block().number()
                && (existing.version() != context.version()
                    || existing.metadata() != context.metadata())
        }) {
            return Err(EngineError::BlockContextMismatch(
                "runtime context changed while one block advanced finality".to_owned(),
            ));
        }
        if let Some(existing) = self
            .contexts
            .iter()
            .find(|existing| existing.block() == context.block())
        {
            if existing != &context {
                return Err(EngineError::BlockContextMismatch(
                    "runtime context changed for an immutable block".to_owned(),
                ));
            }
        } else {
            let size = context.metadata().len();
            let advances_best = request.block.finality() == BlockFinality::Best
                && self.latest_best_request == Some(request.sequence);
            // 当前best仍保留；新best可以替换旧best。放不下的其他合法结果直接返回、不缓存。 / The current best is still retained; the new best can replace the old best. Other legal results that cannot be put will be returned directly and not cached.
            while self.contexts.len() >= MAX_RUNTIME_CONTEXTS
                || self
                    .contexts
                    .iter()
                    .map(|value| value.metadata().len())
                    .sum::<usize>()
                    > MAX_RUNTIME_CONTEXT_BYTES.saturating_sub(size)
            {
                let Some(eviction) = self.contexts.iter().position(|existing| {
                    advances_best || Some(existing.block()) != self.current_best
                }) else {
                    return Ok(context);
                };
                self.contexts.remove(eviction);
            }
            self.contexts.push(context.clone());
        }

        if request.block.finality() == BlockFinality::Best
            && self.latest_best_request == Some(request.sequence)
        {
            self.current_best = Some(request.block);
        }
        Ok(context)
    }

    pub fn get(&self, block: VerifiedBlockRef) -> Option<&RuntimeContext> {
        self.contexts
            .iter()
            .find(|context| context.block() == block)
    }

    pub fn current_best(&self) -> Option<&RuntimeContext> {
        let block = self.current_best?;
        self.get(block)
    }

    /// 只失效可变 best 指针，保留准确块的不可变 metadata 缓存。 / Only the variable best pointer is invalidated, and the immutable metadata cache of the accurate block is kept.
    pub fn invalidate_current_best(&mut self) {
        self.current_best = None;
        self.latest_best_request = None;
    }
}

#[cfg(test)]
#[path = "../../tests/context.rs"]
mod tests;
