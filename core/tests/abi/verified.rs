//! 验证正式provider的离线类型化链合同、准确块上下文及错误边界。 / Verify offline typed chain contracts, exact block contexts and error boundaries.

use crate::chain::client::ProviderLifecycle;
use crate::chain::client::SmoldotProviderConfig;
use crate::chain::client::SmoldotVerifiedChainClient;
use crate::error::ContractErrorCode;
use crate::chain::ExportedChainState;
use crate::chain::FinalizedBlockRef;
use crate::chain::VerifiedChainClient;

const CHAIN_SPEC: &str = chains::CN;
fn invalid_chain_spec() -> String {
    serde_json::json!({"name":"IncompleteTestChain", "id":"citizenchain-cn", "protocolId":"citizenchain-cn"}).to_string()
}

fn assert_verified_client<T: VerifiedChainClient>() {}

fn require_ok<T, E>(result: Result<T, E>, context: &str) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("{context}"),
    }
}

fn require_err<T, E>(result: Result<T, E>, context: &str) -> E {
    match result {
        Err(error) => error,
        Ok(_) => panic!("{context}"),
    }
}

#[test]
fn concrete_provider_implements_the_formal_chain_contract() {
    assert_verified_client::<SmoldotVerifiedChainClient>();
}

/// 防止当前块入口重新拆成两个RPC请求或移除状态证明与历史块校验。 / Prevent the current block entry from being disassembled into two RPC requests or remove the status certificate and history block verification.
#[test]
fn runtime_context_entry_preserves_pin_proof_and_history() {
    let source = include_str!("../../../smoldot/light-base/src/lib.rs");
    let entry = source
        .split("pub fn chain_runtime_context_at(")
        .nth(1)
        .and_then(|tail| {
            tail.split("pub fn chain_account_next_index_snapshot(")
                .next()
        })
        .expect("runtime entry");
    assert_eq!(entry.matches(".pin_pinned_block_runtime(").count(), 1);
    assert_eq!(entry.matches(".runtime_call(").count(), 1);
    assert!(entry.contains("validate_runtime_header("));
    assert!(entry.contains("compile_runtime_for_block("));
    assert!(entry.contains("Metadata_metadata"));
    assert!(entry.contains("1..=2"));
    assert!(entry.contains("runtime_subscription_cleanup("));
    let provider = include_str!("../../src/chain/read.rs");
    let entry = provider
        .split("fn get_runtime_context_at(")
        .nth(1)
        .and_then(|tail| tail.split("fn get_block_header_at(").next())
        .expect("provider entry");
    assert!(!entry.contains("state_getRuntimeVersion"));
    assert!(!entry.contains("state_getMetadata"));
    assert!(entry.contains("cached_runtime_context("));
    assert_eq!(entry.matches("validate_exact_block(").count(), 2);
}

#[test]
fn nonce_entry_uses_one_pinned_runtime_path_and_retains_proof_execution() {
    let source = include_str!("../../../smoldot/light-base/src/lib.rs");
    let entry = source
        .split("pub fn chain_account_next_index_snapshot(")
        .nth(1)
        .and_then(|tail| tail.split("pub fn add_chain(").next())
        .expect("nonce entry");
    // 防止最终根分支重新走代码下载，或优化时误删证明执行、API版本和准确身份。 / Prevent the final root branch from going back to download the code, or mistakenly deleting the certificate execution, API version and accurate identity during optimization.
    assert!(!entry.contains("compile_runtime_for_block("));
    assert_eq!(entry.matches(".pin_pinned_block_runtime(").count(), 1);
    assert_eq!(entry.matches(".runtime_call(").count(), 1);
    assert!(entry.contains("AccountNonceApi_account_nonce"));
    assert!(entry.contains("1..=1"));
    assert!(entry.contains("runtime_subscription_cleanup("));
    assert!(entry.contains("requested_account_id"));
}

