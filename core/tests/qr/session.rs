//! 验证二维码会话绑定、期限和消费边界，以及SDK模块唯一入口。 / Verify the QR code session binding, term and consumption boundary, and the unique entrance of the SDK module.

use super::*;
use crate::sign::AccountSignature;
use crate::wallet::vault::SecretBuffer;

struct FixedClock(u64);
impl QrClock for FixedClock {
    fn now_epoch_seconds(&self) -> u64 {
        self.0
    }
}
fn account() -> AccountId32 {
    crate::sign::public_key(&SecretBuffer::try_new(vec![7; 32]).unwrap()).unwrap().into()
}
fn response(request: &SignRequest) -> SignResponse {
    SignResponse {
        current_account: None,
        request_id: request.request_id.clone(),
        expires_at: request.expires_at,
        signer_account_id: request.require_signer().unwrap(),
        signature: crate::sign::sign(
            &SecretBuffer::try_new(vec![7; 32]).unwrap(),
            &request.signing_message().unwrap(),
        )
        .unwrap()
        .into(),
    }
}
fn request(store: &mut QrSessionStore<FixedClock>) -> SignRequest {
    store.create(0x0400, account(), vec![4, 0, 3], 30).unwrap()
}
fn invalid(response: &SignResponse) -> SignResponse {
    let mut value = response.clone();
    let mut signature: [u8; 64] = value.signature.as_bytes().try_into().unwrap();
    signature[0] ^= 1;
    value.signature = AccountSignature::from_bytes(signature);
    value
}

#[test]
fn wrong_response_expiry_and_signature_leave_original_session_retryable() {
    let mut store = QrSessionStore::new(FixedClock(10));
    let request = request(&mut store);
    let mut answer = response(&request);
    answer.expires_at += 1;
    assert_eq!(
        store
            .verify_and_consume_response(&answer)
            .unwrap_err()
            .code(),
        QrErrorCode::Expired
    );
    assert!(store.is_pending(&request.request_id).unwrap());
    answer.expires_at = request.expires_at;
    assert_eq!(
        store
            .verify_and_consume_response(&invalid(&answer))
            .unwrap_err()
            .code(),
        QrErrorCode::InvalidSignature
    );
    assert!(store.is_pending(&request.request_id).unwrap());
    store.clock.0 = request.expires_at;
    assert!(!store.is_pending(&request.request_id).unwrap());
    store.clock.0 = 0;
    assert_eq!(
        store.is_pending(&request.request_id).unwrap_err().code(),
        QrErrorCode::ClockUnavailable
    );
}
#[test]
fn response_preflight_cannot_override_cancel_expiry_or_consumption() {
    let mut store = QrSessionStore::new(FixedClock(10));
    let request = request(&mut store);
    let answer = response(&request);
    for _ in 0..2 {
        assert!(store.verify_response(&answer).is_ok());
        assert!(store.is_pending(&request.request_id).unwrap());
    }
    assert_eq!(
        store.verify_response(&invalid(&answer)).unwrap_err().code(),
        QrErrorCode::InvalidSignature
    );
    let mut wrong = answer.clone();
    wrong.signer_account_id = AccountId32::from_bytes([3; 32]);
    assert_eq!(
        store.verify_response(&wrong).unwrap_err().code(),
        QrErrorCode::MismatchedAccount
    );
    wrong = answer.clone();
    wrong.request_id = "another-request".into();
    assert_eq!(
        store.verify_response(&wrong).unwrap_err().code(),
        QrErrorCode::MismatchedRequest
    );
    store.clock.0 = request.expires_at;
    assert_eq!(
        store
            .verify_and_consume_response(&answer)
            .unwrap_err()
            .code(),
        QrErrorCode::Expired
    );
    store.clock.0 = 10;
    assert!(store.verify_and_consume_response(&answer).is_ok());
    assert_eq!(
        store.verify_response(&answer).unwrap_err().code(),
        QrErrorCode::AlreadyConsumed
    );
    assert!(store.cancel(&request.request_id));
    assert_eq!(
        store.verify_response(&answer).unwrap_err().code(),
        QrErrorCode::MismatchedRequest
    );
}
#[test]
fn response_is_verified_bound_and_consumed_once() {
    let mut store = QrSessionStore::new(FixedClock(10));
    let request = request(&mut store);
    let answer = response(&request);
    let (_, signature) = store.verify_and_consume_response(&answer).unwrap();
    assert_eq!(signature, answer.signature);
    assert_eq!(
        store
            .verify_and_consume_response(&answer)
            .unwrap_err()
            .code(),
        QrErrorCode::AlreadyConsumed
    );
}
#[test]
fn invalid_signature_does_not_consume_session() {
    let mut store = QrSessionStore::new(FixedClock(10));
    let request = request(&mut store);
    let answer = response(&request);
    assert_eq!(
        store
            .verify_and_consume_response(&invalid(&answer))
            .unwrap_err()
            .code(),
        QrErrorCode::InvalidSignature
    );
    assert!(store.verify_and_consume_response(&answer).is_ok());
}
#[test]
fn active_session_count_is_bounded() {
    let mut store = QrSessionStore::new(FixedClock(10));
    for _ in 0..MAX_ACTIVE_SESSIONS {
        store.create(0x0400, account(), vec![4, 0], 30).unwrap();
    }
    assert_eq!(
        store
            .create(0x0400, account(), vec![4, 0], 30)
            .unwrap_err()
            .code(),
        QrErrorCode::CapacityExceeded
    );
}
#[test]
fn creation_keeps_expiry_in_cross_platform_signed_integer_domain() {
    let mut edge = QrSessionStore::new(FixedClock(i64::MAX as u64 - 1));
    assert_eq!(
        edge.create(0x0400, account(), vec![4, 0], 1)
            .unwrap()
            .expires_at,
        i64::MAX as u64
    );
    let mut overflow = QrSessionStore::new(FixedClock(i64::MAX as u64));
    assert_eq!(
        overflow
            .create(0x0400, account(), vec![4, 0], 1)
            .unwrap_err()
            .code(),
        QrErrorCode::InvalidField
    );
}

