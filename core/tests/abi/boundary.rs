//! 归并同功能ABI合同，保留原模块、测试函数及断言资源边界。 / The ABI contract is merged with the same function, and the original module, test function and assertions resource boundaries are retained.

mod capability_boundary {
//! 固定 light-base 的轻节点职责，并拒绝真实的跨产品源码依赖。 / Fix the light node responsibility of light-base and reject the real cross-product source code dependence.

const MANIFEST: &str = include_str!("../../../smoldot/light-base/Cargo.toml");
const LIB_SOURCE: &str = include_str!("../../../smoldot/light-base/src/lib.rs");
const JSON_RPC: &str = include_str!("../../../smoldot/light-base/src/json_rpc_service.rs");
const NETWORK: &str = include_str!("../../../smoldot/light-base/src/network_service.rs");
const RUNTIME: &str = include_str!("../../../smoldot/light-base/src/runtime_service.rs");
const SYNC: &str = include_str!("../../../smoldot/light-base/src/sync_service.rs");
const TRANSACTIONS: &str = include_str!("../../../smoldot/light-base/src/transactions_service.rs");

#[test]
fn required_light_node_services_remain_present() {
    for module in [
        "mod database;",
        "mod json_rpc_service;",
        "mod runtime_service;",
        "mod sync_service;",
        "mod transactions_service;",
        "pub mod network_service;",
        "pub mod platform;",
    ] {
        assert!(LIB_SOURCE.contains(module), "light-base 缺少模块: {module}");
    }

    assert!(JSON_RPC.contains("pub fn service"));
    assert!(NETWORK.contains("pub struct NetworkService"));
    assert!(RUNTIME.contains("pub struct RuntimeService"));
    assert!(SYNC.contains("pub struct SyncService"));
    assert!(TRANSACTIONS.contains("pub struct TransactionsService"));
    assert!(TRANSACTIONS.contains("pub async fn submit_transaction"));
}

#[test]
fn product_features_and_cross_product_paths_are_absent() {
    let sources = [
        MANIFEST,
        LIB_SOURCE,
        JSON_RPC,
        NETWORK,
        RUNTIME,
        SYNC,
        TRANSACTIONS,
    ];
    for forbidden in [
        "chat_mls",
        "openmls",
        "account_crypto",
        "account-crypto",
        "tuyu",
    ] {
        assert!(
            sources
                .iter()
                .all(|source| !source.to_lowercase().contains(forbidden)),
            "light-base 重新引入了禁止能力: {forbidden}"
        );
    }

    for forbidden_path in ["citizenapp/", "shared/", "../../"] {
        assert!(
            !MANIFEST.contains(forbidden_path),
            "light-base 清单存在跨产品路径: {forbidden_path}"
        );
    }
}

}

mod light_client_boundary {
//! 固定轻客户端共识能力，并阻止全节点密钥路径进入 CitizenSDK。 / Fix the light client consensus ability and prevent the full node key path from entering CitizenSDK.

use std::path::Path;

const CHAIN: &str = include_str!("../../../smoldot/lib/src/chain.rs");
const CHAIN_INFORMATION: &str = include_str!("../../../smoldot/lib/src/chain/chain_information.rs");
const FINALITY: &str = include_str!("../../../smoldot/lib/src/finality.rs");
const HEADER: &str = include_str!("../../../smoldot/lib/src/header.rs");
const IDENTITY: &str = include_str!("../../../smoldot/lib/src/identity.rs");
const VERIFY: &str = include_str!("../../../smoldot/lib/src/verify.rs");

#[test]
fn required_light_client_consensus_modules_remain_present() {
    for module in [
        "pub mod async_tree;",
        "pub mod blocks_tree;",
        "pub mod chain_information;",
        "pub mod fork_tree;",
    ] {
        assert!(CHAIN.contains(module), "chain 缺少模块: {module}");
    }

    for module in ["pub mod decode;", "pub mod verify;"] {
        assert!(FINALITY.contains(module), "finality 缺少模块: {module}");
    }

    for module in [
        "pub mod aura;",
        "pub mod babe;",
        "pub mod body_only;",
        "pub mod header_only;",
        "pub mod inherents;",
        "pub mod pow;",
    ] {
        assert!(VERIFY.contains(module), "verify 缺少模块: {module}");
    }

    assert!(HEADER.contains("pub fn hash_from_scale_encoded_header"));
    assert!(HEADER.contains("pub fn extrinsics_root"));
    assert!(HEADER.contains("pub fn decode("));
    assert!(CHAIN_INFORMATION.contains("pub struct ValidChainInformation"));
    assert!(CHAIN_INFORMATION.contains("pub enum ChainInformationConsensus"));
    assert!(CHAIN_INFORMATION.contains("pub enum ChainInformationFinality"));
}

#[test]
fn full_node_authoring_and_keystore_sources_are_absent() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../smoldot/lib");
    for relative in [
        "src/author.rs",
        "src/author",
        "src/identity/keystore.rs",
        "src/identity/seed_phrase.rs",
    ] {
        assert!(
            !root.join(relative).exists(),
            "轻客户端边界出现全节点或第二密钥路径: {relative}"
        );
    }