/// 无peer时不能把已固定Runtime误当作账户状态证明；超时取消后必须能停止实例。 / When there is no peer, the fixed Runtime cannot be mistaken for proof of account status; the instance must be stopped after the timeout cancellation.
#[test]
fn nonce_without_proof_never_returns_a_cached_or_fabricated_value() {
    use {crate::chain::AccountId32, crate::chain::AccountNonceSource, crate::chain::VerifiedBlockRef};
    use std::time::Duration;
    let mut spec: serde_json::Value = require_ok(serde_json::from_str(CHAIN_SPEC), "chainspec");
    spec["bootNodes"] = serde_json::json!([]);
    spec["lightSyncState"] = require_ok(
        serde_json::from_str::<serde_json::Value>(chains::CN).map(|v| v["lightSyncState"].clone()),
        "light sync state",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(require_ok(
            SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,spec.to_string(), "CitizenSDK offline nonce", "2.4.0"),
            "config",
        )),
        "provider",
    );
    require_ok(
        require_ok(provider.drive(provider.start()), "start executor"),
        "start provider",
    );
    let result = require_ok(
        provider.drive(async {
            tokio::time::timeout(
                Duration::from_millis(300),
                provider.account_next_index(
                    AccountId32::from_bytes([0x11; 32]),
                    VerifiedBlockRef::best(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(), 0),
                ),
            )
            .await
        }),
        "nonce executor",
    );
    assert!(!matches!(result, Ok(Ok(_))), "没有网络证明不能返回nonce");
    let runtime = require_ok(
        provider.drive(async {
            tokio::time::timeout(
                Duration::from_millis(300),
                provider
                    .get_runtime_context_at(VerifiedBlockRef::best(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(), 0)),
            )
            .await
        }),
        "runtime executor",
    );
    assert!(
        !matches!(runtime, Ok(Ok(_))),
        "没有网络证明不能返回Runtime上下文"
    );
    require_ok(provider.stop(), "stop cancelled provider");
    assert!(futures::executor::block_on(
        provider.get_runtime_context_at(VerifiedBlockRef::best(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(), 0))
    )
    .is_err());
    let stopped = require_err(
        futures::executor::block_on(provider.account_next_index(
            AccountId32::from_bytes([0x11; 32]),
            VerifiedBlockRef::best(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(), 0),
        )),
        "stopped provider must reject nonce",
    );
    assert_eq!(stopped.code(), ContractErrorCode::NotReady);
}

#[test]
fn finalized_subscription_before_start_fails_once_and_ends() {
    use futures::StreamExt;
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(require_ok(
            SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,CHAIN_SPEC, "CitizenSDK test", "2.4.0"),
            "config",
        )),
        "provider",
    );
    let mut stream = provider.subscribe_finalized_heads();
    let first = futures::executor::block_on(stream.next());
    assert!(matches!(first, Some(Err(error)) if error.code() == ContractErrorCode::NotReady));
    assert!(futures::executor::block_on(stream.next()).is_none());
}

#[test]
#[allow(clippy::unwrap_used)]
fn real_smoldot_subscription_drops_and_drains_without_peers() {
    use futures::StreamExt;
    let mut spec: serde_json::Value = serde_json::from_str(CHAIN_SPEC).unwrap();
    spec["bootNodes"] = serde_json::json!([]);
    spec["lightSyncState"] =
        serde_json::from_str::<serde_json::Value>(chains::CN).map(|v| v["lightSyncState"].clone()).unwrap();
    let provider = SmoldotVerifiedChainClient::new(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,spec.to_string(), "CitizenSDK offline test", "2.4.0")
            .unwrap(),
    )
    .unwrap();
    provider.drive(provider.start()).unwrap().unwrap();
    let mut subscription = provider.subscribe_finalized_heads();
    // 有无初始通知取决于上游 runtime readiness；没有 peers 不允许自行终止订阅。 / Whether there is an initial notification depends on the upstream runtime readiness; no peers is not allowed to terminate the subscription by itself.
    let event = provider
        .drive(async {
            tokio::time::timeout(std::time::Duration::from_millis(300), subscription.next()).await
        })
        .unwrap();
    assert!(!matches!(event, Ok(None)));
    drop(subscription);
    provider
        .drive(provider.drain_finalized_subscriptions())
        .unwrap()
        .unwrap();
    provider.stop().unwrap();
    assert_eq!(provider.lifecycle().unwrap(), ProviderLifecycle::Stopped);
}

