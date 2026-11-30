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