#[test]
fn pq_response_round_trips_shared_frames_and_is_consumed_once() {
    let child = [7; 32];
    let public = mldsa::public_key(&child);
    let account = mldsa::account_id(&public);
    let mut store = QrSessionStore::new(FixedClock(10));
    let request = store
        .create(
            0x0400,
            AccountId32::from_bytes(account),
            vec![4, 0, 3],
            30,
        )
        .unwrap();
    let message = mldsa::review_message(&account, &request.review_payload);
    let answer = SignResponse {
        current_account: None,
        request_id: request.request_id.clone(),
        expires_at: request.expires_at,
        signer_account_id: request.require_signer().unwrap(),
        signature: crate::sign::AccountSignature::pq(
            public,
            mldsa::sign(&child, &message).unwrap(),
        ),
    };
    let encoded = answer.encode().unwrap();
    let parsed = crate::qr::parse_at(&encoded, 10).unwrap();
    let normalized = parsed.normalized().unwrap();
    assert!(normalized.get("qr_frames").is_none());
    let mut encoder=qr_protocol::transport::Encoder::new(&encoded).unwrap();
    let mut decoder=qr_protocol::transport::Decoder::default();let mut complete=None;
    for _ in 0..100 {
        let frame=encoder.next_frame().unwrap();assert!(frame.len()<=2048);
        let received=decoder.receive(&frame).unwrap();if received.text.is_some(){complete=received.text;break}
    }
    assert_eq!(complete,Some(encoded));
    assert_eq!(
        normalized["signature"].as_str().unwrap().len(),
        2 + 5261 * 2
    );
    let (_, signature) = store.verify_and_consume_response(&answer).unwrap();
    assert_eq!(signature.to_wire().len(), 5261);
    assert!(store.verify_and_consume_response(&answer).is_err());
}