#[test]
fn static_identity_is_available_before_start_but_chain_reads_are_not() {
    let config = require_ok(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,CHAIN_SPEC, "CitizenSDK test", "1.0.0"),
        "bundled chainspec identity must be valid",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(config),
        "provider runtime must start",
    );
    assert_eq!(
        require_ok(provider.lifecycle(), "lifecycle must be readable"),
        ProviderLifecycle::Created
    );

    assert_eq!(
        require_ok(
            futures::executor::block_on(provider.identity()),
            "static identity must be readable",
        ),
        crate::chain::assets::network("CN").unwrap().config.identity().clone()
    );
    let error = require_err(
        futures::executor::block_on(provider.get_best_head()),
        "chain reads must require a real running smoldot instance",
    );
    assert_eq!(error.code(), ContractErrorCode::NotReady);
    let finalized_error = require_err(
        futures::executor::block_on(provider.get_finalized_block_at(0)),
        "finalized height resolution must require a real running smoldot instance",
    );
    assert_eq!(finalized_error.code(), ContractErrorCode::NotReady);
    let accepted_120_then_lifecycle = require_err(
        futures::executor::block_on(provider.get_finalized_blocks_at(1, 120)),
        "120-block range should pass the range gate then reach lifecycle",
    );
    assert_eq!(
        accepted_120_then_lifecycle.code(),
        ContractErrorCode::NotReady
    );
    let rejected_121 = require_err(
        futures::executor::block_on(provider.get_finalized_blocks_at(0, 120)),
        "121-block range must fail before provider lifecycle or network",
    );
    assert_eq!(rejected_121.code(), ContractErrorCode::InvalidArgument);
    let rejected_overflow = require_err(
        futures::executor::block_on(provider.get_finalized_blocks_at(0, u64::MAX)),
        "overflowing range must fail before provider lifecycle or network",
    );
    assert_eq!(rejected_overflow.code(), ContractErrorCode::InvalidArgument);
}

#[test]
fn import_is_exact_idempotent_and_conflicting_replacement_fails_closed() {
    let config = require_ok(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,CHAIN_SPEC, "CitizenSDK test", "1.0.0"),
        "bundled chainspec identity must be valid",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(config),
        "provider runtime must start",
    );
    let finalized = FinalizedBlockRef::from_parts(crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash(), 0);
    let imported = ExportedChainState::try_new(
        crate::chain::assets::network("CN").unwrap().config.identity().clone(),
        1,
        finalized,
        br#"{"genesisHash":"citizenchain"}"#.to_vec(),
    );
    let imported = require_ok(imported, "valid imported state must construct");
    let receipt = require_ok(
        futures::executor::block_on(provider.import_state(imported.clone())),
        "first import must succeed",
    );
    assert_eq!(receipt.finalized(), finalized);
    let repeated = require_ok(
        futures::executor::block_on(provider.import_state(imported)),
        "identical import must be idempotent",
    );
    assert_eq!(repeated.finalized(), finalized);

    let replacement = ExportedChainState::try_new(
        crate::chain::assets::network("CN").unwrap().config.identity().clone(),
        1,
        finalized,
        br#"{"genesisHash":"replacement"}"#.to_vec(),
    );
    let replacement = require_ok(replacement, "replacement envelope itself must be valid");
    let error = require_err(
        futures::executor::block_on(provider.import_state(replacement)),
        "different pending import must not replace the accepted one",
    );
    assert_eq!(error.code(), ContractErrorCode::Conflict);
}

#[test]
fn public_source_does_not_expose_arbitrary_rpc() {
    let public_source = include_str!("../../src/abi/mod.rs");
    assert!(!public_source.contains("pub fn rpc"));
    assert!(!public_source.contains("pub async fn request"));
}

#[test]
fn controlled_executor_is_usable_without_a_tokio_context() {
    let config = require_ok(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,CHAIN_SPEC, "CitizenSDK worker", "1.0.0"),
        "bundled chainspec identity must be valid",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(config),
        "provider runtime must start",
    );
    let worker = std::thread::spawn(move || provider.drive(async { "driven" }));
    let output = match worker.join() {
        Ok(output) => require_ok(output, "provider runtime must drive future"),
        Err(_) => panic!("ordinary worker must not panic"),
    };
    assert_eq!(output, "driven");
}

