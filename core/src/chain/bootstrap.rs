//! SDK 启动节点建议。HTTPS 清单不是链状态真源，不能提供 RPC 或替换随包信任资产。 / SDK startup node suggestion. The HTTPS list is not the true source of the chain state and cannot provide RPC or replace the trusted assets that accompany the package.

#![forbid(unsafe_code)]
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::error::ContractResult;

use http_body_util::BodyExt;
use http_body_util::Empty;
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde_json::Map;
use serde_json::Value;
use std::time::Duration;
use url::Url;

const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(6);

fn invalid() -> ContractError {
    // 不记录远端响应原文；其中可能混入非 SDK 数据。 / The original remote response is not recorded; non-SDK data may be mixed in.
    ContractError::new(
        ContractErrorCode::Integrity,
        "CitizenSDK 启动节点建议不符合固定链合同",
    )
}

fn object<'a>(value: &'a Value, expected: &[&str]) -> ContractResult<&'a Map<String, Value>> {
    let object = value.as_object().ok_or_else(invalid)?;
    if object.len() != expected.len() || expected.iter().any(|key| !object.contains_key(*key)) {
        return Err(invalid());
    }
    Ok(object)
}

fn has_forbidden_key(value: &Value) -> bool {
    const FORBIDDEN: &[&str] = &[
        "rpc_url",
        "rpc_urls",
        "rpc_endpoint",
        "validator_rpc_url",
        "archive_rpc_url",
        "chain_rpc_url",
        "checkpoint",
        "checkpoint_url",
        "light_sync_state",
        "light_sync_state_url",
        "light_sync_state_sha256",
    ];
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            FORBIDDEN.contains(&key.to_ascii_lowercase().as_str()) || has_forbidden_key(value)
        }),
        Value::Array(array) => array.iter().any(has_forbidden_key),
        _ => false,
    }
}

/// 仅生成内存中的 bootNodes 投影，所有其他字段原值保留；不修改随包文件或数据库。 / Only the bootNodes projection in the memory is generated, and the original value of all other fields is retained; the package file or database is not modified.
pub(crate) fn merge_bootnodes(configured:&crate::chain::assets::ChainConfig,chain_spec: &str, bytes: &[u8]) -> ContractResult<String> {
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(invalid());
    }
    let wire: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if has_forbidden_key(&wire) {
        return Err(invalid());
    }
    let root = object(
        &wire,
        &[
            "is_ok",
            "schema",
            "generated_at",
            "cache_ttl_seconds",
            "chain",
            "light_client",
            "p2p",
            "security",
        ],
    )?;
    if root["is_ok"] != true
        || root["schema"] != "citizensdk.chain.bootstrap"
        || root["generated_at"].as_u64().is_none()
        || root["cache_ttl_seconds"].as_u64().is_none()
    {
        return Err(invalid());
    }
    let chain = object(
        &root["chain"],
        &[
            "chain_id",
            "protocol_id",
            "genesis_hash",
            "state_root",
            "cc58_format",
            "token_symbol",
            "token_decimals",
        ],
    )?;
    let light = object(
        &root["light_client"],
        &[
            "mode",
            "truth_source",
            "api_is_truth",
            "bundled_assets_required",
        ],
    )?;
    let security = object(
        &root["security"],
        &[
            "exposes_rpc_url",
            "rpc_proxy",
            "exposes_private_key_material",
            "validator_rpc_public",
        ],
    )?;
    let p2p = object(&root["p2p"], &["bootnodes", "min_peer_count_hint"])?;
    // 这两个字符串是服务端现有 wire 的逻辑资产标识，不作本机文件路径使用。 / These two strings are the logical asset identification of the existing wire on the server side and are not used as the local file path.
    if light["mode"] != "smoldot"
        || light["truth_source"] != "p2p_finalized_storage"
        || light["api_is_truth"] != false
        || light["bundled_assets_required"]
            != serde_json::json!([format!("chains/citizenchain-{}.json",configured.country_code.to_ascii_lowercase())])
        || security.values().any(|value| value != &Value::Bool(false))
        || p2p["min_peer_count_hint"].as_u64().is_none()
    {
        return Err(invalid());
    }
    let mut spec: Value = serde_json::from_str(chain_spec).map_err(|_| invalid())?;
    let genesis_hash = format!("0x{}", hex::encode(configured.identity.genesis_hash().as_bytes()));
    let remote_genesis = chain["genesis_hash"]
        .as_str()
        .ok_or_else(invalid)?
        .to_ascii_lowercase();
    let remote_state = chain["state_root"]
        .as_str()
        .ok_or_else(invalid)?
        .to_ascii_lowercase();
    if chain["chain_id"] != configured.identity.chain_id()
        || chain["protocol_id"] != configured.identity.protocol_id()
        || spec["id"] != chain["chain_id"]
        || spec["protocolId"] != chain["protocol_id"]
        || remote_genesis != genesis_hash
        || spec["genesis"]["stateRootHash"] != remote_state
        || chain["cc58_format"] != configured.cc58_prefix
        || spec["properties"]["cc58Format"] != chain["cc58_format"]
        || chain["token_symbol"] != configured.token_symbol
        || chain["token_decimals"] != configured.token_decimals
    {
        return Err(invalid());
    }
    let raw = p2p["bootnodes"].as_array().ok_or_else(invalid)?;
    let mut nodes: Vec<Value> = Vec::new();
    for value in raw {
        // 建议只能包含DNS/WSS；真正multiaddr/peer-id解析及握手仍只由smoldot完成。 / It is recommended that only DNS/WSS can be included; real multiaddr/peer-id resolution and handshake are still only done by smoldot.
        if let Some(node) = value
            .as_str()
            .filter(|node| node.len() <= 256 && matches!(node.split('/').collect::<Vec<_>>().as_slice(), ["", "dns" | "dns4" | "dns6", host, "tcp", port, "wss", "p2p", peer] if !host.is_empty() && port.parse::<u16>().is_ok_and(|value| value != 0) && !peer.is_empty()))
        {
            let value = Value::String(node.to_owned());
            if !nodes.contains(&value) {
                nodes.push(value);
            }
        }
    }
    for value in spec["bootNodes"].as_array().ok_or_else(invalid)? {
        if !nodes.contains(value) {
            nodes.push(value.clone());
        }
    }
    spec["bootNodes"] = Value::Array(nodes);
    serde_json::to_string(&spec).map_err(|_| invalid())
}