// 模块公开入口必须承载原业务实现，禁止恢复被替代的汇总层。 / The public entrance of the module must carry the original business implementation, and it is forbidden to restore the replaced summary layer.
#[test]
fn qr_store_and_contract_entries_have_one_public_surface() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for relative in [
        "core/src/qr/mod.rs",
        "core/src/store/mod.rs",
        "core/src/store/contract.rs",
    ] {
        let source = std::fs::read_to_string(root.join(relative)).unwrap();
        assert!(
            !source
                .lines()
                .any(|line| line.trim_start().starts_with("pub use ")),
            "{relative}"
        );
    }
    fn sources(directory: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                sources(&entry.path(), files);
            } else if entry.path().extension().is_some_and(|value| value == "rs") {
                files.push(entry.path());
            }
        }
    }
    fn reexports(source: &str) -> Vec<String> {
        let bytes = source.as_bytes();
        let mut tokens = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_whitespace() { i += 1; continue; }
            if bytes[i..].starts_with(b"//") {
                while i < bytes.len() && bytes[i] != b'\n' { i += 1; }
                continue;
            }
            if bytes[i..].starts_with(b"/*") {
                i += 2;
                let mut depth = 1;
                while i < bytes.len() && depth > 0 {
                    if bytes[i..].starts_with(b"/*") { depth += 1; i += 2; }
                    else if bytes[i..].starts_with(b"*/") { depth -= 1; i += 2; }
                    else { i += 1; }
                }
                continue;
            }
            let raw = if bytes[i] == b'r' { Some(i) }
                else if matches!(bytes[i], b'b' | b'c') && bytes.get(i + 1) == Some(&b'r') { Some(i + 1) }
                else { None };
            if let Some(r) = raw {
                let mut end = r + 1;
                while bytes.get(end) == Some(&b'#') { end += 1; }
                if bytes.get(end) == Some(&b'"') {
                    let hashes = end - r - 1;
                    i = end + 1;
                    while i < bytes.len() {
                        if bytes[i] == b'"' && bytes.get(i + 1..i + 1 + hashes)
                            .is_some_and(|suffix| suffix.iter().all(|byte| *byte == b'#')) {
                            i += 1 + hashes;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
                if end == r + 2 && bytes.get(end).is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_') {
                    i = end + 1;
                    while bytes.get(i).is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_') { i += 1; }
                    tokens.push(source[r..i].to_owned());
                    continue;
                }
            }
            if bytes[i] == b'"' {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' { i = (i + 2).min(bytes.len()); }
                    else if bytes[i] == b'"' { i += 1; break; }
                    else { i += 1; }
                }
                continue;
            }
            if bytes[i] == b'\'' {
                let mut end = i + 1;
                if bytes.get(end) == Some(&b'\\') {
                    let escape = bytes.get(end + 1).copied();
                    end += 2;
                    if escape == Some(b'u') && bytes.get(end) == Some(&b'{') {
                        while end < bytes.len() && bytes[end] != b'}' { end += 1; }
                        end += 1;
                    } else if escape == Some(b'x') { end += 2; }
                } else if let Some(value) = source.get(end..).and_then(|text| text.chars().next()) {
                    end += value.len_utf8();
                }
                if bytes.get(end) == Some(&b'\'') { i = end + 1; continue; }
            }
            let start = i;
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                i += 1;
                while bytes.get(i).is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_') { i += 1; }
            } else {
                i += source[i..].chars().next().unwrap().len_utf8();
            }
            tokens.push(source[start..i].to_owned());
        }
        let mut exports = Vec::new();
        for (i, token) in tokens.iter().enumerate() {
            if token != "pub" { continue; }
            let mut next = i + 1;
            if tokens.get(next).is_some_and(|token| token == "(") {
                next += 1;
                while tokens.get(next).is_some_and(|token| token != ")") { next += 1; }
                next += 1;
            }
            if !tokens.get(next).is_some_and(|token| token == "use") { continue; }
            let start = next + 1;
            next = start;
            while tokens.get(next).is_some_and(|token| token != ";") { next += 1; }
            exports.push(tokens[start..next].concat());
        }
        exports
    }
    const QR_REEXPORTS: [&str; 9] = [
        "enabled::cancel_unified_signing_session", "enabled::consume_default_account_qr_session",
        "enabled::consume_external_qr_session", "enabled::create_default_account_qr_session",
        "enabled::create_external_qr_session", "enabled::drop_sessions_for_owner",
        "enabled::external_qr_session_pending", "enabled::QrReviewResult", "enabled::*",
    ];
    // 词法边界和声明格式独立覆盖；注释、字符串及同名原始标识符不能当成转导。 / The lexical boundary and the declaration format are independently overwritten; annotations, strings and original identifiers of the same name cannot be used as transposition.
    assert!(reexports("// pub use forbidden;\n/* outer /* pub use forbidden; */ */").is_empty());
    assert!(reexports("let text = \"pub use forbidden;\"; let raw = r#\"pub use forbidden;\"#; let r#pub = 1;").is_empty());
    for visibility in ["pub", "pub(crate)", "pub(super)", "pub(in crate::abi)"] {
        for target in QR_REEXPORTS {
            let declaration = format!("{visibility}\n/* scope */ use\n{target};");
            assert_eq!(reexports(&declaration), vec![target.to_owned()]);
        }
        for target in ["enabled::old_alias", "crate::wallet::WalletService", "enabled::QrReviewResult as Old"] {
            let declaration = format!("{visibility}\nuse {target};");
            assert!(reexports(&declaration).iter().any(|value| !QR_REEXPORTS.contains(&value.as_str())));
        }
    }
    let mut files = Vec::new();
    sources(&root.join("core/src"), &mut files);
    for file in files {
        let relative = file.strip_prefix(root).unwrap();
        let source = std::fs::read_to_string(&file).unwrap();
        let exports = reexports(&source);
        assert!(
            exports.iter().all(|target| relative == std::path::Path::new("core/src/abi/qr.rs")
                && QR_REEXPORTS.contains(&target.as_str())),
            "{}", relative.display()
        );
    }
    assert!(std::fs::read_to_string(root.join("core/src/qr/mod.rs"))
        .unwrap()
        .contains("pub fn parse"));
    assert!(std::fs::read_to_string(root.join("core/src/store/mod.rs"))
        .unwrap()
        .contains("pub struct PublicStore"));
    assert!(std::fs::read_to_string(root.join("core/src/store/contract.rs"))
        .unwrap()
        .contains("pub trait WalletProfileStore"));
    for relative in [
        "core/src/qr/codec.rs",
        "core/src/store/public.rs",
        "core/src/store/error.rs",
        "core/src/store/key.rs",
        "core/src/abi/dart.rs",
        "core/src/abi/handles.rs",
        "core/src/abi/types.rs",
        "core/src/chain/events.rs",
        "core/src/chain/metadata.rs",
        "core/src/host.rs",
        "core/src/store/vault.rs",
        "core/src/transaction/monitor.rs",
        "core/tests/types",
        "core/src/types",
        "core/src/types.rs",
        "core/src/types/store.rs",
        "core/src/types/store_chain_database.rs",
        "core/src/types/store_runtime_cache.rs",
        "core/src/types/store_wallet_profile.rs",
    ] {
        assert!(!root.join(relative).exists(), "{relative}");
    }
}