    assert!(IDENTITY.contains("pub mod cc58;"));
    assert!(!IDENTITY.contains("pub mod keystore;"));
    assert!(!IDENTITY.contains("pub mod seed_phrase;"));
}

#[test]
fn product_features_are_absent_from_consensus_roots() {
    let sources = [CHAIN, CHAIN_INFORMATION, FINALITY, HEADER, VERIFY];
    for forbidden in [
        "chat_mls",
        "openmls",
        "account_crypto",
        "account-crypto",
        "tuyu",
    ] {
        assert!(
            sources
                .iter()
                .all(|source| !source.to_lowercase().contains(forbidden)),
            "链共识核心重新引入了禁止能力: {forbidden}"
        );
    }
}

}

mod network_sync_boundary {
//! 固定完整轻节点的网络、同步、交易与内部 workspace 边界。 / Fix the network, synchronization, transaction and internal workspace boundaries of complete light nodes.

use std::path::Path;

const IDENTITY: &str = include_str!("../../../smoldot/lib/src/identity.rs");
const LIB: &str = include_str!("../../../smoldot/lib/src/lib.rs");
const LIB_MANIFEST: &str = include_str!("../../../smoldot/lib/Cargo.toml");
const LIBP2P: &str = include_str!("../../../smoldot/lib/src/libp2p.rs");
const NETWORK: &str = include_str!("../../../smoldot/lib/src/network.rs");
const NETWORK_SERVICE: &str = include_str!("../../../smoldot/light-base/src/network_service.rs");
const NOISE: &str = include_str!("../../../smoldot/lib/src/libp2p/connection/noise.rs");
const POW_WORKSPACE: &str = include_str!("../../../smoldot/Cargo.toml");
const SYNC: &str = include_str!("../../../smoldot/lib/src/sync.rs");
const TRANSACTIONS: &str = include_str!("../../../smoldot/lib/src/transactions.rs");

#[test]
fn light_client_module_closure_remains_present() {
    for module in [
        "pub mod chain_spec;",
        "pub mod informant;",
        "pub mod libp2p;",
        "pub mod network;",
        "pub mod sync;",
        "pub mod transactions;",
    ] {
        assert!(LIB.contains(module), "smoldot 入口缺少模块: {module}");
    }

    assert!(LIBP2P.contains("pub mod connection;"));
    assert!(LIBP2P.contains("pub mod peer_id;"));
    assert!(NETWORK.contains("pub mod codec;"));
    assert!(NETWORK.contains("pub mod service;"));
    assert!(SYNC.contains("pub mod all;"));
    assert!(SYNC.contains("pub mod warp_sync;"));
    assert!(TRANSACTIONS.contains("pub mod light_pool;"));
    assert!(TRANSACTIONS.contains("pub mod validate;"));
}

#[test]
fn workspace_contains_only_light_client_crates() {
    assert!(POW_WORKSPACE.contains("default-members = [\"lib\", \"light-base\"]"));
    assert!(!POW_WORKSPACE.contains("\"full-node\""));
    assert!(!POW_WORKSPACE.contains("\"wasm-node/rust\""));
    assert!(!LIB.contains("pub mod author;"));
    assert!(LIB.contains("pub mod identity;"));
    assert!(IDENTITY.contains("pub mod cc58;"));
}

#[test]
fn validated_dependency_closure_is_retained_without_secret_sources() {
    // 清单保留了CitizenApp经过验证的依赖声明。 Cargo.lock只能通过修剪无法到达的排除工作区来获得 成员，同时保留每个保留的注册表版本/校验和。
    // The manifest retains CitizenApp's validated dependency declarations.
    // Cargo.lock is derived only by pruning unreachable excluded workspace
    // members while preserving every retained registry version/checksum.
    for dependency in [
        "\nbip39 =",
        "\nhmac =",
        "\npbkdf2 =",
        "schnorrkel/getrandom",
    ] {
        assert!(
            LIB_MANIFEST.contains(dependency),
            "已验证依赖闭包缺失: {dependency}"
        );
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../smoldot/lib");
    for relative in [
        "src/author.rs",
        "src/author",
        "src/identity/keystore.rs",
        "src/identity/seed_phrase.rs",
    ] {
        assert!(
            !root.join(relative).exists(),
            "出现全节点私钥源码: {relative}"
        );
    }
}

#[test]
fn noise_keys_are_connection_scoped_and_zeroized() {
    assert!(NOISE.contains("zeroize::Zeroizing"));
    assert!(NETWORK_SERVICE.contains("Each connection has its own individual Noise key."));
    assert!(NETWORK_SERVICE.contains("connection::NoiseKey::new"));
    assert!(NETWORK_SERVICE.contains("fill_random_bytes"));
}

#[test]
fn product_features_and_cross_product_paths_are_absent() {
    let sources = [LIB, LIBP2P, NETWORK, SYNC, TRANSACTIONS];
    for forbidden in [
        "chat_mls",
        "openmls",
        "account_crypto",
        "account-crypto",
        "tuyu",
    ] {
        assert!(
            sources
                .iter()
                .all(|source| !source.to_lowercase().contains(forbidden)),
            "轻节点核心重新引入了禁止能力: {forbidden}"
        );
    }

    for forbidden_path in ["citizenapp/", "shared/citizen", "../GMB"] {
        assert!(!LIB_MANIFEST.contains(forbidden_path));
        assert!(!POW_WORKSPACE.contains(forbidden_path));
    }
}

}

mod state_runtime_boundary {
//! 固定轻节点状态、runtime 与 RPC 能力，并拒绝第二套私钥管理路径。 / Fix the light node status, runtime and RPC capabilities, and reject the second set of private key management paths.

use std::path::Path;

const DATABASE: &str = include_str!("../../../smoldot/lib/src/database.rs");
const EXECUTOR: &str = include_str!("../../../smoldot/lib/src/executor.rs");
const FULL_SQLITE: &str = include_str!("../../../smoldot/lib/src/database/full_sqlite.rs");
const IDENTITY: &str = include_str!("../../../smoldot/lib/src/identity.rs");
const JSON_RPC: &str = include_str!("../../../smoldot/lib/src/json_rpc.rs");
const CC58: &str = include_str!("../../../smoldot/lib/src/identity/cc58.rs");
const TRIE: &str = include_str!("../../../smoldot/lib/src/trie.rs");

#[test]
fn required_light_client_state_and_runtime_modules_remain_present() {
    for module in [
        "pub mod branch_search;",
        "pub mod calculate_root;",
        "pub mod minimize_proof;",
        "pub mod prefix_proof;",
        "pub mod proof_decode;",
        "pub mod proof_encode;",
        "pub mod trie_node;",
        "pub mod trie_structure;",
    ] {
        assert!(TRIE.contains(module), "trie 缺少模块: {module}");
    }

    for module in [
        "pub mod host;",
        "pub mod runtime_call;",
        "pub mod storage_diff;",
        "pub mod trie_root_calculator;",
        "pub mod vm;",
    ] {
        assert!(EXECUTOR.contains(module), "executor 缺少模块: {module}");
    }

    assert!(DATABASE.contains("pub mod finalized_serialize;"));
    assert!(DATABASE.contains("pub mod full_sqlite;"));
    assert!(FULL_SQLITE.contains("#![cfg(feature = \"database-sqlite\")]"));

    for module in [
        "pub mod methods;",
        "pub mod parse;",
        "pub mod payment_info;",
        "pub mod service;",
    ] {
        assert!(JSON_RPC.contains(module), "json_rpc 缺少模块: {module}");
    }
}

#[test]
fn identity_namespace_contains_only_public_cc58_capability() {
    assert!(IDENTITY.contains("pub mod cc58;"));
    assert!(!IDENTITY.contains("pub mod keystore;"));
    assert!(!IDENTITY.contains("pub mod seed_phrase;"));
    assert!(CC58.contains("pub fn encode("));
    assert!(CC58.contains("pub fn decode("));

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../smoldot/lib");
    for relative in ["src/identity/keystore.rs", "src/identity/seed_phrase.rs"] {
        assert!(
            !root.join(relative).exists(),
            "出现第二套私钥管理文件: {relative}"
        );
    }
}

#[test]
fn product_features_are_absent_from_state_runtime_roots() {
    let sources = [DATABASE, EXECUTOR, IDENTITY, JSON_RPC, CC58, TRIE];
    for forbidden in [
        "chat_mls",
        "openmls",
        "account_crypto",
        "account-crypto",
        "tuyu",
    ] {
        assert!(
            sources
                .iter()
                .all(|source| !source.to_lowercase().contains(forbidden)),
            "状态/runtime 核心重新引入了禁止能力: {forbidden}"
        );
    }
}

}