pub(crate) fn endpoint(base: &str) -> ContractResult<Url> {
    let base = base.trim().trim_end_matches('/');
    let url = Url::parse(base).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    Url::parse(&format!("{base}/chain/citizensdk/bootstrap")).map_err(|_| invalid())
}

fn accept_content_length(headers: &http::HeaderMap) -> ContractResult<()> {
    if let Some(value) = headers.get(http::header::CONTENT_LENGTH) {
        let declared = value
            .to_str()
            .ok()
            .and_then(|text| text.parse::<u64>().ok())
            .ok_or_else(invalid)?;
        if declared > MAX_RESPONSE_BYTES as u64 {
            return Err(invalid());
        }
    }
    Ok(())
}

fn append_bounded(bytes: &mut Vec<u8>, chunk: &[u8]) -> ContractResult<()> {
    if bytes
        .len()
        .checked_add(chunk.len())
        .is_none_or(|length| length > MAX_RESPONSE_BYTES)
    {
        return Err(invalid());
    }
    bytes.extend_from_slice(chunk);
    Ok(())
}

/// 复用 provider 的 Tokio runtime；证书与主机名交给系统验证器，完整响应受 / Reuse provider's Tokio runtime; the certificate and host name are handed over to the system verifier, and the full response is
/// 同一六秒预算与实际字节数上限约束，不使用进程全局的 TLS 提供者。 / The same six-second budget is constrained by the actual byte limit, and the global TLS provider of the process is not used.
pub(crate) async fn discover(configured:&crate::chain::assets::ChainConfig,chain_spec: &str) -> ContractResult<String> {
    let Some(base) = configured.bootstrap_url.as_deref() else {
        return Ok(chain_spec.to_owned());
    };
    let url = endpoint(base)?;
    tokio::time::timeout(TIMEOUT, async {
        let connector = HttpsConnectorBuilder::new()
            .with_provider_and_platform_verifier(rustls::crypto::ring::default_provider())
            .map_err(|_| invalid())?
            .https_only()
            .enable_http1()
            .build();
        let client =
            Client::builder(TokioExecutor::new()).build::<_, Empty<bytes::Bytes>>(connector);
        let request = http::Request::builder()
            .method(http::Method::GET)
            .uri(url.as_str())
            .header(http::header::ACCEPT, "application/json")
            .body(Empty::new())
            .map_err(|_| invalid())?;
        let mut response = client.request(request).await.map_err(|_| invalid())?;
        if response.status() != http::StatusCode::OK {
            return Err(invalid());
        }
        accept_content_length(response.headers())?;
        let mut bytes = Vec::new();
        while let Some(frame) = response.body_mut().frame().await {
            let chunk = frame
                .map_err(|_| invalid())?
                .into_data()
                .map_err(|_| invalid())?;
            append_bounded(&mut bytes, &chunk)?;
        }
        merge_bootnodes(configured,chain_spec, &bytes)
    })
    .await
    .map_err(|_| {
        ContractError::new(
            ContractErrorCode::Timeout,
            "CitizenSDK 启动节点建议读取超时",
        )
    })?
}