#[test]
fn failed_start_is_one_way_and_fallback_requires_a_fresh_provider() {
    let config = require_ok(
        SmoldotProviderConfig::try_new(crate::chain::assets::network("CN").unwrap().config,invalid_chain_spec(), "CitizenSDK test", "1.0.0"),
        "identity-only config validation must accept the test fixture",
    );
    let provider = require_ok(
        SmoldotVerifiedChainClient::new(config.clone()),
        "provider runtime must start",
    );
    let first = require_ok(
        provider.drive(provider.start()),
        "executor must drive start",
    );
    let _first_error = require_err(first, "invalid chainspec start must fail");
    assert_eq!(
        require_ok(provider.lifecycle(), "lifecycle must be readable"),
        ProviderLifecycle::StartFailed
    );

    let second = require_ok(
        provider.drive(provider.start()),
        "executor must drive second start rejection",
    );
    let second_error = require_err(second, "StartFailed provider must not restart");
    assert_eq!(second_error.code(), ContractErrorCode::InvalidState);

    let fallback = require_ok(
        SmoldotVerifiedChainClient::new(config),
        "fallback must allocate a fresh provider",
    );
    assert_eq!(
        require_ok(fallback.lifecycle(), "fresh lifecycle must be readable"),
        ProviderLifecycle::Created
    );
}

#[test]
fn transaction_watch_uses_only_the_upstream_v1_surface() {
    let rpc = include_str!("../../src/chain/rpc.rs");
    assert!(rpc.contains("\"transactionWatch_v1_submitAndWatch\""));
    assert!(rpc.contains("\"transactionWatch_v1_unwatch\""));
    assert!(!rpc.contains("author_submitAndWatchExtrinsic"));
    assert!(!rpc.contains("author_unwatchExtrinsic"));

    let parser = include_str!("../../src/chain/read.rs");
    for event in [
        "validated",
        "broadcasted",
        "bestChainBlockIncluded",
        "finalized",
        "invalid",
        "dropped",
        "error",
    ] {
        assert!(parser.contains(&format!("\"{event}\"")), "missing {event}");
    }
    assert!(parser.contains("map.get(\"numPeers\")"));
    assert!(parser.contains("map.get(\"broadcasted\")"));
}

#[test]
fn typed_body_and_current_batches_have_single_native_call_sites() {
    let source = include_str!("../../src/chain/read.rs");
    assert_eq!(source.matches("chain_block_extrinsics(").count(), 1);
    assert!(!source.contains("\"chain_getBlock\""));
    assert_eq!(source.matches("chain_storage_values_snapshot(").count(), 1);
    assert_eq!(
        source
            .matches("chain_finalized_storage_values_snapshot(")
            .count(),
        1
    );
    assert!(source.contains("StorageBatchRoute::ExactHash"));
    assert!(source.contains("exact_storage_params(block, key)"));
    assert!(source.contains("storage_snapshot_matches_block(&snapshot, block)"));
    assert!(!source.contains("let after = storage_batch_heads"));
}

#[test]
fn finalized_resolution_uses_verified_ancestry_not_best_or_recent_cache() {
    let provider_source = include_str!("../../src/chain/read.rs");
    assert!(provider_source.contains(".chain_finalized_blocks_at("));
    assert!(!provider_source.contains("chain_known_block_hash("));

    let light_base = include_str!("../../../smoldot/light-base/src/lib.rs");
    let start = light_base
        .find("pub fn chain_finalized_blocks_at(")
        .unwrap_or_else(|| panic!("typed finalized ancestry method must exist"));
    let end = light_base[start..]
        .find("pub fn chain_known_block_hash(")
        .map(|offset| start + offset)
        .unwrap_or_else(|| panic!("next typed method must delimit ancestry source"));
    let resolver = &light_base[start..end];
    assert!(resolver.contains("sync_activity_snapshot().await"));
    assert!(resolver.contains("current_verified_finalized_block_number"));
    assert!(resolver.contains("current_verified_finalized_block_hash"));
    assert!(resolver.contains("block_query_unknown_number("));
    assert!(resolver.contains("header: true"));
    assert!(resolver.contains(".accept(block_data, block_number_bytes)"));
    assert!(resolver.contains("finalized_ancestry_cache"));
    let exact_hit = resolver
        .find("anchor_cache.exact_blocks(start_number, end_number)")
        .unwrap_or_else(|| panic!("proof-derived exact cache lookup must exist"));
    let network_walk = resolver
        .find("block_query_unknown_number(")
        .unwrap_or_else(|| panic!("proof-backed network fallback must exist"));
    assert!(exact_hit < network_walk);
    assert!(resolver.contains("commit_proven_batch("));
    assert!(!resolver.contains("recent_block_cache"));
    assert!(!resolver.contains("subscribe_all"));
    assert!(!resolver.contains("best_block"));
}