#[cfg(test)]
mod tests {
//! 原 Dart 启动清单的信任边界在正式 provider 上验证；不访问公网，直接消费所有者的正式链身份夹具。 / The trust boundary of the original Dart launch list is verified on the official provider; do not access the public network and directly consume the official chain identity fixtures of the owner.
// 测试只使用固定公开夹具；解析失败必须终止测试，生产解析仍返回类型化错误。 / The test only uses fixed public fixtures; if the parsing fails, the test must be terminated, and the production parsing still returns typified errors.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const SPEC: &str = include_str!("../../../chains/citizenchain-cn.json");
const WIRE: &str = include_str!("../../tests/abi/bootstrap.json");

fn manifest() -> Value {
    let mut wire: Value = serde_json::from_str(WIRE).expect("shared bootstrap fixture");
    let spec: Value = serde_json::from_str(SPEC).expect("spec");
    let config = crate::chain::assets::network("CN").unwrap().config;
    wire["chain"]["chain_id"] = config.identity.chain_id().into();
    wire["chain"]["protocol_id"] = config.identity.protocol_id().into();
    wire["chain"]["genesis_hash"] = format!("0x{}", hex::encode(config.identity.genesis_hash().as_bytes())).into();
    wire["chain"]["state_root"] = spec["genesis"]["stateRootHash"].clone();
    wire["chain"]["cc58_format"] = config.cc58_prefix.into();
    wire["chain"]["token_symbol"] = config.token_symbol.clone().into();
    wire["chain"]["token_decimals"] = config.token_decimals.into();
    wire["p2p"]["bootnodes"] = spec["bootNodes"].clone();
    wire
}

fn merge(wire: &Value) -> ContractResult<Value> {
    let bytes = serde_json::to_vec(wire).expect("fixture JSON");
    serde_json::from_str(&merge_bootnodes(&crate::chain::assets::network("CN").unwrap().config,SPEC, &bytes)?).map_err(|_| invalid())
}

#[test]
fn advice_changes_only_bootnodes_and_preserves_bundled_nodes() {
    let wire = manifest();
    let mut original: Value = serde_json::from_str(SPEC).expect("chainspec");
    let merged = merge(&wire).expect("valid advice");
    let nodes = merged["bootNodes"].as_array().expect("nodes");
    assert_eq!(
        nodes.first(),
        wire["p2p"]["bootnodes"].as_array().unwrap().first()
    );
    for node in original["bootNodes"].as_array().unwrap() {
        assert!(nodes.contains(node));
    }
    original["bootNodes"] = merged["bootNodes"].clone();
    assert_eq!(original, merged);
}

#[test]
fn rejects_unknown_fields_at_every_wire_boundary() {
    for pointer in ["", "/chain", "/light_client", "/p2p", "/security"] {
        let mut wire = manifest();
        wire.pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("business".into(), true.into());
        assert!(merge(&wire).is_err(), "{pointer}");
    }
}

#[test]
fn rejects_wrong_identity_or_authority_even_with_valid_bootnodes() {
    let original = manifest();
    let changed_text = |key: &str| Value::from(format!("{}-other", original["chain"][key].as_str().unwrap()));
    let changed_hash = |key: &str| {
        let mut hash = original["chain"][key].as_str().unwrap().as_bytes().to_vec();
        hash[2] = if hash[2] == b'0' { b'1' } else { b'0' };
        Value::from(String::from_utf8(hash).unwrap())
    };
    for (pointer, bad) in [
        ("/is_ok", Value::Bool(false)),
        ("/schema", "other".into()),
        ("/chain/chain_id", changed_text("chain_id")),
        ("/chain/protocol_id", changed_text("protocol_id")),
        (
            "/chain/genesis_hash",
            changed_hash("genesis_hash"),
        ),
        ("/chain/state_root", changed_hash("state_root")),
        ("/chain/cc58_format", (u64::from(crate::chain::assets::network("CN").unwrap().config.cc58_prefix) + 1).into()),
        ("/chain/token_symbol", changed_text("token_symbol")),
        ("/chain/token_decimals", ((original["chain"]["token_decimals"].as_u64().unwrap() + 1) % 256).into()),
        ("/light_client/mode", "rpc".into()),
        ("/light_client/truth_source", "api".into()),
        ("/light_client/api_is_truth", true.into()),
        (
            "/light_client/bundled_assets_required",
            serde_json::json!([]),
        ),
        ("/generated_at", (-1).into()),
        ("/cache_ttl_seconds", "60".into()),
        ("/p2p/min_peer_count_hint", (-1).into()),
    ] {
        let mut wire = manifest();
        *wire.pointer_mut(pointer).unwrap() = bad;
        assert!(merge(&wire).is_err(), "{pointer}");
    }
    for flag in [
        "exposes_rpc_url",
        "rpc_proxy",
        "exposes_private_key_material",
        "validator_rpc_public",
    ] {
        let mut wire = manifest();
        wire["security"][flag] = true.into();
        assert!(merge(&wire).is_err(), "{flag}");
    }
}

#[test]
fn rejects_rpc_and_checkpoint_keys_recursively_and_case_insensitively() {
    for key in ["rpc_url", "RPC_URLS", "checkpoint", "light_sync_state_url"] {
        let mut wire = manifest();
        wire["p2p"]["bootnodes"] = serde_json::json!([{key: "https://untrusted.invalid"}]);
        assert!(merge(&wire).is_err(), "{key}");
    }
}

#[test]
fn nodes_are_filtered_deduplicated_without_a_second_multiaddr_parser() {
    let mut wire = manifest();
    let first = wire["p2p"]["bootnodes"][0].clone();
    wire["p2p"]["bootnodes"] = serde_json::json!([
        first,
        first,
        false,
        "https://node.invalid",
        "/missing-peer",
        format!("/{}/p2p/id", "a".repeat(256))
    ]);
    let merged = merge(&wire).unwrap();
    assert_eq!(
        merged["bootNodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| **node == first)
            .count(),
        1
    );
    let mut empty = manifest();
    empty["p2p"]["bootnodes"] = serde_json::json!([]);
    let original: Value = serde_json::from_str(SPEC).unwrap();
    assert_eq!(merge(&empty).unwrap(), original);
}

#[test]
fn endpoint_is_fixed_https_and_rejects_credentials_queries_and_fragments() {
    assert_eq!(
        endpoint(" https://example.invalid/api/ ").unwrap().as_str(),
        "https://example.invalid/api/chain/citizensdk/bootstrap"
    );
    for base in [
        "http://example.invalid",
        "https://u:p@example.invalid",
        "https://example.invalid?a=1",
        "https://example.invalid/#x",
        "relative",
    ] {
        assert!(endpoint(base).is_err(), "{base}");
    }
    assert_eq!(TIMEOUT, Duration::from_secs(6));
}

#[test]
fn malformed_or_oversized_responses_are_not_accepted() {
    assert!(merge_bootnodes(&crate::chain::assets::network("CN").unwrap().config,SPEC, b"not json").is_err());
    assert!(merge_bootnodes(&crate::chain::assets::network("CN").unwrap().config,SPEC, &vec![b' '; MAX_RESPONSE_BYTES + 1]).is_err());
    assert!(merge_bootnodes(&crate::chain::assets::network("CN").unwrap().config,"{}", &serde_json::to_vec(&manifest()).unwrap()).is_err());
}

#[test]
fn https_response_length_is_bounded_before_and_during_streaming() {
    let mut headers = http::HeaderMap::new();
    assert!(accept_content_length(&headers).is_ok());
    headers.insert(
        http::header::CONTENT_LENGTH,
        http::HeaderValue::from_str(&MAX_RESPONSE_BYTES.to_string()).unwrap(),
    );
    assert!(accept_content_length(&headers).is_ok());
    headers.insert(
        http::header::CONTENT_LENGTH,
        http::HeaderValue::from_str(&(MAX_RESPONSE_BYTES + 1).to_string()).unwrap(),
    );
    assert!(accept_content_length(&headers).is_err());
    headers.insert(
        http::header::CONTENT_LENGTH,
        http::HeaderValue::from_static("invalid"),
    );
    assert!(accept_content_length(&headers).is_err());

    let mut bytes = Vec::new();
    assert!(append_bounded(&mut bytes, &[1, 2]).is_ok());
    assert!(append_bounded(&mut bytes, &vec![3; MAX_RESPONSE_BYTES - 2]).is_ok());
    assert_eq!(bytes.len(), MAX_RESPONSE_BYTES);
    assert!(append_bounded(&mut bytes, &[4]).is_err());
    assert_eq!(bytes.len(), MAX_RESPONSE_BYTES);
}

#[test]
fn advice_never_adds_tcp_plain_websocket_or_ip_addresses() {
    let mut wire = manifest();
    let rejected = [
        "/dns4/fixture.invalid/tcp/30333/p2p/peer",
        "/dns4/fixture.invalid/tcp/30333/ws/p2p/peer",
        "/ip4/127.0.0.1/tcp/30333/ws/p2p/peer",
        "/dns4/fixture.invalid/tcp/0/wss/p2p/peer",
    ];
    wire["p2p"]["bootnodes"] = serde_json::json!(rejected);
    let original: Value = serde_json::from_str(SPEC).expect("spec");
    assert_eq!(merge(&wire).expect("filtered advice"), original);
}

}
