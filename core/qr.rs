//! 编解码QR_V1二维码并公开受控扫码签名会话。 / Code and decode the QR_V1 QR code and publish the controlled scanning signature session.

#![deny(unsafe_code)]

pub mod session {
    //! 管理二维码签名会话，核对账户、期限及真实签名后原子消费响应。 / Manage the QR code signature session, check the account, period and the atomic consumption response after the real signature.

    use std::collections::BTreeMap;
    use std::time::SystemTime;
    use std::time::UNIX_EPOCH;

    use crate::sign::AccountSignature;
    use crate::sign::SigningTransform;
    use crate::chain::AccountId32;

    use crate::qr::QrError;
    use crate::qr::QrErrorCode;
    use crate::qr::SignRequest;
    use crate::qr::SignResponse;

    const MAX_ACTIVE_SESSIONS: usize = 64;

    pub trait QrClock: Send + Sync {
        fn now_epoch_seconds(&self) -> u64;
    }

    pub struct SystemQrClock;

    impl QrClock for SystemQrClock {
        fn now_epoch_seconds(&self) -> u64 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_secs())
        }
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct QrSession {
        request: SignRequest,
        transform: SigningTransform,
        consumed: bool,
    }

    impl QrSession {
        pub const fn request(&self) -> &SignRequest {
            &self.request
        }

        pub const fn is_consumed(&self) -> bool {
            self.consumed
        }

        /// 变换是本地会话状态，永远不会从不透明的QR操作值中推断出来。 / The transform is local session state and is never inferred from opaque QR action values.
        pub const fn transform(&self) -> &SigningTransform {
            &self.transform
        }
    }

    pub struct QrSessionStore<C: QrClock> {
        clock: C,
        sessions: BTreeMap<String, QrSession>,
    }

    impl<C: QrClock> QrSessionStore<C> {
        pub const fn new(clock: C) -> Self {
            Self {
                clock,
                sessions: BTreeMap::new(),
            }
        }

        pub fn create(
            &mut self,
            action: u16,
            signer_account_id: AccountId32,
            review_payload: Vec<u8>,
            ttl_seconds: u64,
        ) -> Result<SignRequest, QrError> {
            self.create_with_transform(
                action,
                signer_account_id,
                review_payload,
                SigningTransform::SubstrateSigningPayload,
                ttl_seconds,
            )
        }

        /// 创建一个传输会话，其加密转换由呼叫者固定 通用签名意图。 `action`仍然是不透明的传输元数据。
        /// Creates one transport session whose cryptographic transform is fixed by the caller's
        /// generic signing intent. `action` remains opaque transport metadata.
        pub fn create_with_transform(
            &mut self,
            action: u16,
            signer_account_id: AccountId32,
            review_payload: Vec<u8>,
            transform: SigningTransform,
            ttl_seconds: u64,
        ) -> Result<SignRequest, QrError> {
            if ttl_seconds == 0 || ttl_seconds > qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS {
                return Err(QrError::new(
                    QrErrorCode::InvalidField,
                    "二维码签名期限超出协议允许范围",
                ));
            }
            let now = self.clock.now_epoch_seconds();
            if now == 0 {
                return Err(QrError::new(
                    QrErrorCode::ClockUnavailable,
                    "系统时钟不可用",
                ));
            }
            let expires_at = now
                .checked_add(ttl_seconds)
                .ok_or_else(|| QrError::new(QrErrorCode::InvalidField, "二维码期限溢出"))?;
            self.create_with_transform_until(
                action,
                signer_account_id,
                review_payload,
                transform,
                expires_at,
            )
        }

        /// 创建在已冻结 Unix 时间戳到期的会话。SDK 钱包变更使用此入口，使签名到期时间与传输到期时间逐字节一致。
        /// Creates a session ending at an already frozen Unix timestamp. SDK wallet mutations use
        /// this so their signed expiry and transport expiry are exactly the same bytes.
        pub fn create_with_transform_until(
            &mut self,
            action: u16,
            signer_account_id: AccountId32,
            review_payload: Vec<u8>,
            transform: SigningTransform,
            expires_at: u64,
        ) -> Result<SignRequest, QrError> {
            let now = self.clock.now_epoch_seconds();
            if now == 0 {
                return Err(QrError::new(
                    QrErrorCode::ClockUnavailable,
                    "系统时钟不可用",
                ));
            }
            if expires_at <= now
                || expires_at.saturating_sub(now) > qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS
            {
                return Err(QrError::new(
                    QrErrorCode::InvalidField,
                    "二维码签名期限超出协议允许范围",
                ));
            }
            let login = crate::sign::offbank_login(action, &review_payload, signer_account_id.as_bytes(), now)
                .map_err(|reason| QrError::new(QrErrorCode::InvalidField, reason))?;
            // 转交冷钱包时不得因创建会话跨秒而延长已签入的提交期限。
            if crate::sign::is_mandate(action) {
                let scope = crate::sign::mandate_scope(action, &review_payload)
                    .map_err(|reason| QrError::new(QrErrorCode::InvalidField, reason))?;
                let prefix = qr_protocol::sign::binary_domain_prefix(scope.tag);
                if signer_account_id.as_bytes() != &scope.signer
                    || expires_at > scope.deadline / 1000
                    || scope.deadline / 1000 > now.saturating_add(qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS)
                    || transform != SigningTransform::Blake2Domain(prefix.to_vec())
                {
                    return Err(QrError::new(QrErrorCode::InvalidField, "授权账户、期限或签名域不符"));
                }
            }
            self.sessions
                .retain(|_, session| session.request.expires_at > now);
            if self.sessions.len() >= MAX_ACTIVE_SESSIONS {
                return Err(QrError::new(
                    QrErrorCode::CapacityExceeded,
                    "同一实例的有效二维码签名会话超过上限",
                ));
            }
            let (request_id, expires_at, review_payload) = if let Some((id, system, expiry)) = login {
                if expiry > expires_at || transform != SigningTransform::Raw || self.sessions.contains_key(id) {
                    return Err(QrError::new(QrErrorCode::InvalidField, "银行登录请求重复或期限不符"));
                }
                (id.to_owned(), expiry, system.as_bytes().to_vec())
            } else {
                (crate::qr::new_request_id("")?, expires_at, review_payload)
            };
            let request = SignRequest {
                algorithm_hint: 0,
                request_id: request_id.clone(),
                expires_at,
                action,
                signer_account_id: Some(signer_account_id),
                review_payload,
            };
            transform
                .validate()
                .map_err(|_| QrError::new(QrErrorCode::InvalidField, "签名 transform 无效"))?;
            request.encode()?;
            self.sessions.insert(
                request_id,
                QrSession {
                    request: request.clone(),
                    transform,
                    consumed: false,
                },
            );
            Ok(request)
        }

        /// 核对关联、账户、期限和对应算法的实际签名后原子消费响应。 / Check the atomic consumption response after the actual signature of the association, account, term and corresponding algorithm.
        ///
        /// 无效签名绝不改变会话状态；同一请求只有首次有效响应可以成功。 / An invalid signature will never change the session status; only the first valid response of the same request can be successful.
        /// 只验证原会话，不消费；预检与最终消费共用同一账户、期限和transform校验。 / Only verify the original session, no consumption; pre-inspection and final consumption share the same account, period and transform verification.
        pub fn verify_response(
            &self,

            response: &SignResponse,
        ) -> Result<(SignRequest, AccountSignature), QrError> {
            let session = self.sessions.get(&response.request_id).ok_or_else(|| {
                QrError::new(QrErrorCode::MismatchedRequest, "签名响应没有对应的本地请求")
            })?;
            if session.consumed {
                return Err(QrError::new(
                    QrErrorCode::AlreadyConsumed,
                    "签名请求已经消费",
                ));
            }
            let now = self.clock.now_epoch_seconds();
            if now == 0 {
                return Err(QrError::new(
                    QrErrorCode::ClockUnavailable,
                    "系统时钟不可用",
                ));
            }
            if session.request.expires_at <= now || response.expires_at != session.request.expires_at {
                return Err(QrError::new(QrErrorCode::Expired, "签名响应已经过期"));
            }
            if Some(response.signer_account_id) != session.request.signer_account_id {
                return Err(QrError::new(
                    QrErrorCode::MismatchedAccount,
                    "签名响应账户与请求不一致",
                ));
            }
            let request = session.request.clone();
            if request.algorithm_hint != 0 && request.algorithm_hint != response.signature.algorithm() {
                return Err(QrError::new(QrErrorCode::InvalidSignature, "签名算法与原请求不一致"));
            }
            let signer_account_id = response.signer_account_id;
            let login = request.offbank_login_message()?;
            let message = crate::sign::signing_message_for_account(
                signer_account_id,
                login.as_deref().unwrap_or(&request.review_payload),
                &session.transform,
                response.signature.algorithm(),
            )
            .map_err(|_| QrError::new(QrErrorCode::InvalidField, "签名 transform 或载荷无效"))?;
            let verified = crate::sign::verify(signer_account_id, message, response.signature.clone())
                .map_err(|_| QrError::new(QrErrorCode::InvalidSignature, "签名响应无法通过账户验签"))?;
            if !verified {
                return Err(QrError::new(
                    QrErrorCode::InvalidSignature,
                    "签名响应无法通过账户验签",
                ));
            }
            let verified_at = self.clock.now_epoch_seconds();
            if verified_at == 0 {
                return Err(QrError::new(
                    QrErrorCode::ClockUnavailable,
                    "系统时钟不可用",
                ));
            }
            if request.expires_at <= verified_at {
                return Err(QrError::new(QrErrorCode::Expired, "验签完成时请求已过期"));
            }
            Ok((request, response.signature.clone()))
        }

        /// 预检不是可复用授权：每次消费重新执行同一校验，再单次标记消费。 / The pre-inspection is not a reusable authorization: the same verification is re-executed for each consumption, and then the consumption is marked once.
        pub fn verify_and_consume_response(
            &mut self,

            response: &SignResponse,
        ) -> Result<(SignRequest, AccountSignature), QrError> {
            let verified = self.verify_response(response)?;
            self.consume_verified(&response.request_id)?;
            Ok(verified)
        }

        /// 仅在持有所属会话锁并刚完成验签后使用。 / It is only used after holding the session lock and just completing the signature verification.
        pub(crate) fn consume_verified(&mut self, request_id: &str) -> Result<(), QrError> {
            let session = self
                .sessions
                .get_mut(request_id)
                .ok_or_else(|| QrError::new(QrErrorCode::MismatchedRequest, "missing QR session"))?;
            if session.consumed {
                return Err(QrError::new(
                    QrErrorCode::AlreadyConsumed,
                    "QR session consumed",
                ));
            }
            session.consumed = true;
            Ok(())
        }

        pub fn cancel(&mut self, request_id: &str) -> bool {
            self.sessions.remove(request_id).is_some()
        }

        /// 重扫依据本地原请求期限，而不是错误回扫自己声明的期限；不在查询中消费。 / Re-scan according to the local original request period, instead of mistakenly scanning the time limit declared by yourself; do not consume in the query.
        pub fn is_pending(&self, request_id: &str) -> Result<bool, QrError> {
            let now = self.clock.now_epoch_seconds();
            if now == 0 {
                return Err(QrError::new(
                    QrErrorCode::ClockUnavailable,
                    "系统时钟不可用",
                ));
            }
            Ok(self
                .sessions
                .get(request_id)
                .is_some_and(|session| !session.consumed && session.request.expires_at > now))
        }
    }

    #[cfg(test)]
    mod tests {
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
        fn offbank_login_preserves_challenge_and_verifies_original_message() {
            let mut store = QrSessionStore::new(FixedClock(10));
            let wallet = account();
            let system = format!("offbank/0x{}/GD001-SFGF3-665544817-2026", "11".repeat(32));
            let id = "ab".repeat(32);
            let message = qr_protocol::sign::offbank_login_message(&id, &system, 40000,
                &crate::qr::hex(wallet.as_bytes())).unwrap();
            let req = store.create_with_transform(qr_protocol::sign::QR_ACTION_LOGIN, wallet,
                message.clone(), SigningTransform::Raw, 31).unwrap();
            assert_eq!(req.request_id, id);
            assert_eq!(req.expires_at, 40);
            assert_eq!(req.review_payload, system.as_bytes());
            assert_eq!(req.signing_message().unwrap(), message);
            let signed = response(&req);
            assert!(store.verify_and_consume_response(&signed).is_ok());
            assert!(store.verify_and_consume_response(&signed).is_err());
        }

        #[test]
        fn malformed_funding_actions_cannot_use_generic_qr_signing() {
            let mut store = QrSessionStore::new(FixedClock(10));
            let login = qr_protocol::sign::QR_ACTION_LOGIN;
            for (action, payload) in [
                (35, vec![0; 32]),
                (login, b"offbank/unknown/offbank".to_vec()),
                (login, b"QR_V1|2|id|offbank/unknown/offbank|40|wallet".to_vec()),
            ] {
                assert!(store.create_with_transform(action, account(), payload,
                    SigningTransform::Raw, 30).is_err());
            }
            assert!(store.create_with_transform(login, account(), b"onstate".to_vec(),
                SigningTransform::Raw, 30).is_ok());
        }

        #[cfg(feature = "chain")]
        #[test]
        fn mandate_qr_binds_signer_domain_and_exact_deadline() {
            use qr_protocol::sign::*;
            use subxt_core::ext::codec::Encode;
            let mut store = QrSessionStore::new(FixedClock(10));
            let signer = account();
            let data = mandate::OffbankPay {
                genesis_hash: [1; 32],
                offbank_cid: b"GD001-SFGF3-665544817-2026".to_vec(),
                payer_account_id: *signer.as_bytes(),
                recipient_offbank_cid: b"GD001-SFGF3-665544817-2026".to_vec(),
                recipient_account_id: [3; 32], amount: 100, max_fee: 1, request_id: [2; 32],
                valid_until_ms: 40_999,
                registration_id: [4; 32], expires_at_ms: 60_000,
            };
            let action = QR_ACTION_OFFBANK_PAY;
            let correct = SigningTransform::Blake2Domain(binary_domain_prefix(OP_SIGN_OFFBANK_PAY).to_vec());
            let wrong = SigningTransform::Blake2Domain(binary_domain_prefix(OP_SIGN_CITIZENPAY_AUTHORIZE).to_vec());
            assert!(store.create_with_transform(action, signer, data.encode(), wrong, 30).is_err());
            assert!(store.create_with_transform(34, signer, data.encode(), SigningTransform::Raw, 30).is_err());
            assert!(store.create_with_transform(action, signer, data.encode(), correct.clone(), 31).is_err());
            assert!(store.create_with_transform(action, AccountId32::from_bytes([0; 32]),
                data.encode(), correct.clone(), 30).is_err());
            let req = store.create_with_transform(action, signer, data.encode(), correct, 30).unwrap();
            let answer = SignResponse {
                current_account: None, request_id: req.request_id, expires_at: req.expires_at,
                signer_account_id: signer,
                signature: crate::sign::sign(&SecretBuffer::try_new(vec![7; 32]).unwrap(),
                    &data.digest()).unwrap().into(),
            };
            assert!(store.verify_and_consume_response(&answer).is_ok());
            assert!(store.verify_and_consume_response(&answer).is_err());
        }

        #[test]
        fn payout_approval_pins_the_external_wallet_and_domain_once() {
            let mut store = QrSessionStore::new(FixedClock(10));
            let prefix = qr_protocol::sign::binary_domain_prefix(qr_protocol::sign::OP_SIGN_CITIZENPAY_PAYOUT);
            let transform = SigningTransform::Blake2Domain(prefix.to_vec());
            let payload = vec![0x11; 180];
            let request = store.create_with_transform(
                qr_protocol::sign::QR_ACTION_CITIZENPAY_PAYOUT_APPROVAL,
                account(), payload.clone(), transform.clone(), 30,
            ).unwrap();
            assert_eq!(store.verify_response(&response(&request)).unwrap_err().code(), QrErrorCode::InvalidSignature);
            let mut answer = response(&request);
            let digest = crate::sign::apply_signing_transform(&payload, &transform).unwrap();
            answer.signature = crate::sign::sign(
                &SecretBuffer::try_new(vec![7; 32]).unwrap(), &digest,
            ).unwrap().into();
            let mut other = answer.clone();
            other.signer_account_id = AccountId32::from_bytes([8; 32]);
            assert_eq!(store.verify_response(&other).unwrap_err().code(), QrErrorCode::MismatchedAccount);
            assert!(store.verify_and_consume_response(&answer).is_ok());
            assert!(store.verify_and_consume_response(&answer).is_err());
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
            let public = ::runtime::mldsa::public_key(&child);
            let account = ::runtime::mldsa::account_id(&public);
            let mut store = QrSessionStore::new(FixedClock(10));
            let request = store
                .create(
                    0x0400,
                    AccountId32::from_bytes(account),
                    vec![4, 0, 3],
                    30,
                )
                .unwrap();
            let message = ::runtime::extrinsic::review_message(&account, &request.review_payload);
            let answer = SignResponse {
                current_account: None,
                request_id: request.request_id.clone(),
                expires_at: request.expires_at,
                signer_account_id: request.require_signer().unwrap(),
                signature: crate::sign::AccountSignature::pq(
                    public,
                    ::runtime::mldsa::sign(&child, &message).unwrap(),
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
    }
}

use session::QrClock;

use session::SystemQrClock;

use std::collections::BTreeSet;

use crate::chain::AccountId32;
use crate::sign::AccountSignature;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::de;
use serde::de::Deserialize;
use serde::de::Deserializer;
use serde::de::MapAccess;
use serde::de::SeqAccess;
use serde::de::Visitor;
use serde_json::Map;
use serde_json::Value;

pub const QR_V1: &str = "QR_V1";
/// QR Code Model 2、纠错等级 M 的最大字节容量。 / QR Code Model 2. The maximum byte capacity of error correction level M.
pub const MAX_QR_TEXT_BYTES: usize = 2331;
pub const MAX_QR_JSON_BYTES: usize = qr_protocol::transport::MAX_MESSAGE_BYTES;
/// 公开投影包含规范文本及十六进制载荷，容量不同于线上消息。
/// Public projection contains canonical text plus hex payload, not another wire message.
pub const MAX_QR_PROJECTION_BYTES: usize = 3 * MAX_QR_JSON_BYTES;
/// 跨语言扫码与签名结果的容量只由 Core 交付。
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn citizensdk_signing_text_limit(field: u32) -> u64 {
    match field {
        0 => MAX_QR_TEXT_BYTES as u64,
        1 => MAX_QR_JSON_BYTES as u64,
        2 => 128,
        3 => crate::transaction::MAX_TRANSACTION_POOL_REASON_BYTES as u64,
        _ => 0,
    }
}

#[cfg(test)]
#[test]
fn signing_text_limits_follow_core_contract() {
    assert_eq!(citizensdk_signing_text_limit(0), 2331);
    assert_eq!(citizensdk_signing_text_limit(1), qr_protocol::transport::MAX_MESSAGE_BYTES as u64);
    assert_eq!(citizensdk_signing_text_limit(2), MAX_REQUEST_ID_BYTES as u64);
    assert_eq!(citizensdk_signing_text_limit(3), crate::transaction::MAX_TRANSACTION_POOL_REASON_BYTES as u64);
    assert_eq!(citizensdk_signing_text_limit(99), 0);
    // 两端普通签名与交易执行均消费同一 Core 容量，禁止恢复单码上限。
    let apple = include_str!("../apple/apple.swift");
    let android = include_str!("../android/sdk.cc");
    assert_eq!(apple.matches("requestRequired <= citizensdk_signing_text_limit(1)").count(), 2);
    assert_eq!(android.matches("requestSize > citizensdk_signing_text_limit(1)").count(), 2);
    assert!(apple.contains("reasonRequired <= citizensdk_signing_text_limit(3)"));
    assert!(android.contains("reasonSize > citizensdk_signing_text_limit(3)"));
    assert!(checked_json(serde_json::json!({"text": "x".repeat(2332)})).is_ok());
    assert!(checked_json(serde_json::json!({"text": "x".repeat(MAX_QR_JSON_BYTES)})).is_err());
}
const MAX_REVIEW_PAYLOAD_BYTES: usize = MAX_QR_JSON_BYTES;
const MAX_REQUEST_ID_BYTES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QrErrorCode {
    InvalidFormat,
    InvalidField,
    UnsupportedKind,
    Expired,
    MismatchedRequest,
    MismatchedAccount,
    AlreadyConsumed,
    InvalidSignature,
    CapacityExceeded,
    EntropyUnavailable,
    ClockUnavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QrError {
    code: QrErrorCode,
    message: &'static str,
}

impl QrError {
    pub const fn new(code: QrErrorCode, message: &'static str) -> Self {
        Self { code, message }
    }

    pub const fn code(&self) -> QrErrorCode {
        self.code
    }

    pub const fn message(&self) -> &'static str {
        self.message
    }
}

impl std::fmt::Display for QrError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for QrError {}

pub type QrResult<T> = Result<T, QrError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignRequest {
    /// 原二维码g字段，0表示按账户选择；不能在规范化时清零。
    /// Preserve the original g hint; zero delegates algorithm selection to the account.
    pub algorithm_hint: u8,
    pub request_id: String,
    pub expires_at: u64,
    pub action: u16,
    /// 签名目标账户；算法公钥由签名信封持有。 / Sign the target account; the algorithm public key is held by the signature envelope.
    /// 原 a10/a11 允许签名端选择账户，None 不能伪装成全零账户。 / The original a10/a11 allows the signature to select the account, and None cannot be disguised as an all-zero account.
    pub signer_account_id: Option<AccountId32>,
    pub review_payload: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignResponse {
    pub request_id: String,
    pub expires_at: u64,
    /// 与请求绑定的账户；完整 PQ 公钥由 signature 持有并通过 q 传输。 / The account bound with the request; the complete PQ public key is held by signature and transmitted through q.
    pub signer_account_id: AccountId32,
    pub signature: AccountSignature,
    /// 原换绑响应o/r同时有无，类型上禁止只持有其中一半。 / The original change of binding response o/r is available at the same time, and it is forbidden to hold only half of them in the type.
    pub current_account: Option<(AccountId32, AccountSignature)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountIdCode {
    pub account_id: AccountId32,
}

/// 用户码记录公民 App 用户的 CID 及其身份登记链。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserContactCode {
    pub cid_number: String,
    pub chain_id: String,
    pub genesis_hash: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserTransferCode {
    pub request_id: String,
    pub expires_at: u64,
    pub account_id: AccountId32,
    pub amount: String,
    pub symbol: String,
    pub memo: String,
    pub offbank_cid_number: String,
}

/// 宿主用途不是wire码型；唯一允许集在Core，语言绑定只投影位图。 / The host is not a wire code type; the only thing allowed to be set in Core, and the language binding only projects the bitmap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum QrScanPurpose {
    ColdAccountImport = 1,
    TransferRecipient = 2,
    Contact = 3,
    ExternalSignature = 4,
    SigningRequest = 5,
    GeneralScan = 7,
    AccountTarget = 8,
}

impl QrScanPurpose {
    const fn bit(self) -> u8 {
        1 << (self as u8 - 1)
    }
}

impl TryFrom<u32> for QrScanPurpose {
    type Error = QrError;
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::ColdAccountImport),
            2 => Ok(Self::TransferRecipient),
            3 => Ok(Self::Contact),
            4 => Ok(Self::ExternalSignature),
            5 => Ok(Self::SigningRequest),
            7 => Ok(Self::GeneralScan),
            8 => Ok(Self::AccountTarget),
            _ => Err(QrError::new(QrErrorCode::InvalidField, "二维码用途无效")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QrCode {
    SignRequest(SignRequest),
    SignResponse(SignResponse),
    UserContact(UserContactCode),
    UserTransfer(UserTransferCode),
    AccountId(AccountIdCode),
    PayAccount { genesis: String, cid: String, account: String, subject: &'static str },
}

/// 生产解析只使用 SDK 时钟；测试钟不会进入 FFI 或平台调用合同。 / Production analysis only uses the SDK clock; the test clock will not enter the FFI or platform call contract.
pub fn parse(raw: &str) -> QrResult<QrCode> {
    let now = SystemQrClock.now_epoch_seconds();
    if now == 0 {
        return Err(QrError::new(
            QrErrorCode::ClockUnavailable,
            "系统时钟不可用",
        ));
    }
    parse_at(raw, now)
}

pub(crate) fn parse_at(raw: &str, now_epoch_seconds: u64) -> QrResult<QrCode> {
    if raw.is_empty() || raw.len() > MAX_QR_JSON_BYTES {
        return Err(QrError::new(
            QrErrorCode::CapacityExceeded,
            "二维码完整文本为空或超过传输上限",
        ));
    }
    let value = serde_json::from_str::<StrictValue>(raw)
        .map_err(|_| QrError::new(QrErrorCode::InvalidFormat, "二维码不是规范 JSON"))?
        .0;
    let envelope = object(&value, "二维码 envelope 必须是对象")?;
    if string(envelope, "p")? != QR_V1 {
        return Err(QrError::new(
            QrErrorCode::InvalidField,
            "二维码协议必须是 QR_V1",
        ));
    }
    let kind = unsigned(envelope, "k")?;
    // 固定码型由 QR_V1 注册表定义；端侧用途由 scan_purpose_mask 校验。
    match kind {
        1 => parse_sign_request(envelope, now_epoch_seconds),
        2 => parse_sign_response(envelope, now_epoch_seconds),
        3 => parse_user_contact(envelope),
        4 => parse_user_transfer(envelope, now_epoch_seconds),
        5 => parse_account_id(envelope),
        8 => {
            exact_keys(envelope, &["p", "k", "b"])?;
            let body = object(field(envelope, "b")?, "公民付账户码缺少主体")?;
            exact_keys(body, &["g", "c", "n", "s"])?;
            let cid = string(body, "c")?;
            validate_cid(cid)?;
            let subject = match unsigned(body, "s")? {
                0 => "institution",
                1 => "person",
                _ => return Err(invalid_field("公民付主体类型无效")),
            };
            let genesis = string(body, "g")?;
            let account = string(body, "n")?;
            for text in [genesis, account] {
                if parse_account_text(text)?.to_string() != text {
                    return Err(invalid_field("公民付账户码格式无效"));
                }
            }
            Ok(QrCode::PayAccount {
                genesis: genesis.into(), cid: cid.into(), account: account.into(), subject,
            })
        }
        _ => Err(QrError::new(
            QrErrorCode::UnsupportedKind,
            "CitizenSDK 不处理该二维码类型",
        )),
    }
}

/// 规范长字段输入只在SDK绑定边界使用；真实wire仍只由下列既有编码器产生。 / The standard long field input is only used in the SDK binding boundary; the real wire is still only generated by the following existing encoders.
/// 返回编码事实，不产生签名、会话消费或“已认证”声明。 / Return the coding fact without signing, session consumption or "certified" statement.
pub fn encode_document(input_json: &str) -> QrResult<Value> {
    if input_json.len() > MAX_QR_PROJECTION_BYTES {
        return Err(invalid_field("编码输入超过64KiB"));
    }
    let input = serde_json::from_str::<StrictValue>(input_json)
        .map_err(|_| invalid_field("编码输入不是无重复键JSON"))?
        .0;
    let fields = object(&input, "编码输入必须是对象")?;
    let kind = unsigned(fields, "kind")?;
    let expiry =
        |fields: &Map<String, Value>| -> QrResult<u64> { decimal(string(fields, "expires_at")?) };
    let account = |name| parse_account_text(string(fields, name)?);
    let fixed = |name, length| -> QrResult<Vec<u8>> {
        let bytes = decode_hex(string(fields, name)?, length)?;
        if bytes.len() != length {
            return Err(invalid_field("编码字段字节长度无效"));
        }
        Ok(bytes)
    };
    let code = match kind {
        1 => {
            exact_keys(
                fields,
                &[
                    "kind",
                    "request_id",
                    "request_id_prefix",
                    "expires_at",
                    "action",
                    "signer_account_id",
                    "review_payload",
                ],
            )?;
            let prefix = string(fields, "request_id_prefix")?;
            let request_id = match field(fields, "request_id")? {
                Value::Null => new_request_id(prefix)?,
                Value::String(value) if prefix.is_empty() => value.clone(),
                _ => return Err(invalid_field("请求编号与生成前缀不能形成双重来源")),
            };
            let signer_account_id = match field(fields, "signer_account_id")? {
                Value::Null => None,
                _ => Some(account("signer_account_id")?),
            };
            QrCode::SignRequest(SignRequest {
                algorithm_hint: 0,
            request_id,
                expires_at: expiry(fields)?,
                action: u16::try_from(unsigned(fields, "action")?)
                    .map_err(|_| invalid_field("动作超出u16"))?,
                signer_account_id,
                review_payload: decode_hex(
                    string(fields, "review_payload")?,
                    MAX_REVIEW_PAYLOAD_BYTES,
                )?,
            })
        }
        2 => {
            exact_keys(
                fields,
                &[
                    "kind",
                    "request_id",
                    "expires_at",
                    "signer_account_id",
                    "signature",
                    "current_account_id",
                    "current_account_signature",
                ],
            )?;
            let current_account = match (
                field(fields, "current_account_id")?,
                field(fields, "current_account_signature")?,
            ) {
                (Value::Null, Value::Null) => None,
                (Value::String(_), Value::String(_)) => Some((
                    account("current_account_id")?,
                    AccountSignature::from_bytes(
                        fixed("current_account_signature", 64)?
                            .try_into()
                            .map_err(|_| invalid_field("签名长度无效"))?,
                    ),
                )),
                _ => return Err(invalid_field("当前账户及签名必须同时有无")),
            };
            QrCode::SignResponse(SignResponse {
                request_id: string(fields, "request_id")?.to_owned(),
                expires_at: expiry(fields)?,
                signer_account_id: account("signer_account_id")?,
                signature: AccountSignature::from_wire(&decode_hex(
                    string(fields, "signature")?,
                    5261,
                )?)
                .map_err(|_| invalid_field("signature envelope"))?,
                current_account,
            })
        }
        3 => {
            exact_keys(fields, &["kind", "cid_number", "chain_id", "genesis_hash"])?;
            QrCode::UserContact(UserContactCode {
                cid_number: string(fields, "cid_number")?.to_owned(),
                chain_id: string(fields, "chain_id")?.to_owned(),
                genesis_hash: string(fields, "genesis_hash")?.to_owned(),
            })
        }
        4 => {
            exact_keys(
                fields,
                &[
                    "kind",
                    "request_id",
                    "expires_at",
                    "account_id",
                    "amount",
                    "symbol",
                    "memo",
                    "offbank_cid_number",
                ],
            )?;
            QrCode::UserTransfer(UserTransferCode {
                request_id: string(fields, "request_id")?.to_owned(),
                expires_at: expiry(fields)?,
                account_id: account("account_id")?,
                amount: string(fields, "amount")?.to_owned(),
                symbol: string(fields, "symbol")?.to_owned(),
                memo: string(fields, "memo")?.to_owned(),
                offbank_cid_number: string(fields, "offbank_cid_number")?.to_owned(),
            })
        }
        // k5已有唯一公开入口encodeAccountId，不另加同义编码路径。 / K5 already has a unique public entrance encodeAccountId, without adding a synonymous coding path.
        _ => {
            return Err(QrError::new(
                QrErrorCode::UnsupportedKind,
                "该输入种类没有文档编码入口",
            ))
        }
    };
    code.normalized()
}

fn decimal(text: &str) -> QrResult<u64> {
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid_field("整数必须是规范十进制字符串"));
    }
    text.parse().map_err(|_| invalid_field("整数超出u64"))
}

fn decode_hex(text: &str, maximum: usize) -> QrResult<Vec<u8>> {
    let raw = text
        .strip_prefix("0x")
        .ok_or_else(|| invalid_field("字节必须有小写0x前缀"))?;
    if raw.len() % 2 != 0
        || raw.len() / 2 > maximum
        || !raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid_field("字节长度或小写十六进制编码无效"));
    }
    raw.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
            Ok((digit(pair[0]) << 4) | digit(pair[1]))
        })
        .collect()
}

/// 请求ID熵源由二维码模块唯一维护；前缀不可截断随机部分。 / The request ID entropy source is maintained by the QR code module; the prefix cannot be truncated from the random part.
pub(crate) fn new_request_id(prefix: &str) -> QrResult<String> {
    if prefix.len() > MAX_REQUEST_ID_BYTES - 22
        || !prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(invalid_field("请求编号前缀无效"));
    }
    let mut entropy = [0u8; 16];
    getrandom::fill(&mut entropy)
        .map_err(|_| QrError::new(QrErrorCode::EntropyUnavailable, "无法生成请求编号"))?;
    Ok(format!("{prefix}{}", URL_SAFE_NO_PAD.encode(entropy)))
}

/// 严格核对登记局占号和换绑授权，签名载荷沿用二维码原始字节。
pub fn prepare_account_authorization(action: u32, payload: &[u8], account_id: &str) -> Value {
    fn rejected(reason: u8) -> Value {
        serde_json::json!({"reason": reason, "genesis_hash": null, "cid_number": null,
            "slot": null, "wallet_accounts": null, "new_account_id": null,
            "expires_at": null, "materialized_payload": null})
    }

    type Account = [u8; 32];
    struct Authorization {
        genesis: Account,
        cid: String,
        slot: Option<u8>,
        accounts: [Option<Account>; 3],
        target: Option<Account>,
        expiry: u64,
    }

    fn take<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
        let (value, remaining) = input.split_at_checked(N)?;
        *input = remaining;
        value.try_into().ok()
    }

    fn parse(action: u32, mut input: &[u8]) -> Option<Authorization> {
        if input.len() > MAX_REVIEW_PAYLOAD_BYTES {
            return None;
        }
        let genesis = take::<32>(&mut input)?;
        let [length] = take(&mut input)?;
        if length == 0 || length & 3 != 0 || length >> 2 > 32 {
            return None;
        }
        let (cid, remaining) = input.split_at_checked(usize::from(length >> 2))?;
        if !cid.iter().all(|byte| (0x21..=0x7e).contains(byte)) {
            return None;
        }
        input = remaining;
        let cid = std::str::from_utf8(cid).ok()?.to_owned();
        let mut accounts = [None; 3];
        let (slot, target) = match action {
            10 => {
                for account in &mut accounts {
                    *account = Some(take(&mut input)?);
                }
                if take::<1>(&mut input)? != [0] {
                    return None; // 登记局占号的 add_backups 必须为 false。
                }
                (None, None)
            }
            11 => {
                let [slot] = take(&mut input)?;
                let previous = take::<32>(&mut input)?;
                let target = take::<32>(&mut input)?;
                for account in &mut accounts {
                    *account = match take::<1>(&mut input)? {
                        [0] => None,
                        [1] => Some(take(&mut input)?),
                        _ => return None,
                    };
                }
                if accounts.get(usize::from(slot))? != &Some(previous) {
                    return None;
                }
                (Some(slot), Some(target))
            }
            _ => return None,
        };
        let expiry = u64::from_le_bytes(take(&mut input)?);
        if !input.is_empty() || expiry == 0 || accounts[0].is_none()
            || accounts[1].is_some() != accounts[2].is_some()
            || accounts.iter().enumerate().any(|(index, value)| {
                value.is_some_and(|account| account == [0; 32] || accounts[..index].contains(value))
            })
            || target.is_some_and(|account| account == [0; 32])
        {
            return None;
        }
        Some(Authorization { genesis, cid, slot, accounts, target, expiry })
    }

    let Some(auth) = parse(action, payload) else {
        return rejected(1);
    };
    let Ok(account) = account_id.parse::<AccountId32>() else {
        return rejected(2);
    };
    if auth.target.is_some_and(|target| auth.accounts.contains(&Some(target))) {
        return rejected(3);
    }
    let account = account.into_bytes();
    if !auth.target.map_or_else(|| auth.accounts.contains(&Some(account)), |target| target == account) {
        return rejected(2);
    }
    serde_json::json!({"reason": 0, "genesis_hash": hex(&auth.genesis), "cid_number": auth.cid,
        "slot": auth.slot, "wallet_accounts": auth.accounts.map(|value| value.map(|account| hex(&account))),
        "new_account_id": auth.target.map(|account| hex(&account)), "expires_at": auth.expiry.to_string(),
        "materialized_payload": hex(payload)})
}
impl QrCode {
    pub const fn scan_purpose_mask(&self) -> u8 {
        use QrScanPurpose::*;
        match self {
            Self::SignRequest(_) => SigningRequest.bit() | GeneralScan.bit(),
            Self::SignResponse(_) => ExternalSignature.bit(),
            Self::UserContact(_) => Contact.bit() | GeneralScan.bit(),
            Self::PayAccount { .. } => GeneralScan.bit(),
            Self::UserTransfer(_) => TransferRecipient.bit() | GeneralScan.bit(),
            Self::AccountId(_) => {
                ColdAccountImport.bit()
                    | TransferRecipient.bit()
                    | GeneralScan.bit()
                    | AccountTarget.bit()
            }
        }
    }

    pub const fn permits(&self, purpose: QrScanPurpose) -> bool {
        self.scan_purpose_mask() & purpose.bit() != 0
    }

    /// 五端唯一公开投影。协议短键、base64 和签名账户转换只在此处处理。 / The only public projection at the five ends. Protocol short keys, base64 and signature account conversion are only processed here.
    pub fn normalized(&self) -> QrResult<Value> {
        let mut value = match self {
            Self::SignRequest(v) => serde_json::json!({
                "kind": 1, "canonical_text": v.encode()?, "request_id": v.request_id,
                "expires_at": v.expires_at, "action": v.action, "algorithm_hint": v.algorithm_hint,
                "signer_account_id": v.signer_account_id.map(|account| account.to_string()),
                "review_payload": hex(&v.review_payload),
            }),
            Self::SignResponse(v) => serde_json::json!({
                "kind": 2, "canonical_text": v.encode()?, "request_id": v.request_id,
                "expires_at": v.expires_at,
                "signer_account_id": v.signer_account_id.to_string(),
                "signature": hex(&v.signature.to_wire()),
                "current_account_id": v.current_account.as_ref().map(|(account, _)| account.to_string()),
                "current_account_signature": v.current_account.as_ref().map(|(_, signature)| hex(signature.as_bytes())),
            }),
            Self::AccountId(v) => serde_json::json!({
                "kind": 5, "canonical_text": v.encode()?, "account_id": v.account_id.to_string(),
            }),
            Self::UserContact(v) => serde_json::json!({
                "kind": 3, "canonical_text": v.encode()?, "cid_number": v.cid_number,
                "chain_id": v.chain_id, "genesis_hash": v.genesis_hash,
            }),
            Self::PayAccount { genesis, cid, account, subject } => serde_json::json!({
                "kind": 8, "genesis_hash": genesis, "cid_number": cid,
                "account_id": account, "recipient_kind": subject,
                "canonical_text": serde_json::json!({"p": QR_V1, "k": 8,
                    "b": {"g": genesis, "c": cid, "n": account, "s": u8::from(*subject == "person")}}).to_string(),
            }),
            Self::UserTransfer(v) => serde_json::json!({
                "kind": 4, "canonical_text": v.encode()?, "request_id": v.request_id,
                "expires_at": v.expires_at, "account_id": v.account_id.to_string(),
                "amount": v.amount, "symbol": v.symbol, "memo": v.memo,
                "offbank_cid_number": v.offbank_cid_number,
            }),
        };
        // 显式对象保证平台不必处理多种返回形状。 / The explicit object ensures that the platform does not have to handle multiple return shapes.
        if !value.is_object() {
            return Err(invalid_field("二维码公开投影不是对象"));
        }
        value["scan_purpose_mask"] = Value::from(self.scan_purpose_mask());
        Ok(std::mem::take(&mut value))
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(2 + bytes.len() * 2);
    text.push_str("0x");
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn institution_approval_domain(action: u16) -> Option<&'static [u8]> {
    use qr_protocol::sign::*;
    match action {
        QR_ACTION_INSTITUTION_CONFIGURATION_APPROVAL => Some(INSTITUTION_CONFIGURATION_DOMAIN),
        QR_ACTION_INSTITUTION_APPOINTMENT_APPROVAL => Some(INSTITUTION_APPOINTMENT_DOMAIN),
        QR_ACTION_PRESIDENTIAL_CONFIGURATION_APPROVAL => Some(PRESIDENTIAL_CONFIGURATION_DOMAIN),
        QR_ACTION_FEDERAL_REGISTRY_APPROVAL => Some(FEDERAL_REGISTRY_APPOINTMENT_DOMAIN),
        QR_ACTION_CITY_REGISTRY_APPROVAL => Some(CITY_REGISTRY_APPOINTMENT_DOMAIN),
        QR_ACTION_SYSTEM_APPOINTMENT_APPROVAL => Some(SYSTEM_APPOINTMENT_DOMAIN),
        QR_ACTION_GRANDPA_KEY_APPROVAL => Some(GRANDPA_KEY_APPROVAL_DOMAIN),
        QR_ACTION_SELF_REGISTRATION_APPROVAL => Some(SELF_REGISTRATION_APPROVAL_DOMAIN),
        _ => None,
    }
}

impl SignRequest {
    fn offbank_login_message(&self) -> QrResult<Option<Vec<u8>>> {
        if self.action != qr_protocol::sign::QR_ACTION_LOGIN || !self.review_payload.starts_with(b"offbank/") {
            return Ok(None);
        }
        let system = std::str::from_utf8(&self.review_payload).map_err(|_| invalid_field("银行对象无效"))?;
        let wallet = hex(self.require_signer()?.as_bytes());
        qr_protocol::sign::offbank_login_message(&self.request_id, system,
            self.expires_at.checked_mul(1000).ok_or_else(||invalid_field("登录期限越界"))?, &wallet)
            .map(Some).ok_or_else(||invalid_field("银行登录请求无效"))
    }

    /// 读取明确签名账户；普通链签名不能对匿名模板猜默认账户。 / Read the explicit signature account; the ordinary chain signature cannot guess the default account for the anonymous template.
    pub fn require_signer(&self) -> QrResult<AccountId32> {
        self.signer_account_id
            .ok_or_else(|| invalid_field("请求尚未指定签名账户"))
    }
    /// 仅供 SDK Rust 审阅/验签管线使用，不是公开语言绑定的拆分签名入口。 / It is only for SDK Rust review/signature verification pipeline, and it is not a split signature entrance for open language binding.
    #[doc(hidden)]
    pub fn signing_message(&self) -> QrResult<Vec<u8>> {
        if let Some(message) = self.offbank_login_message()? { return Ok(message); }
        if crate::sign::is_mandate(self.action) {
            let signer = self.require_signer()?;
            let scope = crate::sign::mandate_scope(self.action, &self.review_payload)
                .map_err(invalid_field)?;
            let now = crate::sign::mandate_clock().map_err(invalid_field)?;
            if signer.as_bytes() != &scope.signer || self.expires_at <= now / 1000
                || self.expires_at > scope.deadline / 1000 || scope.deadline <= now
                || scope.deadline - now > qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS * 1000
            {
                return Err(invalid_field("授权账户或期限错误"));
            }
            return Ok(qr_protocol::sign::signing_message(scope.tag, &self.review_payload).to_vec());
        }
        if let Some(domain) = institution_approval_domain(self.action) {
            self.require_signer()?;
            let transform = crate::sign::SigningTransform::Blake2Domain(
                domain.to_vec(),
            );
            return crate::sign::apply_signing_transform(&self.review_payload, &transform)
                .map_err(|_| invalid_field("机构配置签署载荷无效"));
        }
        signing_bytes(self.require_signer()?.as_bytes(), &self.review_payload)
    }

    pub fn encode(&self) -> QrResult<String> {
        validate_request_id(&self.request_id)?;
        validate_expiry_value(self.expires_at)?;
        if self.algorithm_hint > 2 { return Err(invalid_field("签名算法只允许0、1或2")); }
        if self.signer_account_id.is_none() && !matches!(self.action, 10 | 11) {
            return Err(invalid_field("该签名动作不允许空签名账户"));
        }
        if self.review_payload.is_empty() {
            return Err(invalid_field("签名请求的期限和审阅载荷不能为空"));
        }
        if self.review_payload.len() > MAX_REVIEW_PAYLOAD_BYTES {
            return Err(QrError::new(
                QrErrorCode::CapacityExceeded,
                "审阅载荷超过单码安全上限",
            ));
        }
        checked_request_json(serde_json::json!({
            "p": QR_V1,
            "k": 1,
            "i": self.request_id,
            "e": self.expires_at,
            "b": {
                "a": self.action,
                "g": self.algorithm_hint,
                "u": self.signer_account_id.map_or_else(String::new, |account| URL_SAFE_NO_PAD.encode(account.as_bytes())),
                "d": URL_SAFE_NO_PAD.encode(&self.review_payload),
            }
        }))
    }
}

impl SignResponse {
    pub fn encode(&self) -> QrResult<String> {
        validate_request_id(&self.request_id)?;
        validate_expiry_value(self.expires_at)?;
        let mut body = serde_json::json!({
            "u": URL_SAFE_NO_PAD.encode(self.signer_account_id.as_bytes()),
            "s": URL_SAFE_NO_PAD.encode(self.signature.as_bytes()),
        });
        if let Some(public) = self.signature.public_key() {
            body["q"] = Value::from(URL_SAFE_NO_PAD.encode(public.0));
        }
        if let Some((account, signature)) = &self.current_account {
            body["o"] = Value::from(URL_SAFE_NO_PAD.encode(account.as_bytes()));
            body["r"] = Value::from(URL_SAFE_NO_PAD.encode(signature.as_bytes()));
        }
        checked_json(serde_json::json!({
            "p": QR_V1,
            "k": 2,
            "i": self.request_id,
            "e": self.expires_at,
            "b": body,
        }))
    }
}

impl AccountIdCode {
    pub fn encode(&self) -> QrResult<String> {
        checked_json(serde_json::json!({
            "p": QR_V1,
            "k": 5,
            "b": {"n": self.account_id.to_string()}
        }))
    }
}

impl UserContactCode {
    pub fn encode(&self) -> QrResult<String> {
        self.validate()?;
        checked_json(serde_json::json!({"p": QR_V1, "k": 3,
            "b": {"c": self.cid_number, "chain_id": self.chain_id, "genesis_hash": self.genesis_hash}}))
    }

    fn validate(&self) -> QrResult<()> {
        validate_cid(&self.cid_number)?;
        if self.chain_id.is_empty() || self.chain_id.len() > 128
            || !self.chain_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(invalid_field("链 ID 格式无效"));
        }
        if self.genesis_hash.len() != 66
            || !self.genesis_hash.starts_with("0x")
            || !self.genesis_hash.as_bytes()[2..].iter().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
        {
            return Err(invalid_field("创世哈希格式无效"));
        }
        Ok(())
    }
}

impl UserTransferCode {
    pub fn encode(&self) -> QrResult<String> {
        validate_business_id(&self.request_id)?;
        validate_expiry_value(self.expires_at)?;
        validate_cid(&self.offbank_cid_number)?;
        if self.amount.is_empty() || self.symbol.is_empty() {
            return Err(invalid_field("收款金额和币种不能为空"));
        }
        checked_json(
            serde_json::json!({"p": QR_V1, "k": 4, "i": self.request_id, "e": self.expires_at,
            "b": {"n": self.account_id.to_string(), "v": self.amount, "t": self.symbol,
                "m": self.memo, "l": self.offbank_cid_number}}),
        )
    }
}

/// 原生交易统一签署绑定明确账户的 V5 摘要。 / The V5 summary of the original transaction is unified to bind the clear account.
pub(crate) fn signing_bytes(account: &[u8; 32], review_payload: &[u8]) -> QrResult<Vec<u8>> {
    if review_payload.len() > MAX_REVIEW_PAYLOAD_BYTES {
        return Err(invalid_field("review_payload 长度无效"));
    }
    if review_payload.is_empty() {
        return Err(invalid_field("review_payload 不能为空"));
    }
    Ok(::runtime::extrinsic::review_message(account, review_payload).to_vec())
}

fn parse_sign_request(envelope: &Map<String, Value>, now: u64) -> QrResult<QrCode> {
    exact_keys(envelope, &["p", "k", "i", "e", "b"])?;
    let request_id = string(envelope, "i")?.to_owned();
    validate_request_id(&request_id)?;
    let expires_at = unsigned(envelope, "e")?;
    validate_signing_expiry(expires_at, now)?;
    let body = object(field(envelope, "b")?, "签名请求 body 必须是对象")?;
    exact_keys(body, &["a", "g", "u", "d"])?;
    let action =
        u16::try_from(unsigned(body, "a")?).map_err(|_| invalid_field("签名动作超出 u16"))?;
    if ![0, 1, 2].contains(&unsigned(body, "g")?) {
        return Err(invalid_field("签名算法只允许 0、sr25519 或 ML-DSA-65"));
    }
    let signer_text = string(body, "u")?;
    let signer_account_id = if signer_text.is_empty() && matches!(action, 10 | 11) {
        None
    } else {
        Some(AccountId32::from_bytes(decode_fixed::<32>(
            signer_text,
            "signer_account_id 长度或编码无效",
        )?))
    };
    let review_payload = decode(string(body, "d")?, MAX_REVIEW_PAYLOAD_BYTES)?;
    if review_payload.is_empty() {
        return Err(invalid_field("review_payload 不能为空"));
    }
    Ok(QrCode::SignRequest(SignRequest {
        algorithm_hint: unsigned(body, "g")? as u8,
            request_id,
        expires_at,
        action,
        signer_account_id,
        review_payload,
    }))
}

fn parse_sign_response(envelope: &Map<String, Value>, now: u64) -> QrResult<QrCode> {
    exact_keys(envelope, &["p", "k", "i", "e", "b"])?;
    let request_id = string(envelope, "i")?.to_owned();
    validate_request_id(&request_id)?;
    let expires_at = unsigned(envelope, "e")?;
    validate_signing_expiry(expires_at, now)?;
    let body = object(field(envelope, "b")?, "签名响应 body 必须是对象")?;
    let has_pq = body.contains_key("q");
    let mut keys = vec!["u", "s"];
    if has_pq {
        keys.push("q");
    }
    if body.contains_key("o") || body.contains_key("r") {
        keys.extend(["o", "r"]);
    }
    exact_keys(body, &keys)?;
    let current_account = if body.contains_key("o") {
        Some((
            AccountId32::from_bytes(decode_fixed::<32>(string(body, "o")?, "current account")?),
            AccountSignature::from_bytes(decode_fixed::<64>(
                string(body, "r")?,
                "current signature",
            )?),
        ))
    } else {
        None
    };
    let signature = if has_pq {
        AccountSignature::pq(
            ::runtime::mldsa::PublicKey(decode_fixed::<1952>(string(body, "q")?, "PQ public key")?),
            ::runtime::mldsa::Signature(decode_fixed::<3309>(string(body, "s")?, "PQ signature")?),
        )
    } else {
        AccountSignature::from_bytes(decode_fixed::<64>(string(body, "s")?, "signature")?)
    };
    Ok(QrCode::SignResponse(SignResponse {
        current_account,
        request_id,
        expires_at,
        signer_account_id: AccountId32::from_bytes(decode_fixed::<32>(
            string(body, "u")?,
            "account",
        )?),
        signature,
    }))
}

fn parse_user_contact(envelope: &Map<String, Value>) -> QrResult<QrCode> {
    exact_keys(envelope, &["p", "k", "b"])?;
    let body = object(field(envelope, "b")?, "用户码body必须是对象")?;
    exact_keys(body, &["c", "chain_id", "genesis_hash"])?;
    let code = UserContactCode {
        cid_number: string(body, "c")?.to_owned(),
        chain_id: string(body, "chain_id")?.to_owned(),
        genesis_hash: string(body, "genesis_hash")?.to_owned(),
    };
    code.validate()?;
    Ok(QrCode::UserContact(code))
}

fn parse_business_expiry(envelope: &Map<String, Value>, now: u64) -> QrResult<(String, u64)> {
    exact_keys(envelope, &["p", "k", "i", "e", "b"])?;
    let request_id = string(envelope, "i")?.to_owned();
    validate_business_id(&request_id)?;
    let expires_at = unsigned(envelope, "e")?;
    validate_expiry(expires_at, now)?;
    Ok((request_id, expires_at))
}

fn parse_user_transfer(envelope: &Map<String, Value>, now: u64) -> QrResult<QrCode> {
    let (request_id, expires_at) = parse_business_expiry(envelope, now)?;
    let body = object(field(envelope, "b")?, "收款码body必须是对象")?;
    exact_keys(body, &["n", "v", "t", "m", "l"])?;
    let offbank_cid_number = string(body, "l")?.to_owned();
    validate_cid(&offbank_cid_number)?;
    let amount = string(body, "v")?.to_owned();
    let symbol = string(body, "t")?.to_owned();
    if amount.is_empty() || symbol.is_empty() {
        return Err(invalid_field("收款金额和币种不能为空"));
    }
    Ok(QrCode::UserTransfer(UserTransferCode {
        request_id,
        expires_at,
        amount,
        symbol,
        offbank_cid_number,
        account_id: parse_account_text(string(body, "n")?)?,
        memo: string(body, "m")?.to_owned(),
    }))
}

fn validate_cid(value: &str) -> QrResult<()> {
    if value.is_empty()
        || value.len() > 32
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(invalid_field("CID必须是1至32位ASCII字母数字或连字符"));
    }
    Ok(())
}

fn validate_business_id(value: &str) -> QrResult<()> {
    if value.is_empty() || value.len() > MAX_QR_TEXT_BYTES {
        return Err(invalid_field("临时码标识不能为空或超长"));
    }
    Ok(())
}

fn parse_account_id(envelope: &Map<String, Value>) -> QrResult<QrCode> {
    exact_keys(envelope, &["p", "k", "b"])?;
    let body = object(field(envelope, "b")?, "账户码 body 必须是对象")?;
    exact_keys(body, &["n"])?;
    Ok(QrCode::AccountId(AccountIdCode {
        account_id: parse_account_text(string(body, "n")?)?,
    }))
}

/// serde_json 的默认 Value 会覆盖重复对象键；QR_V1 在覆盖发生前失败关闭。 / The default Value of serde_json will overwrite the duplicate object key; QR_V1 fails to close before the overlay occurs.
struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(StrictValueVisitor)
    }
}

struct StrictValueVisitor;

impl<'de> Visitor<'de> for StrictValueVisitor {
    type Value = StrictValue;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("无重复对象键的 JSON 值")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Bool(value)))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Number(value.into())))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Number(value.into())))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        serde_json::Number::from_f64(value)
            .map(Value::Number)
            .map(StrictValue)
            .ok_or_else(|| E::custom("JSON 浮点数无效"))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::String(value.to_owned())))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::String(value)))
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Null))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Null))
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element::<StrictValue>()? {
            values.push(value.0);
        }
        Ok(StrictValue(Value::Array(values)))
    }

    fn visit_map<A>(self, mut entries: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut values = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(de::Error::custom("JSON 对象含重复键"));
            }
            values.insert(key, entries.next_value::<StrictValue>()?.0);
        }
        Ok(StrictValue(Value::Object(values)))
    }
}

fn validate_request_id(request_id: &str) -> QrResult<()> {
    if request_id.len() < 16
        || request_id.len() > MAX_REQUEST_ID_BYTES
        || !request_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(invalid_field("request_id 格式无效"));
    }
    Ok(())
}

fn validate_expiry(expires_at: u64, now: u64) -> QrResult<()> {
    validate_expiry_value(expires_at)?;
    if expires_at <= now {
        return Err(QrError::new(QrErrorCode::Expired, "二维码已经过期"));
    }
    Ok(())
}

fn validate_signing_expiry(expires_at: u64, now: u64) -> QrResult<()> {
    validate_expiry(expires_at, now)?;
    if expires_at - now > qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS {
        return Err(invalid_field("二维码签名期限超出协议允许范围"));
    }
    Ok(())
}

fn validate_expiry_value(expires_at: u64) -> QrResult<()> {
    // 五端 JSON 整数共同的精确正 Unix 秒域，不能让平台分别截断或转 Double。 / The exact positive Unix second domain common to the five-terminal JSON integers cannot allow the platform to be truncated or transferred to Double separately.
    if expires_at == 0 || expires_at > i64::MAX as u64 {
        return Err(invalid_field("二维码过期时间必须位于 1..i64::MAX"));
    }
    Ok(())
}

fn checked_json(value: Value) -> QrResult<String> {
    let encoded = serde_json::to_string(&value)
        .map_err(|_| QrError::new(QrErrorCode::InvalidFormat, "二维码编码失败"))?;
    if encoded.len() > MAX_QR_JSON_BYTES {
        return Err(QrError::new(
            QrErrorCode::CapacityExceeded,
            "二维码完整文本超过传输上限",
        ));
    }
    Ok(encoded)
}

fn exact_keys(object: &Map<String, Value>, expected: &[&str]) -> QrResult<()> {
    let actual = object.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(invalid_field("二维码字段集合不符合 QR_V1"));
    }
    Ok(())
}

fn decode(value: &str, max: usize) -> QrResult<Vec<u8>> {
    if value.contains('=') {
        return Err(invalid_field("base64url 不允许填充"));
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| invalid_field("base64url 编码无效"))?;
    if bytes.len() > max || URL_SAFE_NO_PAD.encode(&bytes) != value {
        return Err(invalid_field("base64url 不是规范编码或超过长度"));
    }
    Ok(bytes)
}

fn decode_fixed<const N: usize>(value: &str, message: &'static str) -> QrResult<[u8; N]> {
    let bytes = decode(value, N)?;
    bytes
        .try_into()
        .map_err(|_| QrError::new(QrErrorCode::InvalidField, message))
}

fn parse_account_text(value: &str) -> QrResult<AccountId32> {
    value.parse().map_err(|_| invalid_field("账户标识格式无效"))
}

fn object<'a>(value: &'a Value, message: &'static str) -> QrResult<&'a Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| QrError::new(QrErrorCode::InvalidField, message))
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> QrResult<&'a Value> {
    object
        .get(key)
        .ok_or_else(|| invalid_field("二维码缺少必填字段"))
}

fn string<'a>(object: &'a Map<String, Value>, key: &str) -> QrResult<&'a str> {
    field(object, key)?
        .as_str()
        .ok_or_else(|| invalid_field("二维码字段必须是字符串"))
}

fn unsigned(object: &Map<String, Value>, key: &str) -> QrResult<u64> {
    field(object, key)?
        .as_u64()
        .ok_or_else(|| invalid_field("二维码字段必须是非负整数"))
}

const fn invalid_field(message: &'static str) -> QrError {
    QrError::new(QrErrorCode::InvalidField, message)
}

#[cfg(test)]
mod tests {
    //! 验证QR_V1严格编解码、原始字段及账户授权和码型边界。 / Verify QR_V1 strict coding and decoding, original fields and account authorization and code type boundaries.

    use crate::sign::AccountSignature;
    use super::*;
    // 只有纯协议测试可注入时间；生产入口始终读取 SDK 时钟。 / Only pure protocol tests can inject time; the production entrance always reads the SDK clock.


    // 原App解析器移除后的协议回归仍运行真实SDK解析器，不能用页面fake代替。 / Protocol regression testing after the removal of the original App parser still runs the real SDK parser and cannot be replaced by page fake.
    #[test]
    fn original_app_router_rejection_vectors_remain_closed_in_core() {
        let account = hex(&[7; 32]);
        let contact = serde_json::json!({"p":"QR_V1","k":3,"b":{"c":"CID-7","chain_id":"citizenchain-cn","genesis_hash":hex(&[7; 32])}});
        assert!(parse_at(&contact.to_string(), 99).is_ok());
        for bad in [
            serde_json::json!("5"),
            serde_json::json!(" 5"),
            serde_json::json!("+5"),
            serde_json::json!("0x5"),
            serde_json::json!(5.0),
            serde_json::json!(true),
        ] {
            let mut value = contact.clone();
            value["k"] = bad;
            assert!(parse_at(&value.to_string(), 99).is_err());
        }
        for extra in ["display_name", "x", "cc58_address"] {
            let mut value = contact.clone();
            value["b"][extra] = "not-authoritative".into();
            assert!(parse_at(&value.to_string(), 99).is_err());
        }
        for field in ["chain_id", "genesis_hash"] {
            let mut value = contact.clone();
            value["b"].as_object_mut().unwrap().remove(field);
            assert!(parse_at(&value.to_string(), 99).is_err());
            value["b"][field] = " ".into();
            assert!(parse_at(&value.to_string(), 99).is_err());
        }
        for cid in ["\u{200b}CID-7", "\u{200b}\u{200b}"] {
            let mut value = contact.clone();
            value["b"]["c"] = cid.into();
            assert!(parse_at(&value.to_string(), 99).is_err());
        }
        for bad in [
            account.to_uppercase(),
            account[2..].to_owned(),
            "0x8eaf".into(),
        ] {
            let value = serde_json::json!({"p":"QR_V1","k":5,"b":{"n":bad}});
            assert!(parse_at(&value.to_string(), 99).is_err());
        }
        let request = serde_json::json!({"p":"QR_V1","k":1,"i":"request-identifier","e":100,
                "b":{"a":1024,"g":1,"u":URL_SAFE_NO_PAD.encode([7;32]),"d":"AQID"}});
        assert!(parse_at(&request.to_string(), 99).is_ok());
        for bad in ["++++", "AA==", "A/A"] {
            let mut value = request.clone();
            value["b"]["u"] = bad.into();
            assert!(parse_at(&value.to_string(), 99).is_err());
        }
        let mut extra = request;
        extra["b"]["display"] = "fake-ui".into();
        assert!(parse_at(&extra.to_string(), 99).is_err());
        let incomplete = serde_json::json!({"p":"QR_V1","k":2,"i":"request-identifier","e":100,
                "b":{"u":URL_SAFE_NO_PAD.encode([7;32]),"s":URL_SAFE_NO_PAD.encode([0;64]),"o":URL_SAFE_NO_PAD.encode([8;32])}});
        assert!(parse_at(&incomplete.to_string(), 99).is_err());
        for raw in [
            "",
            "hello world",
            "gmb://account/removed",
            "5GrwvaEF5zXb26Fz9rcQpDWS57CtERHpNehXCPcNoHGKutQY",
            r#"{"p":"UNKNOWN_PROTO","foo":"bar"}"#,
        ] {
            assert!(parse_at(raw, 99).is_err());
        }
    }

    #[test]
    fn document_encoding_preserves_original_fields_and_explicit_deadline() {
        let contact =
            serde_json::json!({"kind": 3, "cid_number": "CID-7", "chain_id": "citizenchain-cn", "genesis_hash": hex(&[7; 32])});
        let document = encode_document(&contact.to_string()).unwrap();
        let raw: Value = serde_json::from_str(document["canonical_text"].as_str().unwrap()).unwrap();
        assert_eq!(
            raw,
            serde_json::json!({"p":"QR_V1","k":3,"b":{"c":"CID-7","chain_id":"citizenchain-cn","genesis_hash":hex(&[7;32])}})
        );
        let request = serde_json::json!({"kind":1,"request_id":null,"request_id_prefix":"data-key-",
                "expires_at":"100","action":10,"signer_account_id":null,"review_payload":"0x0102"});
        let document = encode_document(&request.to_string()).unwrap();
        assert_eq!(document["expires_at"], 100);
        assert!(document["request_id"]
            .as_str()
            .unwrap()
            .starts_with("data-key-"));
        assert!(document["signer_account_id"].is_null());
        let parsed = parse_at(document["canonical_text"].as_str().unwrap(), 99).unwrap();
        let QrCode::SignRequest(parsed) = parsed else {
            panic!("request kind")
        };
        assert!(parsed.require_signer().is_err());
        assert_eq!(parsed.signer_account_id, None);
        let mut invalid = request.clone();
        invalid["action"] = 12.into();
        assert!(encode_document(&invalid.to_string()).is_err());
        invalid = request.clone();
        invalid["title"] = "not-ui".into();
        assert!(encode_document(&invalid.to_string()).is_err());
        invalid = request;
        invalid["request_id"] = "0123456789abcdef".into();
        assert!(encode_document(&invalid.to_string()).is_err());
        assert!(encode_document(r#"{"kind":3,"kind":3,"cid_number":"C","chain_id":"citizenchain-cn","genesis_hash":"bad"}"#).is_err());
        assert!(
            encode_document(&serde_json::json!({"kind":5,"account_id":hex(&[7;32])}).to_string())
                .is_err()
        );
    }

    #[test]
    fn rebind_response_round_trips_paired_current_account_proof() {
        let response = SignResponse {
            request_id: "0123456789abcdef".into(),
            expires_at: 100,
            signer_account_id: AccountId32::from_bytes([7; 32]),
            signature: AccountSignature::from_bytes([8; 64]),
            current_account: Some((
                AccountId32::from_bytes([9; 32]),
                AccountSignature::from_bytes([10; 64]),
            )),
        };
        let encoded = response.encode().unwrap();
        assert_eq!(
            parse_at(&encoded, 99).unwrap(),
            QrCode::SignResponse(response.clone())
        );
        let value = QrCode::SignResponse(response).normalized().unwrap();
        assert_eq!(value["current_account_id"], hex(&[9; 32]));
        let mut invalid: Value = serde_json::from_str(&encoded).unwrap();
        invalid["b"].as_object_mut().unwrap().remove("r");
        assert!(parse_at(&invalid.to_string(), 99).is_err());
        let input = serde_json::json!({"kind":2,"request_id":"0123456789abcdef","expires_at":"100",
                "signer_account_id":hex(&[7;32]),"signature":hex(&[8;64]),
                "current_account_id":hex(&[9;32]),"current_account_signature":hex(&[10;64])});
        assert_eq!(encode_document(&input.to_string()).unwrap(), value);
    }

    #[test]
    fn authorization_preparation_verifies_accounts_without_rewriting_signed_bytes() {
        let prefix = [vec![1; 32], vec![12, b'C', b'I', b'D']].concat();
        let expiry = 100_u64.to_le_bytes();
        let accounts = [[7; 32], [8; 32], [9; 32]];
        let occupy = [prefix.as_slice(), &accounts.concat(), &[0], &expiry].concat();
        for account in accounts {
            let result = prepare_account_authorization(10, &occupy, &hex(&account));
            assert_eq!(result["reason"], 0);
            assert_eq!(result["cid_number"], "CID");
            assert_eq!(result["expires_at"], "100");
            assert_eq!(result["wallet_accounts"][1], hex(&[8; 32]));
            assert_eq!(result["materialized_payload"], hex(&occupy));
        }
        assert_eq!(prepare_account_authorization(10, &occupy, &hex(&[11; 32]))["reason"], 2);
        let backup_flag = [prefix.as_slice(), &accounts.concat(), &[1], &expiry].concat();
        assert_eq!(prepare_account_authorization(10, &backup_flag, &hex(&[7; 32]))["reason"], 1);
        let duplicate = [prefix.as_slice(), &[[7;32], [7;32], [9;32]].concat(), &[0], &expiry].concat();
        assert_eq!(prepare_account_authorization(10, &duplicate, &hex(&[7; 32]))["reason"], 1);
        for length in 0..occupy.len() {
            assert_eq!(prepare_account_authorization(10, &occupy[..length], &hex(&[7; 32]))["reason"], 1);
        }

        let binding = accounts.map(|account| [vec![1], account.to_vec()].concat()).concat();
        let rebind = |slot: u8, previous: [u8; 32], target: [u8; 32]| {
            [prefix.as_slice(), &[slot], &previous, &target, &binding, &expiry].concat()
        };
        let raw = rebind(1, [8; 32], [10; 32]);
        let result = prepare_account_authorization(11, &raw, &hex(&[10; 32]));
        assert_eq!(result["slot"], 1);
        assert_eq!(result["new_account_id"], hex(&[10; 32]));
        assert_eq!(result["materialized_payload"], hex(&raw));
        assert_eq!(prepare_account_authorization(11, &raw, "bad")["reason"], 2);
        assert_eq!(prepare_account_authorization(11, &raw, &hex(&[7; 32]))["reason"], 2);
        assert_eq!(prepare_account_authorization(11, &rebind(1, [8; 32], [7; 32]), &hex(&[7; 32]))["reason"], 3);
        assert_eq!(prepare_account_authorization(11, &rebind(3, [8; 32], [10; 32]), &hex(&[10; 32]))["reason"], 1);
        assert_eq!(prepare_account_authorization(11, &rebind(1, [7; 32], [10; 32]), &hex(&[10; 32]))["reason"], 1);
        assert_eq!(prepare_account_authorization(11, &[raw, vec![0]].concat(), &hex(&[10; 32]))["reason"], 1);
        assert_eq!(prepare_account_authorization(12, &occupy, &hex(&[7; 32]))["reason"], 1);
    }

    fn request() -> SignRequest {
        SignRequest {
            algorithm_hint: 0,
                request_id: "0123456789abcdef".to_owned(),
            expires_at: 100,
            action: 0x0400,
            signer_account_id: Some(AccountId32::from_bytes([7; 32])),
            review_payload: vec![0x04, 0x00, 3],
        }
    }

    #[test]
    fn sign_request_round_trip_is_strict() {
        let encoded = request().encode().unwrap();
        assert_eq!(parse_at(&encoded, 99), Ok(QrCode::SignRequest(request())));
    }

    #[test]
    fn rejects_unknown_fields_but_accepts_any_opaque_u16_action() {
        let encoded = request().encode().unwrap();
        let injected = encoded.replacen("{\"a\"", "{\"extra\":true,\"a\"", 1);
        assert_eq!(
            parse_at(&injected, 99).unwrap_err().code(),
            QrErrorCode::InvalidField
        );
        let mut request = request();
        request.action = 2;
        request.review_payload = b"third-party opaque payload".to_vec();
        let encoded = request.encode().unwrap();
        assert_eq!(parse_at(&encoded, 99), Ok(QrCode::SignRequest(request)));
    }

    #[test]
    fn fixed_pay_account_rejects_session_fields() {
        let text = r#"{"p":"QR_V1","k":8,"i":"0123456789abcdef","e":100,"b":{}}"#;
        assert_eq!(
            parse_at(text, 99).unwrap_err().code(),
            QrErrorCode::InvalidField
        );
    }

    #[test]
    fn contact_and_transfer_codes_round_trip_with_separate_purposes() {
        let account = format!("0x{}", "07".repeat(32));
        let contact = serde_json::json!({"p":"QR_V1","k":3,"b":{"c":"CID-7","chain_id":"citizenchain-cn","genesis_hash":hex(&[7;32])}}).to_string();
        let transfer = format!(
            r#"{{"p":"QR_V1","k":4,"i":"original-id","e":100,"b":{{"n":"{account}","v":"1.25","t":"TEST","m":"原备注","l":"OFFBANK-7"}}}}"#
        );
        for raw in [&contact, &transfer] {
            let wire: Value = serde_json::from_str(raw).unwrap();
            let now = wire["e"].as_u64().map_or(99, |deadline| deadline - 1);
            let parsed = parse_at(raw, now).unwrap();
            let normalized = parsed.normalized().unwrap();
            let encoded = normalized["canonical_text"].as_str().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(raw).unwrap(),
                serde_json::from_str::<Value>(encoded).unwrap()
            );
            assert!(!parsed.permits(QrScanPurpose::ColdAccountImport));
            assert!(parsed.permits(QrScanPurpose::GeneralScan));
            assert_eq!(
                normalized["scan_purpose_mask"],
                Value::from(parsed.scan_purpose_mask())
            );
        }
        let scanned = parse_at(&contact, 99).unwrap();
        assert!(scanned.permits(QrScanPurpose::Contact));
        assert!(!scanned.permits(QrScanPurpose::TransferRecipient));
        assert!(!scanned.permits(QrScanPurpose::AccountTarget));
        assert!(parse_at(&transfer, 99).unwrap().permits(QrScanPurpose::TransferRecipient));
        assert!(!parse_at(&transfer, 99)
            .unwrap()
            .permits(QrScanPurpose::AccountTarget));
        assert_eq!(
            parse_at(&transfer, 100).unwrap_err().code(),
            QrErrorCode::Expired
        );
        assert_eq!(
            parse_at(&contact.replace("CID-7", "CID\u{200b}7"), 99)
                .unwrap_err()
                .code(),
            QrErrorCode::InvalidField
        );
        assert_eq!(
            parse_at(&contact.replace("\"c\":", "\"c\":\"CID-8\",\"c\":"), 99)
                .unwrap_err()
                .code(),
            QrErrorCode::InvalidFormat
        );
    }

    #[test]
    fn scan_purposes_are_separate_from_cold_import_and_wire_kinds() {
        let codes = [
            QrCode::SignRequest(request()),
            QrCode::SignResponse(SignResponse {
                current_account: None,
                request_id: "0123456789abcdef".into(),
                expires_at: 100,
                signer_account_id: AccountId32::from_bytes([7; 32]),
                signature: AccountSignature::from_bytes([0; 64]),
            }),
            QrCode::UserContact(UserContactCode {
                cid_number: "CID-7".into(),
                chain_id: "citizenchain-cn".into(),
                genesis_hash: hex(&[7; 32]),
            }),
            QrCode::UserTransfer(UserTransferCode {
                request_id: "original-id".into(),
                expires_at: 100,
                account_id: AccountId32::from_bytes([7; 32]),
                amount: "1".into(),
                symbol: "TEST".into(),
                memo: "".into(),
                offbank_cid_number: "OFFBANK-7".into(),
            }),
            QrCode::AccountId(AccountIdCode {
                account_id: AccountId32::from_bytes([7; 32]),
            }),
        ];
        assert_eq!(
            codes.map(|code| code.scan_purpose_mask()),
            [80, 8, 68, 66, 195]
        );
    }

    #[test]
    fn pay_account_is_fixed_and_only_routes_to_general_scan() {
        let mut raw = serde_json::json!({"p": QR_V1, "k": 8,
            "b": {"g": hex(&[1;32]), "c": "CN220-CTZN2-198805200-2026", "n": hex(&[2;32]), "s": 1}});
        let code = parse_at(&raw.to_string(), 1_000_000).unwrap();
        assert!(code.permits(QrScanPurpose::GeneralScan));
        assert!(!code.permits(QrScanPurpose::TransferRecipient));
        assert!(!code.permits(QrScanPurpose::SigningRequest));
        assert_eq!(code.normalized().unwrap()["account_id"], hex(&[2;32]));
        raw["b"]["s"] = serde_json::json!(2);
        assert!(parse_at(&raw.to_string(), 1).is_err());
    }

    #[test]
    fn unsupported_wire_kind_is_rejected() {
        let text = r#"{"p":"QR_V1","k":6,"i":"request-id","e":100,"b":{}}"#;
        assert_eq!(
            parse_at(text, 99).unwrap_err().code(),
            QrErrorCode::UnsupportedKind
        );
        assert_eq!(
            encode_document(r#"{"kind":6}"#).unwrap_err().code(),
            QrErrorCode::UnsupportedKind
        );
    }

    #[test]
    fn rejects_duplicate_keys_without_imposing_payload_action_semantics() {
        let encoded = request().encode().unwrap();
        // serde_json 的对象键序不是协议合同的一部分；直接在根对象首位插入 / The object key sequence of serde_json is not part of the agreement contract; it is directly inserted at the beginning of the root object.
        // 第二个 `p`，保证无论规范编码的键顺序如何都确实形成重复键。 / The second `p` ensures that duplicate keys are indeed formed regardless of the key order of the standard coding.
        let duplicate = format!("{{\"p\":\"QR_V1\",{}", &encoded[1..]);
        assert_eq!(
            parse_at(&duplicate, 99).unwrap_err().code(),
            QrErrorCode::InvalidFormat
        );
        let mut mismatched = request();
        mismatched.review_payload[1] = 1;
        let encoded = mismatched.encode().unwrap();
        assert_eq!(parse_at(&encoded, 99), Ok(QrCode::SignRequest(mismatched)));
    }

    #[test]
    fn rejects_expired_and_oversized_values() {
        assert_eq!(
            parse_at(&request().encode().unwrap(), 100).unwrap_err().code(),
            QrErrorCode::Expired
        );
        assert_eq!(
            parse_at(&"x".repeat(MAX_QR_JSON_BYTES + 1), 0)
                .unwrap_err()
                .code(),
            QrErrorCode::CapacityExceeded
        );
    }

    #[test]
    fn expiry_uses_the_same_exact_positive_i64_domain_in_every_wire_kind() {
        let mut request = request();
        request.expires_at = i64::MAX as u64;
        let response = SignResponse {
            current_account: None,
            request_id: request.request_id.clone(),
            expires_at: request.expires_at,
            signer_account_id: request.require_signer().unwrap(),
            signature: AccountSignature::from_bytes([0; 64]),
        };
        for text in [request.encode().unwrap(), response.encode().unwrap()] {
            let deadline = i64::MAX as u64;
            let window = qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS;
            assert!(parse_at(&text, deadline - window).is_ok());
            assert_eq!(parse_at(&text, deadline - window - 1).unwrap_err().code(),
                QrErrorCode::InvalidField);
            assert_eq!(parse_at(&text, deadline).unwrap_err().code(), QrErrorCode::Expired);
            let invalid = text.replace(&i64::MAX.to_string(), &(i64::MAX as u64 + 1).to_string());
            assert_eq!(
                parse_at(&invalid, 99).unwrap_err().code(),
                QrErrorCode::InvalidField
            );
        }
        request.expires_at += 1;
        assert_eq!(
            request.encode().unwrap_err().code(),
            QrErrorCode::InvalidField
        );
        let mut response = response;
        response.expires_at += 1;
        assert_eq!(
            response.encode().unwrap_err().code(),
            QrErrorCode::InvalidField
        );
    }

    #[test]
    fn configuration_approval_matches_runtime_digest_and_round_trips_qr() {
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../citizenchain/runtime/genesis/gold/call.json"
        )).unwrap();
        for (key, action) in [
            ("institution_configuration_approval", qr_protocol::sign::QR_ACTION_INSTITUTION_CONFIGURATION_APPROVAL),
            ("institution_appointment_approval", qr_protocol::sign::QR_ACTION_INSTITUTION_APPOINTMENT_APPROVAL),
            ("presidential_configuration_approval", qr_protocol::sign::QR_ACTION_PRESIDENTIAL_CONFIGURATION_APPROVAL),
            ("federal_registry_appointment_approval", qr_protocol::sign::QR_ACTION_FEDERAL_REGISTRY_APPROVAL),
            ("city_registry_appointment_approval", qr_protocol::sign::QR_ACTION_CITY_REGISTRY_APPROVAL),
        ] {
            let vector = &fixtures[key];
            let bytes = |key: &str| ::hex::decode(vector[key].as_str().unwrap().trim_start_matches("0x")).unwrap();
            let request = SignRequest {
                request_id: "institution-approval-fixture".into(),
                action,
                signer_account_id: Some(AccountId32::from_bytes([4; 32])),
                algorithm_hint: 0,
                review_payload: bytes("expected_payload_hex"),
                expires_at: 2_000_000_000,
            };
            let parsed = parse_at(&request.encode().unwrap(), request.expires_at - 1).unwrap();
            let QrCode::SignRequest(parsed) = parsed else { panic!("institution signature request") };
            assert_eq!(parsed.signing_message().unwrap(), bytes("expected_digest_hex"));
            let mut changed = parsed;
            changed.review_payload[35] ^= 1;
            assert_ne!(changed.signing_message().unwrap(), bytes("expected_digest_hex"));
        }
    }

    #[test]
    fn self_registration_approval_matches_runtime_golden_digest() {
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../citizenchain/runtime/genesis/gold/call.json"
        )).unwrap();
        for name in ["self_registration_approval", "self_registration_approval_minimum"] {
            let vector = &fixtures[name];
            let bytes = |key: &str| ::hex::decode(vector[key].as_str().unwrap().trim_start_matches("0x")).unwrap();
            let request = SignRequest {
                request_id: "self-approval-golden-fixture".into(),
                action: qr_protocol::sign::QR_ACTION_SELF_REGISTRATION_APPROVAL,
                signer_account_id: Some(AccountId32::from_bytes([0xa1; 32])), algorithm_hint: 0,
                review_payload: bytes("expected_payload_hex"), expires_at: 2_000_000_000,
            };
            let QrCode::SignRequest(parsed) = parse_at(&request.encode().unwrap(), request.expires_at - 1).unwrap()
                else { panic!("self-registration approval request") };
            assert_eq!(parsed.signing_message().unwrap(), bytes("expected_digest_hex"));
        }
    }

    #[cfg(feature = "chain")]
    #[test]
    fn self_registration_approval_reviews_a_two_administrator_roster() {
        use crate::chain::{AccountId32, FinalizedBlockRef, Hash32, RuntimeContext, RuntimeVersion};
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../citizenchain/runtime/genesis/gold/call.json"
        )).unwrap();
        let mut payload = ::hex::decode(fixtures["self_registration_approval_minimum"]["expected_payload_hex"]
            .as_str().unwrap().trim_start_matches("0x")).unwrap();
        let network = crate::chain::assets::network("CN").unwrap();
        let identity = network.config.identity();
        payload[..32].copy_from_slice(identity.genesis_hash().as_bytes());
        let finalized = FinalizedBlockRef::from_parts(Hash32::from_bytes([0x33; 32]), 77);
        let fixture: serde_json::Value = serde_json::from_str(crate::fixtures::FIXTURE_MLDSA_JSON).unwrap();
        let metadata = ::hex::decode(fixture["metadata"].as_str().unwrap().trim_start_matches("0x")).unwrap();
        let context = RuntimeContext::try_new(finalized.verified(), RuntimeVersion::new(0, 0), metadata).unwrap();
        let request = SignRequest {
            request_id: "self-registration-review-fixture".into(),
            action: qr_protocol::sign::QR_ACTION_SELF_REGISTRATION_APPROVAL,
            signer_account_id: Some(AccountId32::from_bytes([0xa1; 32])), algorithm_hint: 0,
            review_payload: payload, expires_at: 2_000_000_000,
        };
        let review = review::decode_review(&identity, finalized, &context, request).unwrap();
        assert_eq!(review.call_name(), "self_registration_approval");
        assert!(review.call_arguments().contains("样本商号"));
        assert!(review.call_arguments().contains("CN220-CTZN2-198805200-2026"));
        assert!(review.call_arguments().contains("CN951-CTZN1-539598435-2026"));
    }

    #[test]
    fn manage_approvals_match_runtime_golden_digests() {
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../citizenchain/runtime/genesis/gold/call.json"
        )).unwrap();
        for vector in fixtures["Manage"].as_array().unwrap() {
            let index = vector["call_index"].as_u64().unwrap();
            let bytes = |key: &str| ::hex::decode(vector[key].as_str().unwrap().trim_start_matches("0x")).unwrap();
            let request = SignRequest {
                request_id: "manage-approval-fixture".into(),
                action: if index < 2 { qr_protocol::sign::QR_ACTION_SYSTEM_APPOINTMENT_APPROVAL } else { qr_protocol::sign::QR_ACTION_GRANDPA_KEY_APPROVAL },
                signer_account_id: Some(AccountId32::from_bytes([1;32])), algorithm_hint: 0,
                review_payload: bytes("expected_payload_hex"), expires_at: 2_000_000_000,
            };
            let QrCode::SignRequest(parsed) = parse_at(&request.encode().unwrap(), request.expires_at - 1).unwrap()
                else { panic!("system management approval request") };
            assert_eq!(parsed.signing_message().unwrap(), bytes("expected_digest_hex"));
        }
    }

    #[test]
    fn grandpa_approval_matches_runtime_digest_after_qr_round_trip() {
        let payload = ::hex::decode(concat!(
            "0101010101010101010101010101010101010101010101010101010101010101",
            "684c4e3030312d4e524330472d3934343830353136352d32303236084c52",
            "0101010101010101010101010101010101010101010101010101010101010101",
            "0202020202020202020202020202020202020202020202020202020202020202",
            "0303030303030303030303030303030303030303030303030303030303030303",
            "04000000000000000500000000000000060000000000",
            "0707070707070707070707070707070707070707070707070707070707070707",
            "084c5268434e3232302d43545a4e322d3139383830353230302d32303236",
        )).unwrap();
        let request = SignRequest {
            request_id: "grandpa-approval-fixture".into(),
            action: qr_protocol::sign::QR_ACTION_GRANDPA_KEY_APPROVAL,
            signer_account_id: Some(AccountId32::from_bytes([1; 32])),
            algorithm_hint: 0,
            review_payload: payload,
            expires_at: 2_000_000_000,
        };
        let parsed = parse_at(&request.encode().unwrap(), request.expires_at - 1).unwrap();
        let QrCode::SignRequest(parsed) = parsed else { panic!("GRANDPA approval request") };
        assert_eq!(::hex::encode(parsed.signing_message().unwrap()),
            "078a9c6a45e018531d8af86e68b0fd1ee83ef3eb14b838a28842b2c38157b62f");
    }

    #[test]
    fn chain_review_signature_message_binds_the_exact_account_and_full_payload() {
        let account = crate::chain::AccountId32::from_bytes([7; 32]);
        let request = crate::qr::SignRequest { algorithm_hint: 0,
                request_id: "v5-review".into(), expires_at: u64::MAX, action: 0x0400,
            signer_account_id: Some(account), review_payload: vec![3; 400] };
        assert_eq!(request.signing_message().unwrap(), ::runtime::extrinsic::review_message(account.as_bytes(), &request.review_payload));
        let mut changed = request.clone(); changed.signer_account_id = Some(crate::chain::AccountId32::from_bytes([8; 32]));
        assert_ne!(changed.signing_message().unwrap(), request.signing_message().unwrap());
    }


    #[test]
    fn qr_algorithm_hint_and_multi_frame_payload_survive_normalization() {
        for hint in [0, 1, 2] {
            let mut request = request();
            request.algorithm_hint = hint;
            request.review_payload = vec![0x31; 4096];
            let text = request.encode().unwrap();
            let parsed = parse_at(&text, request.expires_at - 1).unwrap();
            let QrCode::SignRequest(parsed) = parsed else { panic!("request kind changed") };
            assert_eq!(parsed.algorithm_hint, hint);
            assert_eq!(parsed.review_payload, request.review_payload);
            assert_eq!(serde_json::from_str::<Value>(&parsed.encode().unwrap()).unwrap()["b"]["g"], hint);
        }
        let mut request = request(); request.algorithm_hint = 3;
        assert!(request.encode().is_err());
    }
}

fn checked_request_json(value: Value) -> QrResult<String> {
    // 业务上限保持64KiB；显示密度由公共UR编码器判断，不再要求请求塞进单张码。 / The service limit is maintained at 64KiB; the display density is judged by the public UR encoder, and requests are no longer required to be stuffed into single code.
    checked_json(value)
}

#[cfg(feature = "chain")]
pub mod review {
    //! 已验证 finalized Runtime 上的完整 QR SCALE 审阅；没有测试快照或调用方 metadata 入口。 / The complete QR SCALE review on the finalized Runtime has been verified; there is no test snapshot or caller metadata entrance.

    use std::cell::Cell;
    use std::collections::BTreeSet;
    use std::marker::PhantomData;

    use crate::qr::SignRequest;
    use crate::chain::ChainIdentity;
    use crate::error::ContractErrorCode;
    use crate::chain::FinalizedBlockRef;
    use crate::chain::Hash32;
    use crate::chain::RuntimeContext;
    use crate::chain::VerifiedChainClient;
    use sha2::Digest;
    use sha2::Sha256;
    use subxt_core::ext::codec::Compact;
    use subxt_core::ext::codec::Decode;
    use subxt_core::ext::codec::Encode;
    use subxt_core::ext::scale_decode::visitor;
    use subxt_core::ext::scale_decode::visitor::DecodeError;
    use subxt_core::ext::scale_decode::visitor::Unexpected;
    use subxt_core::ext::scale_decode::visitor::Visitor;
    use subxt_core::ext::scale_decode::TypeResolver;
    use subxt_core::ext::scale_value;
    use subxt_core::ext::scale_value::Value;
    use subxt_core::utils::Era;
    use subxt_core::Metadata;

    use crate::chain::account::verified_identity;
    use crate::error::EngineError;
    use crate::chain::codec::decode_metadata_strict;

    /// 审阅事实只由本模块构造；业务不能把自行拼接的摘要当成已经核验的交易。 / The review facts are only constructed by this module; the business cannot regard the self-assembled summary as a verified transaction.
    #[derive(Clone, Debug)]
    pub struct QrReview {
        request: SignRequest,
        metadata_digest: [u8; 32],
        pub(crate) pallet_name: String,
        pub(crate) call_name: String,
        pub(crate) call_arguments: String,
        pub(crate) genesis_hash: Hash32,
        pub(crate) spec_version: u32,
        pub(crate) transaction_version: u32,
        pub(crate) era: String,
        pub(crate) nonce: u64,
        pub(crate) tip: u128,
        pub(crate) block_hash: Hash32,
        mortal_birth: Option<u64>,
    }

    impl QrReview {
        pub fn request(&self) -> &SignRequest {
            &self.request
        }
        pub fn pallet_name(&self) -> &str {
            &self.pallet_name
        }
        pub fn call_name(&self) -> &str {
            &self.call_name
        }
        pub fn call_arguments(&self) -> &str {
            &self.call_arguments
        }
        pub const fn genesis_hash(&self) -> Hash32 {
            self.genesis_hash
        }
        pub const fn spec_version(&self) -> u32 {
            self.spec_version
        }
        pub const fn transaction_version(&self) -> u32 {
            self.transaction_version
        }
        pub fn era(&self) -> &str {
            &self.era
        }
        pub const fn nonce(&self) -> u64 {
            self.nonce
        }
        pub const fn tip(&self) -> u128 {
            self.tip
        }
        pub const fn block_hash(&self) -> Hash32 {
            self.block_hash
        }

        /// 新 finalized 头可以推进，但 Runtime 和用户确认的交易事实不得改变。 / The new finalized header can be promoted, but the transaction facts confirmed by Runtime and users cannot be changed.
        pub(crate) fn matches(&self, other: &Self) -> bool {
            self.request == other.request
                && self.metadata_digest == other.metadata_digest
                && self.genesis_hash == other.genesis_hash
                && self.spec_version == other.spec_version
                && self.transaction_version == other.transaction_version
                && self.block_hash == other.block_hash
                && self.mortal_birth == other.mortal_birth
        }
    }

    pub(crate) async fn review_request(
        client: &dyn VerifiedChainClient,
        request: SignRequest,
    ) -> Result<QrReview, EngineError> {
        request
            .require_signer()
            .map_err(|_| decode("链扫码审阅必须有明确签名账户"))?;
        let identity = verified_identity(client).await?;
        let finalized = client.get_finalized_head().await?;
        let context = client.get_finalized_runtime_context_at(finalized).await?;
        if context.block() != finalized.verified() {
            return Err(integrity("二维码审阅 Runtime 不属于准确 finalized 块"));
        }
        let review = decode_review(&identity, finalized, &context, request)?;
        if let Some(birth) = review.mortal_birth {
            let checkpoint = client.get_finalized_block_at(birth).await?;
            if checkpoint.number() != birth || checkpoint.hash() != review.block_hash {
                return Err(integrity("二维码有效期检查点不属于已验证 finalized 链"));
            }
        }
        Ok(review)
    }

    pub(crate) fn decode_review(
        identity: &ChainIdentity,
        finalized: FinalizedBlockRef,
        context: &RuntimeContext,
        request: SignRequest,
    ) -> Result<QrReview, EngineError> {
        request
            .encode()
            .map_err(|_| decode("二维码请求不符合固定协议"))?;
        if super::institution_approval_domain(request.action).is_some() {
            return decode_institution_approval(identity, context, request);
        }
        // 通用QR运输将动作视为不透明。 仅此可选的链式审查工具绑定 在显示托盘/呼叫元数据之前，将其到实际的SCALE运行时呼叫索引。
        // Generic QR transport treats action as opaque. This optional chain-review tool alone binds
        // it to the actual SCALE Runtime call index before presenting pallet/call metadata.
        if request.review_payload.len() < 2
            || u16::from_be_bytes([request.review_payload[0], request.review_payload[1]])
                != request.action
        {
            return Err(decode("链审阅 action 与实际 Runtime call 索引不一致"));
        }
        let metadata = decode_metadata_strict(context.metadata())?;
        crate::chain::codec::native_extensions(&metadata)?;
        if request.action == 0x1306 {
            return Err(decode("费率上限仅允许 Root 设置"));
        }
        crate::chain::codec::verify_payment_layout(
            &metadata, (request.action >> 8) as u8, request.action as u8,
        )?;
        let pallet = metadata
            .pallet_by_index((request.action >> 8) as u8)
            .ok_or_else(|| decode("动作 pallet 不存在"))?;
        let call = pallet
            .call_variant_by_index(request.action as u8)
            .ok_or_else(|| decode("动作 call 不存在"))?;
        let mut cursor = request.review_payload.as_slice();
        let budget = Cell::new(4096);
        let call_value = decode_value(
            &mut cursor,
            metadata.outer_enums().call_enum_ty(),
            &metadata,
            &budget,
        )?;
        let call_arguments = visible_review_text(&format!("{call_value}"));
        if call_arguments.len() > 48 * 1024 {
            return Err(decode("交易参数审阅文本超过安全上限"));
        }
        let mut extensions = Vec::new();
        let mut unique = BTreeSet::new();
        for extension in crate::chain::codec::native_extensions(&metadata)? {
            if !unique.insert(extension.identifier().to_owned()) {
                return Err(decode("重复的交易扩展"));
            }
            let before = cursor;
            decode_value(&mut cursor, extension.extra_ty(), &metadata, &budget)?;
            extensions.push((extension, &before[..before.len() - cursor.len()]));
        }
        let mut spec = None;
        let mut transaction = None;
        let mut genesis = None;
        let mut mortality = None;
        let mut nonce = None;
        let mut tip = None;
        for (extension, extra) in extensions {
            let before = cursor;
            decode_value(&mut cursor, extension.additional_ty(), &metadata, &budget)?;
            let additional = &before[..before.len() - cursor.len()];
            match extension.identifier() {
                "AuthorizeCall"
                | "CheckNonZeroSender"
                | "CheckNonStakeSender"
                | "CheckWeight"
                | "WeightReclaim"
                | "EthSetOrigin" => {
                    require_empty(extra)?;
                    require_empty(additional)?;
                }
                "CheckSpecVersion" => {
                    require_empty(extra)?;
                    spec = Some(exact::<u32>(additional)?);
                }
                "CheckTxVersion" => {
                    require_empty(extra)?;
                    transaction = Some(exact::<u32>(additional)?);
                }
                "CheckGenesis" => {
                    require_empty(extra)?;
                    genesis = Some(exact::<[u8; 32]>(additional)?);
                }
                "CheckMortality" => {
                    mortality = Some((exact::<Era>(extra)?, exact::<[u8; 32]>(additional)?));
                }
                "CheckNonce" => {
                    require_empty(additional)?;
                    nonce = Some(exact::<Compact<u64>>(extra)?.0);
                }
                "ChargeTransactionPayment" => {
                    require_empty(additional)?;
                    tip = Some(exact::<Compact<u128>>(extra)?.0);
                }
                "CheckMetadataHash" => {
                    // SDK 现有交易构造使用 Disabled；不能伪造未知的 metadata-hash additional_signed。 / The existing transaction structure of SDK uses Disabled; unknown metadata-hash additional_signed cannot be forged.
                    if extra != [0] || additional != [0] {
                        return Err(unsupported("二维码 metadata-hash 模式不受支持"));
                    }
                }
                _ => return Err(unsupported("二维码包含尚未核验语义的交易扩展")),
            }
        }
        if !cursor.is_empty() {
            return Err(decode("完整签名载荷之后存在尾随字节"));
        }
        if spec != Some(context.version().spec_version())
            || transaction != Some(context.version().transaction_version())
        {
            return Err(integrity(
                "二维码 Runtime 版本不匹配已验证 finalized Runtime",
            ));
        }
        if genesis.as_ref() != Some(identity.genesis_hash().as_bytes()) {
            return Err(integrity("二维码 genesis_hash 不属于 CitizenChain"));
        }
        let (era, checkpoint) = mortality.ok_or_else(|| decode("签名载荷缺少有效期扩展"))?;
        let (era_text, mortal_birth) = match era {
            Era::Immortal => {
                if checkpoint != identity.genesis_hash().into_bytes() {
                    return Err(integrity("Immortal 检查点不是 genesis_hash"));
                }
                ("immortal".to_owned(), None)
            }
            Era::Mortal { period, phase } => {
                if finalized.number() < phase {
                    return Err(integrity("二维码 Mortal phase 位于未来"));
                }
                let birth = ((finalized.number() - phase) / period) * period + phase;
                (
                    format!("mortal(period={period},phase={phase},birth={birth})"),
                    Some(birth),
                )
            }
        };
        Ok(QrReview {
            request,
            metadata_digest: Sha256::digest(context.metadata()).into(),
            pallet_name: visible_review_text(pallet.name()),
            call_name: visible_review_text(&call.name),
            call_arguments,
            genesis_hash: identity.genesis_hash(),
            spec_version: context.version().spec_version(),
            transaction_version: context.version().transaction_version(),
            era: era_text,
            nonce: nonce.ok_or_else(|| decode("签名载荷缺少 nonce"))?,
            tip: tip.ok_or_else(|| decode("签名载荷缺少手续费小费"))?,
            block_hash: Hash32::from_bytes(checkpoint),
            mortal_birth,
        })
    }

    fn decode_institution_approval(
        identity: &ChainIdentity,
        context: &RuntimeContext,
        request: SignRequest,
    ) -> Result<QrReview, EngineError> {
        use super::QrClock;
        let mut rest = request.review_payload.as_slice();
        let genesis = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("配置创世哈希缺失"))?;
        if &genesis != identity.genesis_hash().as_bytes() {
            return Err(integrity("配置创世哈希与已验证链不一致"));
        }
        fn identifier(input: &mut &[u8]) -> Result<String, EngineError> {
            let before = *input;
            let bytes = Vec::<u8>::decode(input).map_err(|_| decode("配置 CID 或岗位码无效"))?;
            let used = before.len() - input.len();
            if !(1..=32).contains(&bytes.len()) || bytes.encode() != before[..used] ||
                !bytes.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')) {
                return Err(decode("配置 CID 或岗位码无效"));
            }
            String::from_utf8(bytes).map_err(|_| decode("配置 CID 或岗位码无效"))
        }
        if request.action == qr_protocol::sign::QR_ACTION_SELF_REGISTRATION_APPROVAL {
            fn name(input: &mut &[u8]) -> Result<String, EngineError> {
                let before = *input;
                let bytes = Vec::<u8>::decode(input).map_err(|_| decode("机构或法定代表人姓名无效"))?;
                if !(1..=128).contains(&bytes.len()) || bytes.encode() != before[..before.len() - input.len()] {
                    return Err(decode("机构或法定代表人姓名无效"));
                }
                let text = String::from_utf8(bytes).map_err(|_| decode("机构或法定代表人姓名无效"))?;
                if text.trim() != text || text.chars().any(char::is_control) {
                    return Err(decode("机构或法定代表人姓名无效"));
                }
                Ok(text)
            }
            let cid = identifier(&mut rest)?;
            let names = (0..6).map(|_| name(&mut rest)).collect::<Result<Vec<_>, _>>()?;
            let parent = match u8::decode(&mut rest).map_err(|_| decode("上级法人标记缺失"))? {
                0 => None, 1 => Some(identifier(&mut rest)?),
                _ => return Err(decode("上级法人标记无效")),
            };
            let family = name(&mut rest)?;
            let given = name(&mut rest)?;
            let representative = identifier(&mut rest)?;
            let _wallet = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("法定代表人签名钱包缺失"))?;
            let deadline = u64::decode(&mut rest).map_err(|_| decode("登记签名期限缺失"))?;
            let count = Compact::<u32>::decode(&mut rest).map_err(|_| decode("系统管理员名单无效"))?.0;
            if !(qr_protocol::sign::MIN_INSTITUTION_ADMINISTRATORS..=1989).contains(&(count as usize)) {
                return Err(decode("系统管理员人数无效"));
            }
            let mut roster = Vec::with_capacity(count as usize);
            let mut people = std::collections::BTreeSet::new();
            for _ in 0..count {
                let person = identifier(&mut rest)?;
                let wallet = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("系统管理员钱包无效"))?;
                if !people.insert(person.clone()) {
                    return Err(decode("系统管理员 CID 重复"));
                }
                roster.push((person, wallet));
            }
            // 链端登记授权在管理员名单后编码商号，再编码签署席位。
            let trade_name = match u8::decode(&mut rest).map_err(|_| decode("商号标记无效"))? {
                0 => String::new(),
                1 => {
                    let area = match u8::decode(&mut rest).map_err(|_| decode("商号区域无效"))? {
                        0 => "省市", 1 => "省", 2 => "市",
                        _ => return Err(decode("商号区域无效")),
                    };
                    let trade = name(&mut rest)?;
                    match u8::decode(&mut rest).map_err(|_| decode("商号证明标记无效"))? {
                        0 => format!(" 商号 {trade}（{area}）"),
                        1 => {
                            let root = name(&mut rest)?;
                            <[u8; 96]>::decode(&mut rest).map_err(|_| decode("商号证明不完整"))?;
                            format!(" 商号 {trade}（{area}，注册商号 {root}）")
                        }
                        _ => return Err(decode("商号证明标记无效")),
                    }
                }
                _ => return Err(decode("商号标记无效")),
            };
            let index = u32::decode(&mut rest).map_err(|_| decode("系统管理员席位缺失"))?;
            let (person, wallet) = roster.get(index as usize).ok_or_else(|| decode("系统管理员席位无效"))?;
            if !rest.is_empty() || deadline != request.expires_at || deadline <= super::SystemQrClock.now_epoch_seconds()
                || request.require_signer().map_err(|_| decode("系统管理员钱包缺失"))?.as_bytes() != wallet
                || cid.split('-').nth(1).is_some_and(|part| part.starts_with("UNIN")) != parent.is_some()
            {
                return Err(decode("自主注册签署账户、机构或期限无效"));
            }
            let reviewers = roster.iter().map(|(cid, _)| cid.as_str()).collect::<Vec<_>>().join("、");
            return Ok(QrReview {
                request, metadata_digest: Sha256::digest(context.metadata()).into(), pallet_name: "PrivateEntity".into(),
                call_name: "self_registration_approval".into(),
                call_arguments: visible_review_text(&format!("{} {cid} 法定代表人 {family}{given} {representative} 系统管理员 {person} 名单 {reviewers}{trade_name} 截止 {deadline}", names[0])),
                genesis_hash: identity.genesis_hash(), spec_version: context.version().spec_version(),
                transaction_version: context.version().transaction_version(), era: "self_registration_approval".into(),
                nonce: 0, tip: 0, block_hash: identity.genesis_hash(), mortal_birth: None,
            });
        }
        if request.action == qr_protocol::sign::QR_ACTION_GRANDPA_KEY_APPROVAL {
            let cid = identifier(&mut rest)?;
            let submit_role = identifier(&mut rest)?;
            let _submitter = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("GRANDPA 提交钱包缺失"))?;
            let old = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("GRANDPA 旧钥缺失"))?;
            let new = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("GRANDPA 新钥缺失"))?;
            let set = u64::decode(&mut rest).map_err(|_| decode("GRANDPA 权威集编号缺失"))?;
            let nonce = u64::decode(&mut rest).map_err(|_| decode("GRANDPA 持钥证明序号缺失"))?;
            let expiry = u32::decode(&mut rest).map_err(|_| decode("GRANDPA 持钥期限缺失"))?;
            let kind = u8::decode(&mut rest).map_err(|_| decode("GRANDPA 换钥种类缺失"))?;
            let mode = u8::decode(&mut rest).map_err(|_| decode("GRANDPA 联署方式缺失"))?;
            let state = <[u8; 32]>::decode(&mut rest).map_err(|_| decode("GRANDPA 联署状态缺失"))?;
            let role = identifier(&mut rest)?;
            let person = identifier(&mut rest)?;
            let eligible = |role: &str| role == "SYSTEM_ADINISTRATOR" || (mode == 0 && role == "LR");
            if !rest.is_empty() || kind > 1 || mode > 1 || old == new || u64::from(expiry) <= context.block().number()
                || !eligible(&role) || !eligible(&submit_role)
                || !cid.split('-').nth(1).is_some_and(|part| part.len() == 5 && (part.starts_with("NRC") || part.starts_with("PRC"))) {
                return Err(decode("GRANDPA 换钥审阅载荷无效"));
            }
            let call_index = 2 + kind;
            let call_name = if kind == 0 { "grandpakey_change" } else { "emergency_grandpakey_change" };
            let metadata = decode_metadata_strict(context.metadata())?;
            if !metadata.pallet_by_index(15).is_some_and(|pallet| pallet.name() == "Manage"
                && pallet.call_variant_by_index(call_index).is_some_and(|call| call.name == call_name)) {
                return Err(decode("当前 Runtime 的 GRANDPA 换钥 ABI 不匹配"));
            }
            let mode = if mode == 0 { "法代参与的严格多数" } else { "全体系统管理员签署" };
            let call_arguments = visible_review_text(&format!("{cid} {role} {person} {mode} 权威集 {set} 序号 {nonce} 截止区块 {expiry} 原钥 {} 新钥 {} 审阅状态 {}",
                super::hex(&old), super::hex(&new), super::hex(&state)));
            return Ok(QrReview {
                request, metadata_digest: Sha256::digest(context.metadata()).into(), pallet_name: "Manage".into(),
                call_name: call_name.into(), call_arguments, genesis_hash: identity.genesis_hash(),
                spec_version: context.version().spec_version(), transaction_version: context.version().transaction_version(),
                era: "grandpa_key_approval".into(), nonce: 0, tip: 0, block_hash: identity.genesis_hash(), mortal_birth: None,
            });
        }
        let system = request.action == qr_protocol::sign::QR_ACTION_SYSTEM_APPOINTMENT_APPROVAL;
        let mode = if system {
            let mode = u8::decode(&mut rest).map_err(|_| decode("系统岗位签署方式缺失"))?;
            if mode > 1 { return Err(decode("系统岗位签署方式无效")); }
            mode
        } else { 0 };
        let city = request.action == qr_protocol::sign::QR_ACTION_CITY_REGISTRY_APPROVAL;
        let actor = city.then(|| identifier(&mut rest)).transpose()?;
        let cid = identifier(&mut rest)?;
        if let Some(ref actor) = actor {
            if actor == &cid || actor.split('-').next() != cid.split('-').next()
                || !actor.split('-').nth(1).is_some_and(|part| part.len() == 5 && part.starts_with("CREG"))
                || cid.split('-').nth(1).is_some_and(|part| part.starts_with("CREG"))
            {
                return Err(decode("市注册局或任免目标 CID 无效"));
            }
        }
        let federal = request.action == qr_protocol::sign::QR_ACTION_FEDERAL_REGISTRY_APPROVAL;
        let appointment = city || federal || request.action == qr_protocol::sign::QR_ACTION_INSTITUTION_APPOINTMENT_APPROVAL;
        let metadata = decode_metadata_strict(context.metadata())?;
        let pallet = metadata.pallet_by_index(if system { 15 } else { 30 })
            .filter(|pallet| !system || pallet.name() == "Manage")
            .ok_or_else(|| decode("缺少机构治理模块"))?;
        let presidential = request.action == qr_protocol::sign::QR_ACTION_PRESIDENTIAL_CONFIGURATION_APPROVAL;
        let (call_index, call_name) = match (system, appointment, presidential) {
            (true, _, _) => (mode, if mode == 0 { "lr_administrators" } else { "all_administrators" }),
            (_, true, _) => (2, "appoint_institution"),
            (_, _, true) => (7, "presidential_institution"),
            _ => (3, "configure_institution"),
        };
        let call = pallet.call_variant_by_index(call_index)
            .filter(|call| call.name == call_name)
            .ok_or_else(|| decode("当前 Runtime 缺少机构配置调用"))?;
        let field = call.fields.get(if appointment { 3 } else { 2 })
            .filter(|field| field.name.as_deref() == Some("request"))
            .ok_or_else(|| decode("当前 Runtime 的配置 ABI 不匹配"))?;
        let input = rest;
        let configuration = decode_value(&mut rest, field.ty.id, &metadata, &Cell::new(4096))?;
        let parsed = &input[..input.len() - rest.len()];
        let deadline = u64::from_le_bytes(parsed.get(parsed.len().saturating_sub(8)..)
            .and_then(|bytes| bytes.try_into().ok()).ok_or_else(|| decode("配置截止时间缺失"))?);
        let role = identifier(&mut rest)?;
        let person = identifier(&mut rest)?;
        let eligible = if system {
            role == "SYSTEM_ADINISTRATOR" || (mode == 0 && role == "LR")
        } else if city {
            matches!(role.as_str(), "CITY_REGISTRY_COMMISSIONER" | "SYSTEM_ADINISTRATOR")
        } else if federal {
            matches!(role.as_str(), "FEDERAL_REGISTRY_COMMISSIONER" | "SYSTEM_ADINISTRATOR")
        } else if presidential {
            matches!(role.as_str(), "LR" | "PRESIDENT")
        } else if appointment {
            matches!(role.as_str(), "LR" | "PRESIDENT" | "SYSTEM_ADINISTRATOR")
        } else {
            matches!(role.as_str(), "LR" | "SYSTEM_ADINISTRATOR")
        };
        if !rest.is_empty() || !eligible ||
            deadline < request.expires_at || deadline <= super::SystemQrClock.now_epoch_seconds() {
            return Err(decode("配置审批岗位、截止时间或载荷无效"));
        }
        let mode_text = if system { if mode == 0 { "法代参与的严格多数 " } else { "全体系统管理员签署 " } } else { "" };
        let call_arguments = visible_review_text(&format!("{}{cid} {role} {person} {mode_text}{configuration}",
            actor.map(|actor| format!("{actor} → ")).unwrap_or_default()));
        if call_arguments.len() > 48 * 1024 {
            return Err(decode("配置审阅文本超过安全上限"));
        }
        Ok(QrReview {
            request,
            metadata_digest: Sha256::digest(context.metadata()).into(),
            pallet_name: (if system { "Manage" } else { "Institution" }).to_owned(),
            call_name: (if system { call_name } else if city { "city_registry_appointment_approval" } else if presidential { "presidential_configuration_approval" } else if appointment { "appointment_approval" } else { "configuration_approval" }).to_owned(),
            call_arguments,
            genesis_hash: identity.genesis_hash(),
            spec_version: context.version().spec_version(),
            transaction_version: context.version().transaction_version(),
            era: (if system { "system_appointment" } else if presidential { "presidential_configuration" } else if appointment { "appointment" } else { "configuration" }).to_owned(),
            nonce: 0,
            tip: 0,
            block_hash: identity.genesis_hash(),
            mortal_birth: None,
        })
    }

    fn exact<T: Decode + Encode>(bytes: &[u8]) -> Result<T, EngineError> {
        let mut input = bytes;
        let value = T::decode(&mut input).map_err(|_| decode("交易扩展 SCALE 结构错误"))?;
        if !input.is_empty() || value.encode() != bytes {
            return Err(decode("交易扩展不是唯一规范 SCALE 编码"));
        }
        Ok(value)
    }
    fn require_empty(bytes: &[u8]) -> Result<(), EngineError> {
        if bytes.is_empty() {
            Ok(())
        } else {
            Err(decode("无数据交易扩展出现隐藏字段"))
        }
    }
    fn decode(message: &str) -> EngineError {
        EngineError::contract(ContractErrorCode::Decode, message)
    }
    fn integrity(message: &str) -> EngineError {
        EngineError::contract(ContractErrorCode::Integrity, message)
    }
    fn unsupported(message: &str) -> EngineError {
        EngineError::contract(ContractErrorCode::Unsupported, message)
    }

    /// 官方 SCALE Display 保留部分 Unicode 格式字符；统一显式呈现，防止 UI 双向重排 / The official SCALE Display retains some Unicode format characters; unified explicit presentation to prevent UI two-way rearranging
    /// 或不可见字符伪装用户确认的交易。只改变展示文本，绝不改 payload 或待签字节。 / Or invisible characters disguise the transaction confirmed by the user. Only change the display text, never change the payload or pending signature section.
    pub(crate) fn visible_review_text(text: &str) -> String {
        use std::fmt::Write;
        let mut visible = String::with_capacity(text.len());
        for character in text.chars() {
            let point = u32::from(character);
            let invisible = character.is_control()
                || matches!(point,
                0x00ad | 0x034f | 0x061c | 0x115f..=0x1160 | 0x17b4..=0x17b5 |
                0x180b..=0x180f | 0x200b..=0x200f | 0x2028..=0x202e |
                0x2060..=0x206f | 0x3164 | 0xfe00..=0xfe0f | 0xfeff | 0xffa0 |
                0xfff9..=0xfffb | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a |
                0xe0000..=0xe0fff);
            if invisible {
                let _ = write!(visible, "\\u{{{point:04x}}}");
            } else {
                visible.push(character);
            }
        }
        visible
    }

    /// 先用官方 visitor 无分配遍历，限制深度/总节点/序列长度，再交同一 scale-value 解码。 / First, use the official visitor to traverse without allocation, limit the depth/total node/sequence length, and then decode with the same scale-value.
    /// 单码字节上限不能阻止 Vec<()> 的巨量声明，因此不能只在解码后检查长度。 / The single-code byte limit cannot prevent the huge declaration of Vec<()>, so the length cannot only be checked after decoding.
    struct Limits<'a, R> {
        budget: &'a Cell<usize>,
        depth: usize,
        resolver: PhantomData<R>,
    }
    impl<'a, R> Limits<'a, R> {
        fn child(&self) -> Result<Self, DecodeError> {
            if self.depth >= 32 || self.budget.get() == 0 {
                return Err(DecodeError::CodecError("二维码 SCALE 资源上限".into()));
            }
            self.budget.set(self.budget.get() - 1);
            Ok(Self {
                budget: self.budget,
                depth: self.depth + 1,
                resolver: PhantomData,
            })
        }
    }
    macro_rules! bounded_items {
        ($method:ident, $kind:ident) => {
            fn $method<'scale, 'info>(
                self,
                value: &mut visitor::types::$kind<'scale, 'info, R>,
                _: R::TypeId,
            ) -> Result<Self::Value<'scale, 'info>, Self::Error> {
                let count = value.remaining();
                if count > 4096 {
                    return Err(DecodeError::CodecError("二维码 SCALE 序列上限".into()));
                }
                // Tuple::remaining 在现有官方版本返回总字段数，不能以它作为循环终止状态。 / Tuple::remaining returns the total number of fields in the existing official version, and it cannot be used as a loop termination state.
                for _ in 0..count {
                    value
                        .decode_item(self.child()?)
                        .ok_or_else(|| DecodeError::CodecError("二维码 SCALE 容器边界无效".into()))??;
                }
                Ok(())
            }
        };
    }
    impl<R: TypeResolver> Visitor for Limits<'_, R> {
        type Value<'scale, 'info> = ();
        type Error = DecodeError;
        type TypeResolver = R;
        fn visit_unexpected<'scale, 'info>(
            self,
            _: Unexpected,
        ) -> Result<Self::Value<'scale, 'info>, Self::Error> {
            Ok(())
        }
        bounded_items!(visit_sequence, Sequence);
        bounded_items!(visit_array, Array);
        bounded_items!(visit_tuple, Tuple);
        bounded_items!(visit_composite, Composite);
        fn visit_variant<'scale, 'info>(
            self,
            value: &mut visitor::types::Variant<'scale, 'info, R>,
            id: R::TypeId,
        ) -> Result<Self::Value<'scale, 'info>, Self::Error> {
            self.visit_composite(value.fields(), id)
        }
        fn visit_str<'scale, 'info>(
            self,
            value: &mut visitor::types::Str<'scale>,
            _: R::TypeId,
        ) -> Result<Self::Value<'scale, 'info>, Self::Error> {
            value.as_str()?;
            Ok(())
        }
        fn visit_bitsequence<'scale, 'info>(
            self,
            value: &mut visitor::types::BitSequence<'scale>,
            _: R::TypeId,
        ) -> Result<Self::Value<'scale, 'info>, Self::Error> {
            let mut count = 0;
            for bit in value.decode()? {
                bit?;
                count += 1;
                if count > 4096 {
                    return Err(DecodeError::CodecError("二维码位序列上限".into()));
                }
            }
            Ok(())
        }
    }

    fn decode_value(
        cursor: &mut &[u8],
        type_id: u32,
        metadata: &Metadata,
        budget: &Cell<usize>,
    ) -> Result<Value<u32>, EngineError> {
        let original = *cursor;
        if budget.get() == 0 {
            return Err(decode("二维码 SCALE 总节点上限"));
        }
        budget.set(budget.get() - 1);
        let mut preflight = original;
        visitor::decode_with_visitor(
            &mut preflight,
            type_id,
            metadata.types(),
            Limits {
                budget,
                depth: 0,
                resolver: PhantomData,
            },
        )
        .map_err(|_| decode("二维码 SCALE 结构或资源上限无效"))?;
        let value = scale_value::scale::decode_as_type(cursor, type_id, metadata.types())
            .map_err(|_| decode("二维码 SCALE 解码失败"))?;
        if *cursor != preflight {
            return Err(decode("二维码 SCALE 两次消费边界不一致"));
        }
        let mut canonical = Vec::new();
        scale_value::scale::encode_as_type(&value, type_id, metadata.types(), &mut canonical)
            .map_err(|_| decode("二维码 SCALE 重编码失败"))?;
        if canonical != original[..original.len() - cursor.len()] {
            return Err(decode("二维码 SCALE 编码非规范"));
        }
        Ok(value)
    }
}

#[allow(unsafe_code)]
pub mod abi {
    //! QR_V1 的唯一公开解析、审阅和安全签名 ABI；平台只展示公开事实和取得用户确认。 / The unique public analysis, review and security signature of QR_V1 ABI; the platform only displays public facts and obtains user confirmation.

    // 无账户、无密钥的公开文本编解码器；每个调用方持有自己的独立传输句柄。 / Public text codec without account and key; each caller holds its own independent transmission handle.
    qr_protocol::export_transport!(citizensdk_qr_transport_open, citizensdk_qr_transport_step, citizensdk_qr_transport_close);

    #[cfg(feature = "qr")]
    mod enabled {
        use crate::abi::copy_to_host;
        use crate::abi::copy_view;
        use crate::abi::error::FfiError;
        use crate::abi::error::FfiResult;
        use crate::abi::ffi_status;

        use crate::abi::ownership;
        use crate::abi::ownership::ExternalSigningPending;
        use crate::abi::ownership::ResultPayload;
        use crate::abi::requests;
        use crate::abi::require_output;
        use crate::abi::value::CitizenSdkAccountId;
        use crate::abi::value::CitizenSdkBytesView;
        use crate::abi::value::CitizenSdkErrorCode;
        use crate::abi::value::CitizenSdkHandle;
        use crate::abi::value::CitizenSdkRequestId;
        use crate::abi::value::CitizenSdkResultHandle;
        use crate::{
            qr::{parse, AccountIdCode, QrCode, QrError, QrErrorCode, SignRequest, SignResponse, MAX_QR_JSON_BYTES},
            qr::session::{QrClock, QrSessionStore, SystemQrClock},
        };
        use crate::runtime::Runtime;
        use crate::{
            chain::AccountId32,
            error::ContractErrorCode,
            sign::{SigningCompletion, SigningIntent},
            capability::Modules,
        };
        use crate::error::EngineError;
        use futures_util::FutureExt;
        use {
            std::collections::{HashMap, HashSet},
            std::ptr,
            std::sync::atomic::{AtomicBool, Ordering},
            std::sync::{Arc, Mutex, MutexGuard, OnceLock},
        };

        type Sessions = QrSessionStore<SystemQrClock>;
        #[derive(Default)]
        struct OwnerSessions {
            outbound: Option<Sessions>,
            decoder: Option<qr_protocol::transport::Decoder>,
            last_frame: Option<(String, String)>,
            frame_started: Option<std::time::Instant>,
            // 通用签名、低层QR会话与钱包修改各自绑定所有权， / General signature, low-level QR session and wallet modify their respective binding ownership,
            // 任何公开consume入口都不能跨流程解释其它会话。 / Any public consumption entrance cannot explain other sessions across processes.
            generic_signing: HashSet<String>,
            // 已接纳的签名 request_id 在期限内不再签第二次，即使调用方重新审阅同一个二维码。 / The accepted signature request_id will not be signed twice within the time limit, even if the caller reviews the same QR code again.
            signing: HashMap<String, u64>,
        }
        static SESSIONS: OnceLock<Mutex<HashMap<CitizenSdkHandle, OwnerSessions>>> = OnceLock::new();

        /// 只读审阅数据加一次性原子领取；结果释放不会丢弃已经被签名作业持有的原始请求。 / Read-only review data plus one-time atomic collection; the release of results will not discard the original request that has been held by the signed operation.
        #[derive(Debug)]
        pub(crate) struct QrReviewResult {
            pub(crate) json: String,
            request: SignRequest,
            claimed: AtomicBool,
            #[cfg(feature = "chain")]
            review: crate::qr::review::QrReview,
        }

        fn lock_sessions() -> FfiResult<MutexGuard<'static, HashMap<CitizenSdkHandle, OwnerSessions>>> {
            SESSIONS
                .get_or_init(|| Mutex::new(HashMap::new()))
                .lock()
                .map_err(|_| FfiError::internal("二维码会话状态已损坏"))
        }
        fn runtime_with(handle: CitizenSdkHandle, modules: u32) -> FfiResult<Arc<Runtime>> {
            let runtime = crate::abi::ownership::get_instance(handle)?;
            if !runtime.has_modules(modules) {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "实例没有所需二维码、链或签名模块",
                ));
            }
            Ok(runtime)
        }
        unsafe fn qr_text(view: CitizenSdkBytesView, name: &str) -> FfiResult<String> {
            let bytes = copy_view(view, name, MAX_QR_JSON_BYTES)?;
            String::from_utf8(bytes).map_err(|_| FfiError::invalid("二维码文本必须是 UTF-8"))
        }
        fn map_qr_error(error: QrError) -> FfiError {
            let code = match error.code() {
                QrErrorCode::InvalidFormat | QrErrorCode::InvalidField => CitizenSdkErrorCode::Decode,
                QrErrorCode::UnsupportedKind => CitizenSdkErrorCode::Unsupported,
                QrErrorCode::Expired => CitizenSdkErrorCode::Timeout,
                QrErrorCode::MismatchedRequest
                | QrErrorCode::MismatchedAccount
                | QrErrorCode::AlreadyConsumed => CitizenSdkErrorCode::Conflict,
                QrErrorCode::InvalidSignature => CitizenSdkErrorCode::Integrity,
                QrErrorCode::CapacityExceeded => CitizenSdkErrorCode::InvalidArgument,
                QrErrorCode::EntropyUnavailable | QrErrorCode::ClockUnavailable => {
                    CitizenSdkErrorCode::Unavailable
                }
            };
            FfiError::new(code, error.message())
        }
        fn encode_json(value: &serde_json::Value) -> FfiResult<String> {
            let json = serde_json::to_string(value)
                .map_err(|_| FfiError::internal("二维码公开事实无法编码"))?;
            if json.len() > MAX_QR_JSON_BYTES {
                return Err(FfiError::invalid("二维码公开事实超过 64 KiB"));
            }
            Ok(json)
        }
        fn current_request(text: &str) -> FfiResult<SignRequest> {
            match parse(text).map_err(map_qr_error)? {
                QrCode::SignRequest(request) => {
                    request.require_signer().map_err(map_qr_error)?;
                    Ok(request)
                }
                _ => Err(FfiError::invalid("二维码不是签名请求")),
            }
        }
        fn ensure_current(request: &SignRequest, cancelled: &AtomicBool) -> Result<(), EngineError> {
            if cancelled.load(Ordering::SeqCst) {
                return Err(EngineError::Cancelled);
            }
            let now = SystemQrClock.now_epoch_seconds();
            if now == 0 {
                return Err(EngineError::contract(
                    ContractErrorCode::Unavailable,
                    "系统时钟不可用",
                ));
            }
            if request.expires_at <= now {
                return Err(EngineError::contract(
                    ContractErrorCode::Timeout,
                    "二维码请求已过期",
                ));
            }
            Ok(())
        }

        fn claim_signing_request(
            handle: CitizenSdkHandle,
            request: &SignRequest,
            claimed: &AtomicBool,
        ) -> FfiResult<()> {
            ensure_current(request, &AtomicBool::new(false))?;
            if claimed
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Conflict,
                    "审阅结果已经领取",
                ));
            }
            let claim = (|| {
                let mut registry = lock_sessions()?;
                let owner = registry.entry(handle).or_default();
                let now = SystemQrClock.now_epoch_seconds();
                owner.signing.retain(|_, expires| *expires > now);
                if owner.signing.contains_key(&request.request_id) {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Conflict,
                        "该二维码请求已经接纳签名",
                    ));
                }
                if owner.signing.len() >= 64 {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Busy,
                        "二维码签名会话超过上限",
                    ));
                }
                owner
                    .signing
                    .insert(request.request_id.clone(), request.expires_at);
                Ok(())
            })();
            if claim.is_err() {
                claimed.store(false, Ordering::SeqCst);
            }
            claim
        }
        fn hex(bytes: &[u8]) -> String {
            use std::fmt::Write;
            let mut text = String::with_capacity(2 + bytes.len() * 2);
            text.push_str("0x");
            for byte in bytes {
                let _ = write!(text, "{byte:02x}");
            }
            text
        }

        /// 取消只发出撤销信号，然后实际排空同一个 future；不会 drop 借用宿主缓冲的认证。 / Cancellation sends only a revocation signal and then actually drains the same future; do not drop authentication borrowing host buffers.
        async fn drain_cancel<F, T>(
            work: F,
            cancellation: requests::RequestCancellation,
            cancelled: Arc<AtomicBool>,
        ) -> FfiResult<T>
        where
            F: std::future::Future<Output = FfiResult<T>>,
        {
            let work = work.fuse();
            let cancellation = cancellation.fuse();
            futures_util::pin_mut!(work, cancellation);
            futures_util::select_biased! {
                _ = cancellation => {
                    cancelled.store(true, Ordering::SeqCst);
                    let _ = work.await;
                    Err(FfiError::new(CitizenSdkErrorCode::Cancelled, "二维码操作已取消且认证已排空"))
                },
                result = work => result,
            }
        }
        pub(crate) fn drop_sessions_for_owner(handle: CitizenSdkHandle) {
            if let Ok(mut registry) = lock_sessions() {
                registry.remove(&handle);
            }
        }

        /// 为一个已验证的通用签名意图创建QR_V1适配器投影。 / Create the QR_V1 adapter projection for one already validated generic signing intent.
        pub(crate) fn create_external_qr_session(
            handle: CitizenSdkHandle,
            action: u16,
            intent: &SigningIntent,
            ttl_seconds: u64,
        ) -> FfiResult<ExternalSigningPending> {
            let mut registry = lock_sessions()?;
            let owner = registry.entry(handle).or_default();
            let store = owner
                .outbound
                .get_or_insert_with(|| QrSessionStore::new(SystemQrClock));
            let request = store
                .create_with_transform(
                    action,
                    intent.account_id(),
                    intent.payload().to_vec(),
                    intent.transform().clone(),
                    ttl_seconds,
                )
                .map_err(map_qr_error)?;
            let encoded = match request.encode().map_err(map_qr_error) {
                Ok(value) => value,
                Err(error) => {
                    store.cancel(&request.request_id);
                    return Err(error);
                }
            };
            owner.generic_signing.insert(request.request_id.clone());
            Ok(ExternalSigningPending {
                account_id: intent.account_id(),
                payload_hash: intent.payload_hash().map_err(FfiError::from)?,
                expires_at: request.expires_at,
                session_id: request.request_id,
                transport_request: encoded,
            })
        }

        /// 仅从此SDK实例中验证和使用统一的通用签名会话。 / Verify and consume only a unified generic signing session from this SDK instance.
        pub(crate) fn consume_external_qr_session(
            handle: CitizenSdkHandle,
            session_id: &str,
            response_text: &str,
        ) -> FfiResult<SigningCompletion> {
            let QrCode::SignResponse(response) = parse(response_text).map_err(map_qr_error)? else {
                return Err(FfiError::invalid("external response 不是 QR_V1 签名响应"));
            };
            if response.request_id != session_id {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Conflict,
                    "external response 与 session_id 不一致",
                ));
            }
            let mut registry = lock_sessions()?;
            let owner = registry.get_mut(&handle).ok_or_else(|| {
                FfiError::new(CitizenSdkErrorCode::Conflict, "没有当前实例的签名会话")
            })?;
            if !owner.generic_signing.contains(session_id) {
                return Err(FfiError::new(
                    CitizenSdkErrorCode::Conflict,
                    "会话不属于通用 external signing 流程",
                ));
            }
            let store = owner.outbound.as_mut().ok_or_else(|| {
                FfiError::new(CitizenSdkErrorCode::Conflict, "没有对应二维码请求会话")
            })?;
            let (request, signature) = store
                .verify_and_consume_response(&response)
                .map_err(map_qr_error)?;
            owner.generic_signing.remove(session_id);
            Ok(SigningCompletion::new(
                request.require_signer().map_err(map_qr_error)?,
                crate::chain::Hash32::from_bytes(
                    crate::sign::blake2_256(request.offbank_login_message().map_err(map_qr_error)?.as_deref().unwrap_or(&request.review_payload)).map_err(FfiError::from)?,
                ),
                signature,
            ))
        }

        /// 只核原实例未消费请求的真实期限；错误响应不能借自己的期限销毁有效会话。 / Only check the real period of the original instance that has not consumed the request; the error response cannot destroy the valid session with its own time limit.
        pub(crate) fn external_qr_session_pending(
            handle: CitizenSdkHandle,
            session_id: &str,
        ) -> FfiResult<bool> {
            let registry = lock_sessions()?;
            let Some(owner) = registry.get(&handle) else {
                return Ok(false);
            };
            if !owner.generic_signing.contains(session_id) {
                return Ok(false);
            }
            match owner.outbound.as_ref() {
                Some(store) => store.is_pending(session_id).map_err(map_qr_error),
                None => Ok(false),
            }
        }

        pub(crate) fn cancel_unified_signing_session(
            handle: CitizenSdkHandle,
            session_id: &str,
        ) -> FfiResult<bool> {
            let mut registry = lock_sessions()?;
            let Some(owner) = registry.get_mut(&handle) else {
                return Ok(false);
            };
            let known = owner.generic_signing.remove(session_id);
            if !known {
                return Ok(false);
            }
            Ok(owner
                .outbound
                .as_mut()
                .is_some_and(|store| store.cancel(session_id)))
        }

        fn receive_transport(owner: &mut OwnerSessions, raw: String) -> FfiResult<String> {
            let received = owner.decoder.get_or_insert_with(Default::default)
                .receive(&raw).map_err(FfiError::invalid)?;
            owner.frame_started = Some(std::time::Instant::now());
            match received.text {
                Some(text) => { owner.decoder = None; owner.last_frame = Some((raw, text.clone())); Ok(text) }
                None => Err(FfiError::new(CitizenSdkErrorCode::Busy, "QR frames pending")),
            }
        }

        /// 只清理图库及显式文本接收的残片，不取消出站请求，不消费签名授权。 / Only clean up the fragments received by the library and explicit text, do not cancel the outbound request, and do not consume the signature authorization.
        #[no_mangle]
        pub extern "C" fn citizensdk_qr_reset_scan(handle: CitizenSdkHandle) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                if let Some(owner) = lock_sessions()?.get_mut(&handle) {
                    owner.decoder = None;
                    owner.last_frame = None;
                    owner.frame_started = None;
                }
                Ok(())
            })
        }

        /// # # 安全要求 / Safety
        /// 输入及输出缓冲区必须满足公开C头声明；分片恢复不产生认证或签名。 / Input and output buffers must meet the public C header declaration; fragmented recovery does not generate authentication or signature.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_parse(
            handle: CitizenSdkHandle,
            text: CitizenSdkBytesView,
            purpose: u32,
            output: *mut u8,
            output_capacity: u64,
            out_required: *mut u64,
        ) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                let purpose = if purpose == 0 {
                    None
                } else {
                    Some(crate::qr::QrScanPurpose::try_from(purpose).map_err(map_qr_error)?)
                };
                let raw = qr_text(text, "qr text")?;
                let raw = if raw.get(..3).is_some_and(|prefix| prefix.eq_ignore_ascii_case("ur:")) {
                    let mut registry = lock_sessions()?;
                    let owner = registry.entry(handle).or_default();
                    if owner.frame_started.is_none_or(|start| start.elapsed().as_millis() >= u128::from(qr_protocol::transport::IDLE_MS)) {
                        owner.decoder = None; owner.last_frame = None;
                        owner.frame_started = Some(std::time::Instant::now());
                    }
                    if let Some((frame, text)) = &owner.last_frame {
                        if frame == &raw { text.clone() }
                        else { owner.last_frame = None; receive_transport(owner, raw)? }
                    } else { receive_transport(owner, raw)? }
                } else { raw };
                let code = parse(&raw).map_err(map_qr_error)?;
                if purpose.is_some_and(|purpose| !code.permits(purpose)) {
                    return Err(FfiError::invalid("二维码用途不符"));
                }
                let json = encode_json(&code.normalized().map_err(map_qr_error)?)?;
                copy_to_host(json.as_bytes(), output, output_capacity, out_required)
            })
        }

        /// # # 安全要求 / Safety
        /// `signer_account_id` 必须指向可读账户；`review_payload` 必须在调用期间可读； / `signer_account_id` must point to a readable account; `review_payload` must be readable during the call;
        /// `out_required` 及按容量提供的 `output` 必须指向有效可写内存。 / `out_required` and `output` provided by capacity must point to valid writable memory.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_create_sign_request(
            handle: CitizenSdkHandle,
            action: u16,
            signer_account_id: *const CitizenSdkAccountId,
            review_payload: CitizenSdkBytesView,
            ttl_seconds: u64,
            output: *mut u8,
            output_capacity: u64,
            out_required: *mut u64,
        ) -> i32 {
            ffi_status(|| {
                let _runtime = runtime_with(handle, Modules::QR)?;
                if signer_account_id.is_null() {
                    return Err(FfiError::invalid("signer_account_id 不能为空"));
                }
                if !(1..=qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS).contains(&ttl_seconds) {
                    return Err(FfiError::invalid("二维码签名期限超出协议允许范围"));
                }
                let account_id = ptr::read(signer_account_id);
                let payload = copy_view(review_payload, "review_payload", MAX_QR_JSON_BYTES)?;
                let is_payout = action == qr_protocol::sign::QR_ACTION_CITIZENPAY_PAYOUT_APPROVAL;
                let institution_domain = crate::qr::institution_approval_domain(action);
                let mandate = if crate::sign::is_mandate(action) {
                    let now = crate::sign::mandate_clock().map_err(FfiError::invalid)?;
                    let (prefix, deadline) = crate::sign::mandate_domain(action, &payload,
                        &account_id.bytes, _runtime.engine().genesis_hash()?.as_bytes(), now)
                        .map_err(FfiError::invalid)?;
                    Some((prefix, (deadline / 1000).min(now / 1000 + ttl_seconds)))
                } else { None };
                let mut signed_deadline = None;
                if is_payout {
                    #[cfg(feature = "chain")]
                    {
                        use crate::citizenpay::{Action, Request, Response};
                        let genesis = _runtime.engine().genesis_hash()?;
                        let request = Request {
                            genesis_hash: format!("0x{}", hex::encode(genesis.as_bytes())),
                            action: Action::PayoutApprovalReview {
                                wallet: format!("0x{}", hex::encode(account_id.bytes)),
                                scale: format!("0x{}", hex::encode(&payload)),
                            },
                        };
                        let Response::Finalized(value) = _runtime.drive(_runtime.engine().citizenpay(request))?? else {
                            return Err(FfiError::internal("Invalid payout approval review result"));
                        };
                        let expires = value["value"]["validUntilMs"].as_u64()
                            .ok_or_else(|| FfiError::internal("Missing payout approval expiry"))? / 1000;
                        signed_deadline = Some(expires);
                    }
                    #[cfg(not(feature = "chain"))]
                    return Err(FfiError::new(CitizenSdkErrorCode::Unsupported, "Payout approval requires verified chain"));
                }
                let mut registry = lock_sessions()?;
                let owner = registry.entry(handle).or_default();
                let store = owner
                    .outbound
                    .get_or_insert_with(|| QrSessionStore::new(SystemQrClock));
                let account = AccountId32::from_bytes(account_id.bytes);
                let request = if let Some((prefix, expires)) = mandate {
                    store.create_with_transform_until(action, account, payload,
                        crate::sign::SigningTransform::Blake2Domain(prefix.to_vec()), expires)
                } else if is_payout || institution_domain.is_some() {
                    let prefix = if let Some(domain) = institution_domain {
                        domain.to_vec()
                    } else {
                        qr_protocol::sign::binary_domain_prefix(qr_protocol::sign::OP_SIGN_CITIZENPAY_PAYOUT).to_vec()
                    };
                    let transform = crate::sign::SigningTransform::Blake2Domain(prefix);
                    match signed_deadline {
                        Some(expires_at) => store.create_with_transform_until(
                            action, account, payload, transform, expires_at,
                        ),
                        None => store.create_with_transform(
                            action, account, payload, transform, ttl_seconds,
                        ),
                    }
                } else {
                    store.create(action, account, payload, ttl_seconds)
                }.map_err(map_qr_error)?;
                let encoded = request.encode().map_err(map_qr_error)?;
                let query_only = output.is_null() && output_capacity == 0;
                let copied = copy_to_host(encoded.as_bytes(), output, output_capacity, out_required);
                // 长度查询/缓冲错误不留下消费者未收到的会话。 / The length query/buffer error does not leave the session that the consumer has not received.
                if query_only || copied.is_err() {
                    store.cancel(&request.request_id);
                }
                copied
            })
        }

        /// # # 安全要求 / Safety
        /// `text` 必须在同步复制期间可读，`out_request_id` 必须指向可写请求编号。 / `text` must be readable during synchronous replication, and `out_request_id` must point to the writable request number.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_review_qr_sign_request(
            handle: CitizenSdkHandle,
            text: CitizenSdkBytesView,
            out_request_id: *mut CitizenSdkRequestId,
        ) -> i32 {
            ffi_status(|| {
                let runtime = runtime_with(handle, Modules::QR | Modules::CHAIN)?;
                require_output(out_request_id, "out_request_id")?;
                let request = current_request(&qr_text(text, "sign request")?)?;
                #[cfg(not(feature = "chain"))]
                {
                    let _ = (runtime, request);
                    Err(FfiError::new(
                        CitizenSdkErrorCode::Unsupported,
                        "当前构建不包含链审阅",
                    ))
                }
                #[cfg(feature = "chain")]
                {
                    let id = requests::accept(runtime, true, move |runtime, _, cancellation| {
                        let cancelled = Arc::new(AtomicBool::new(false));
                        let token = Arc::clone(&cancelled);
                        let work = async {
                            ensure_current(&request, &token)?;
                            runtime.refresh_chain_readiness()?;
                            let review = runtime
                                .engine()
                                .review_qr_sign_request(request.clone())
                                .await?;
                            ensure_current(&request, &token)?;
                            let mut value = QrCode::SignRequest(request.clone())
                                .normalized()
                                .map_err(map_qr_error)?;
                            value["pallet_name"] = review.pallet_name().into();
                            value["call_name"] = review.call_name().into();
                            value["call_arguments"] = review.call_arguments().into();
                            value["genesis_hash"] = hex(review.genesis_hash().as_bytes()).into();
                            value["spec_version"] = review.spec_version().into();
                            value["transaction_version"] = review.transaction_version().into();
                            value["era"] = review.era().into();
                            value["nonce"] = review.nonce().to_string().into();
                            value["tip"] = review.tip().to_string().into();
                            value["block_hash"] = hex(review.block_hash().as_bytes()).into();
                            Ok(ResultPayload::QrReview(Arc::new(QrReviewResult {
                                json: encode_json(&value)?,
                                request,
                                claimed: AtomicBool::new(false),
                                review,
                            })))
                        };
                        runtime.drive(drain_cancel(
                            work,
                            cancellation.ok_or_else(|| FfiError::internal("二维码取消通道缺失"))?,
                            cancelled,
                        ))?
                    })?;
                    ptr::write(out_request_id, id);
                    Ok(())
                }
            })
        }

        /// # # 安全要求 / Safety
        /// `review_result` 必须是当前实例仍持有的结果句柄，`out_request_id` 必须可写。 / `review_result` must be the result handle still held by the current instance, and `out_request_id` must be writable.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_sign_qr_request(
            handle: CitizenSdkHandle,
            review_result: CitizenSdkResultHandle,
            out_request_id: *mut CitizenSdkRequestId,
        ) -> i32 {
            ffi_status(|| {
                let runtime = runtime_with(handle, Modules::QR | Modules::SIGNING | Modules::CHAIN)?;
                require_output(out_request_id, "out_request_id")?;
                let owned = ownership::get(review_result)?;
                if owned.owner != handle || owned.code != CitizenSdkErrorCode::Ok {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Conflict,
                        "审阅结果不属于当前实例",
                    ));
                }
                let ResultPayload::QrReview(review) = owned.payload else {
                    return Err(FfiError::invalid("结果不是 QR 审阅"));
                };
                ensure_current(&review.request, &AtomicBool::new(false))?;
                #[cfg(not(all(feature = "chain", feature = "signing")))]
                {
                    let _ = (runtime, review);
                    Err(FfiError::new(
                        CitizenSdkErrorCode::Unsupported,
                        "当前构建不包含链扫码签名",
                    ))
                }
                #[cfg(all(feature = "chain", feature = "signing"))]
                {
                    claim_signing_request(handle, &review.request, &review.claimed)?;
                    let job_review = Arc::clone(&review);
                    let accepted = requests::accept(runtime, true, move |runtime, _, cancellation| {
                        let cancelled = Arc::new(AtomicBool::new(false));
                        let token = Arc::clone(&cancelled);
                        let work = async {
                            ensure_current(&job_review.request, &token)?;
                            runtime.refresh_provider_capabilities()?;
                            let signature = runtime
                                .engine()
                                .sign_qr_review(job_review.review.clone(), || {
                                    ensure_current(&job_review.request, &token)
                                })
                                .await?;
                            ensure_current(&job_review.request, &token)?;
                            let response = SignResponse {
                                current_account: None,
                                request_id: job_review.request.request_id.clone(),
                                expires_at: job_review.request.expires_at,
                                signer_account_id: job_review
                                    .request
                                    .require_signer()
                                    .map_err(map_qr_error)?,
                                signature,
                            };
                            let mut value = QrCode::SignResponse(response)
                                .normalized()
                                .map_err(map_qr_error)?;
                            value["sign_request"] =
                                job_review.request.encode().map_err(map_qr_error)?.into();
                            Ok(ResultPayload::QrSigned(encode_json(&value)?))
                        };
                        runtime.drive(drain_cancel(
                            work,
                            cancellation.ok_or_else(|| FfiError::internal("二维码取消通道缺失"))?,
                            cancelled,
                        ))?
                    });
                    match accepted {
                        Ok(id) => {
                            ptr::write(out_request_id, id);
                            Ok(())
                        }
                        Err(error) => {
                            // 队列拒绝代表没有开始作业，可以准确撤销此一次领取；不回滚已开始的认证。 / Queue rejection means work never started, so this one claim can be revoked precisely; do not roll back authentication that has already started.
                            if let Ok(mut registry) = lock_sessions() {
                                if let Some(owner) = registry.get_mut(&handle) {
                                    owner.signing.remove(&review.request.request_id);
                                }
                            }
                            review.claimed.store(false, Ordering::SeqCst);
                            Err(error)
                        }
                    }
                }
            })
        }

        /// # # 安全要求 / Safety
        /// `out_required` 必须可写；`output` 非空时必须可写 `output_capacity` 字节。 / `out_required` must be wrable; `output_capacity` must be wrable when `output` is not empty.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_result_copy_qr(
            result: CitizenSdkResultHandle,
            output: *mut u8,
            output_capacity: u64,
            out_required: *mut u64,
        ) -> i32 {
            ffi_status(|| {
                let result = ownership::get(result)?;
                if result.code != CitizenSdkErrorCode::Ok {
                    return Err(FfiError::new(result.code, result.message));
                }
                let text = match result.payload {
                    ResultPayload::QrReview(review) => review.json.clone(),
                    ResultPayload::QrSigned(json) => json,
                    _ => return Err(FfiError::invalid("结果不是二维码公开事实")),
                };
                copy_to_host(text.as_bytes(), output, output_capacity, out_required)
            })
        }

        /// 同实例非消费预检；持有原会话锁至验签结束，不接收调用方替换的transform。 / Non-consumption pre-inspection of the same instance; hold the original session lock until the end of signature verification, and do not receive the transform replaced by the caller.
        /// # # 安全要求 / Safety
        /// 两个输入视图仅在本次调用借用，必须指向各自长度内可读的UTF-8。 / The two input views are only borrowed in this call and must point to the readable UTF-8 within their respective lengths.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_validate_sign_response(
            handle: CitizenSdkHandle,
            session_id: CitizenSdkBytesView,
            text: CitizenSdkBytesView,
        ) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                let session_id = String::from_utf8(copy_view(session_id, "session_id", 128)?)
                    .map_err(|_| FfiError::invalid("session_id必须是UTF-8"))?;
                if session_id.is_empty() {
                    return Err(FfiError::invalid("session_id不能为空"));
                }
                let QrCode::SignResponse(response) =
                    parse(&qr_text(text, "sign response")?).map_err(map_qr_error)?
                else {
                    return Err(FfiError::invalid("二维码不是签名响应"));
                };
                if response.request_id != session_id {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Conflict,
                        "响应与当前会话不一致",
                    ));
                }
                let registry = lock_sessions()?;
                let store = registry
                    .get(&handle)
                    .and_then(|owner| owner.outbound.as_ref())
                    .ok_or_else(|| {
                        FfiError::new(CitizenSdkErrorCode::Conflict, "没有本实例请求会话")
                    })?;
                store.verify_response(&response).map_err(map_qr_error)?;
                Ok(())
            })
        }

        /// # # 安全要求 / Safety
        /// `text` 必须在调用期间可读，`out_signature` 必须至少可写 64 字节。 / `text` must be readable during the call, and `out_signature` must be able to write at least 64 bytes.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_consume_sign_response(
            handle: CitizenSdkHandle,
            text: CitizenSdkBytesView,
            out_signature: *mut u8,
        ) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                require_output(out_signature, "out_signature")?;
                let QrCode::SignResponse(response) =
                    parse(&qr_text(text, "sign response")?).map_err(map_qr_error)?
                else {
                    return Err(FfiError::invalid("二维码不是签名响应"));
                };
                let mut registry = lock_sessions()?;
                let owner = registry.get_mut(&handle).ok_or_else(|| {
                    FfiError::new(CitizenSdkErrorCode::Conflict, "没有对应二维码请求会话")
                })?;
                let store = owner.outbound.as_mut().ok_or_else(|| {
                    FfiError::new(CitizenSdkErrorCode::Conflict, "没有对应二维码请求会话")
                })?;
                if response.signature.algorithm() != 1 { return Err(FfiError::invalid("PQ response requires bounded signature getter")) }
                // 软件验签无宿主 await，短锁确保先验证、后消费、最后输出的原子顺序。 / Software signature verification has no host await, and the short lock ensures the atomic order of verification first, consumption later, and final output.
                let (_, signature) = store
                    .verify_and_consume_response(&response)
                    .map_err(map_qr_error)?;
                ptr::copy_nonoverlapping(signature.as_bytes().as_ptr(), out_signature, 64);
                Ok(())
            })
        }

        /// # 安全要求 / # Safety requirements
        /// 输入与输出缓冲区须在各自声明的长度内有效。 / Input and output buffers must be valid within the length of their respective declarations.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_consume_sign_response_bytes(handle: CitizenSdkHandle, text: CitizenSdkBytesView, buffer: *mut u8, capacity: u64, required: *mut u64) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                let QrCode::SignResponse(response) = parse(&qr_text(text, "sign response")?).map_err(map_qr_error)? else { return Err(FfiError::invalid("not a sign response")) };
                let mut registry = lock_sessions()?;
                let owner = registry.get_mut(&handle).ok_or_else(|| FfiError::invalid("missing QR session"))?;
                if owner.generic_signing.contains(&response.request_id) { return Err(FfiError::invalid("session has a dedicated completion route")) }
                let store = owner.outbound.as_mut().ok_or_else(|| FfiError::invalid("missing QR session"))?;
                let (_, signature) = store.verify_response(&response).map_err(map_qr_error)?;
                let bytes = signature.to_wire();
                copy_to_host(&bytes, buffer, capacity, required)?;
                if !buffer.is_null() { store.consume_verified(&response.request_id).map_err(map_qr_error)?; }
                Ok(())
            })
        }

        /// # # 安全要求 / Safety
        /// `request_id` 必须在调用期间可读，`out_cancelled` 必须至少可写 1 字节。 / `request_id` must be readable during the call, and `out_cancelled` must be able to write at least 1 byte.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_cancel_sign_request(
            handle: CitizenSdkHandle,
            request_id: CitizenSdkBytesView,
            out_cancelled: *mut u8,
        ) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                require_output(out_cancelled, "out_cancelled")?;
                let request_id = String::from_utf8(copy_view(request_id, "request_id", 128)?)
                    .map_err(|_| FfiError::invalid("request_id 必须是 UTF-8"))?;
                let cancelled = lock_sessions()?
                    .get_mut(&handle)
                    .and_then(|owner| owner.outbound.as_mut())
                    .is_some_and(|store| store.cancel(&request_id));
                ptr::write(out_cancelled, u8::from(cancelled));
                Ok(())
            })
        }

        /// # # 安全要求 / Safety
        /// `account_id` 必须指向可读账户；`out_required` 及按容量提供的 `output` / `account_id` must point to a readable account; `out_required` and `output` provided by capacity
        /// 必须指向有效可写内存。 / It must point to valid writeable memory.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_encode_account_id(
            handle: CitizenSdkHandle,
            account_id: *const CitizenSdkAccountId,
            output: *mut u8,
            output_capacity: u64,
            out_required: *mut u64,
        ) -> i32 {
            ffi_status(|| {
                runtime_with(handle, Modules::QR)?;
                if account_id.is_null() {
                    return Err(FfiError::invalid("account_id 不能为空"));
                }
                let text = AccountIdCode {
                    account_id: AccountId32::from_bytes(ptr::read(account_id).bytes),
                }
                .encode()
                .map_err(map_qr_error)?;
                copy_to_host(text.as_bytes(), output, output_capacity, out_required)
            })
        }

        /// 只调用同一Rust QR编码器；显式expires_at不因绑定往返重新计算。 / Only call the same Rust QR encoder; explicit expires_at is not recalculated by binding round-trip.
        /// # # 安全要求 / Safety
        /// 输入及按容量提供的输出必须在本同步调用内有效。 / Input and output provided by capacity must be valid in this synchronous call.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_encode_document(
            handle: CitizenSdkHandle,
            input_json: CitizenSdkBytesView,
            buffer: *mut u8,
            capacity: u64,
            out_required: *mut u64,
        ) -> i32 {
            ffi_status(|| {
                let _runtime = runtime_with(handle, Modules::QR)?;
                let input = String::from_utf8(copy_view(input_json, "QR content", crate::qr::MAX_QR_PROJECTION_BYTES)?)
                    .map_err(|_| FfiError::invalid("二维码编码输入必须是UTF8"))?;
                let value = crate::qr::encode_document(&input).map_err(map_qr_error)?;
                let json = encode_json(&value)?;
                copy_to_host(json.as_bytes(), buffer, capacity, out_required)
            })
        }

        /// 模板准备只返回公开字节与原因，不做签名、链查询或资格授权。 / The template preparation only returns public bytes and reasons, and does not do signatures, chain queries or qualification authorizations.
        /// # # 安全要求 / Safety
        /// 输入及按容量提供的输出必须在本同步调用内有效。 / Input and output provided by capacity must be valid in this synchronous call.
        #[no_mangle]
        pub unsafe extern "C" fn citizensdk_qr_prepare_account_authorization(
            handle: CitizenSdkHandle,
            action: u32,
            payload: CitizenSdkBytesView,
            account_id_utf8: CitizenSdkBytesView,
            buffer: *mut u8,
            capacity: u64,
            out_required: *mut u64,
        ) -> i32 {
            ffi_status(|| {
                let _runtime = runtime_with(handle, Modules::QR)?;
                let payload = copy_view(payload, "authorization payload", 1920)?;
                let account = String::from_utf8(copy_view(account_id_utf8, "account_id", 1024)?)
                    .map_err(|_| FfiError::invalid("账户边界输入必须是UTF8"))?;
                let value = crate::qr::prepare_account_authorization(action, &payload, &account);
                let json = encode_json(&value)?;
                copy_to_host(json.as_bytes(), buffer, capacity, out_required)
            })
        }
        #[cfg(test)]
        mod tests {
            // 验证私有查看的取消、到期、单次领取和安全结果复制。 / Verify the cancellation, expiration, single collection and security result copy of private viewing.

    use super::*;

    #[test]
    fn cancellation_drains_pending_work_and_suppresses_its_late_success() {
        futures_executor::block_on(async {
            let (release, pending) = futures_channel::oneshot::channel::<()>();
            let (cancel, cancellation) = futures_channel::oneshot::channel();
            let cancelled = Arc::new(AtomicBool::new(false));
            let finished = Arc::new(AtomicBool::new(false));
            let completed = Arc::clone(&finished);
            let work = async move {
                let _ = pending.await;
                completed.store(true, Ordering::SeqCst);
                Ok(17_u32)
            };
            let mut operation = Box::pin(drain_cancel(work, cancellation, Arc::clone(&cancelled)));
            cancel.send(()).unwrap();
            assert!(futures_util::poll!(operation.as_mut()).is_pending());
            assert!(cancelled.load(Ordering::SeqCst));
            assert!(!finished.load(Ordering::SeqCst));
            release.send(()).unwrap();
            assert_eq!(
                operation.await.unwrap_err().code,
                CitizenSdkErrorCode::Cancelled
            );
            assert!(finished.load(Ordering::SeqCst));
        });
    }

    #[test]
    fn cancellation_before_work_is_visible_before_any_authentication() {
        futures_executor::block_on(async {
            let (cancel, cancellation) = futures_channel::oneshot::channel();
            let cancelled = Arc::new(AtomicBool::new(false));
            let token = Arc::clone(&cancelled);
            cancel.send(()).unwrap();
            let work = async move {
                assert!(token.load(Ordering::SeqCst));
                Ok(())
            };
            assert_eq!(
                drain_cancel(work, cancellation, cancelled)
                    .await
                    .unwrap_err()
                    .code,
                CitizenSdkErrorCode::Cancelled
            );
        });
    }

    #[test]
    fn expiry_and_cancel_guards_never_accept_a_caller_clock() {
        let request = SignRequest {
            algorithm_hint: 0,
                request_id: "0123456789abcdef".into(),
            expires_at: 1,
            action: 0x0400,
            signer_account_id: Some(AccountId32::from_bytes([7; 32])),
            review_payload: vec![4, 0, 3],
        };
        assert!(
            matches!(ensure_current(&request, &AtomicBool::new(false)), Err(EngineError::Contract(error)) if error.code() == ContractErrorCode::Timeout)
        );
        assert_eq!(
            ensure_current(&request, &AtomicBool::new(true)),
            Err(EngineError::Cancelled)
        );
    }

    #[test]
    fn review_claim_is_once_only_even_after_reparsing_and_is_bounded_per_owner() {
        let owner = u64::MAX - 901;
        let mut request = SignRequest {
            algorithm_hint: 0,
                request_id: "0123456789abcdef".into(),
            expires_at: SystemQrClock.now_epoch_seconds()
                + qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS,
            action: 0x0400,
            signer_account_id: Some(AccountId32::from_bytes([7; 32])),
            review_payload: vec![4, 0, 3],
        };
        let claimed = AtomicBool::new(false);
        claim_signing_request(owner, &request, &claimed).unwrap();
        assert_eq!(
            claim_signing_request(owner, &request, &claimed)
                .unwrap_err()
                .code,
            CitizenSdkErrorCode::Conflict
        );
        let reparsed_claim = AtomicBool::new(false);
        assert_eq!(
            claim_signing_request(owner, &request, &reparsed_claim)
                .unwrap_err()
                .code,
            CitizenSdkErrorCode::Conflict
        );
        assert!(!reparsed_claim.load(Ordering::SeqCst));
        for id in 1..64 {
            request.request_id = format!("request_number_{id:03}");
            claim_signing_request(owner, &request, &AtomicBool::new(false)).unwrap();
        }
        request.request_id = "request_number_064".into();
        assert_eq!(
            claim_signing_request(owner, &request, &AtomicBool::new(false))
                .unwrap_err()
                .code,
            CitizenSdkErrorCode::Busy
        );
        // 同一文本在另一实例不是同一个消费者会话；结果句柄另有 owner 门。 / The same text is not the same consumer session in another instance; the result handle has another owner door.
        claim_signing_request(owner - 1, &request, &AtomicBool::new(false)).unwrap();
        drop_sessions_for_owner(owner);
        drop_sessions_for_owner(owner - 1);
    }

    #[test]
    fn qr_result_copy_is_typed_bounded_and_invalid_after_release() {
        use crate::abi::ownership::OwnedResult;
        let result = ownership::reserve(u64::MAX - 903)
            .unwrap()
            .commit(OwnedResult::success(
                u64::MAX - 903,
                ResultPayload::QrSigned("{\"kind\":2}".to_owned()),
            ))
            .unwrap();
        let mut required = 0;
        assert_eq!(
            unsafe { citizensdk_result_copy_qr(result, std::ptr::null_mut(), 0, &mut required) },
            CitizenSdkErrorCode::Ok.as_i32()
        );
        assert_eq!(required, 10);
        let mut buffer = [0xa5; 2];
        assert_eq!(
            unsafe { citizensdk_result_copy_qr(result, buffer.as_mut_ptr(), 2, &mut required) },
            CitizenSdkErrorCode::InvalidArgument.as_i32()
        );
        assert_eq!(buffer, [0xa5; 2]);
        ownership::release(result).unwrap();
        assert_eq!(
            unsafe { citizensdk_result_copy_qr(result, std::ptr::null_mut(), 0, &mut required) },
            CitizenSdkErrorCode::InvalidHandle.as_i32()
        );
        let wrong = ownership::reserve(u64::MAX - 903)
            .unwrap()
            .commit(OwnedResult::success(u64::MAX - 903, ResultPayload::Empty))
            .unwrap();
        assert_eq!(
            unsafe { citizensdk_result_copy_qr(wrong, std::ptr::null_mut(), 0, &mut required) },
            CitizenSdkErrorCode::InvalidArgument.as_i32()
        );
        ownership::release(wrong).unwrap();
    }

        }
    }

    #[cfg(feature = "qr")]
    pub(crate) use enabled::cancel_unified_signing_session;
    #[cfg(feature = "qr")]
    pub(crate) use enabled::consume_external_qr_session;
    #[cfg(feature = "qr")]
    pub(crate) use enabled::create_external_qr_session;
    #[cfg(feature = "qr")]
    pub(crate) use enabled::drop_sessions_for_owner;
    #[cfg(feature = "qr")]
    pub(crate) use enabled::external_qr_session_pending;
    #[cfg(feature = "qr")]
    pub(crate) use enabled::QrReviewResult;
    #[cfg(feature = "qr")]
    pub use enabled::*;

    // 裁剪构建保留精确同一 ABI；不解析指针、不加载 QR/链/钱包依赖，统一明确拒绝。 / Crop construction retains the exact same ABI; do not parse pointers, do not load QR/chain/wallet dependence, and reject it uniformly and clearly.
    #[cfg(not(feature = "qr"))]
    use crate::abi::value::CitizenSdkAccountId;
    #[cfg(not(feature = "qr"))]
    use crate::abi::value::CitizenSdkBytesView;
    #[cfg(not(feature = "qr"))]
    use crate::abi::value::CitizenSdkHandle;
    #[cfg(not(feature = "qr"))]
    use crate::abi::value::CitizenSdkRequestId;
    #[cfg(not(feature = "qr"))]
    use crate::abi::value::CitizenSdkResultHandle;
    #[cfg(not(feature = "qr"))]
    macro_rules! qr_unavailable {
        ($name:ident($($argument:ident: $kind:ty),*)) => {
            #[no_mangle]
            pub unsafe extern "C" fn $name($($argument: $kind),*) -> i32 {
                let _ = ($($argument),*);
                crate::abi::ffi_status(|| Err(crate::abi::error::FfiError::new(crate::abi::value::CitizenSdkErrorCode::Unsupported, "当前构建没有二维码模块")))
            }
        };
    }
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_reset_scan(handle: CitizenSdkHandle));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_parse(handle: CitizenSdkHandle, text: CitizenSdkBytesView, purpose: u32, output: *mut u8, output_capacity: u64, out_required: *mut u64));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_create_sign_request(handle: CitizenSdkHandle, action: u16, account: *const CitizenSdkAccountId, payload: CitizenSdkBytesView, ttl: u64, output: *mut u8, capacity: u64, required: *mut u64));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_review_qr_sign_request(handle: CitizenSdkHandle, text: CitizenSdkBytesView, request: *mut CitizenSdkRequestId));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_sign_qr_request(handle: CitizenSdkHandle, review: CitizenSdkResultHandle, request: *mut CitizenSdkRequestId));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_result_copy_qr(result: CitizenSdkResultHandle, output: *mut u8, capacity: u64, required: *mut u64));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_validate_sign_response(handle: CitizenSdkHandle, session_id: CitizenSdkBytesView, text: CitizenSdkBytesView));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_consume_sign_response(handle: CitizenSdkHandle, text: CitizenSdkBytesView, signature: *mut u8));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_cancel_sign_request(handle: CitizenSdkHandle, request: CitizenSdkBytesView, cancelled: *mut u8));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_encode_account_id(handle: CitizenSdkHandle, account: *const CitizenSdkAccountId, output: *mut u8, capacity: u64, required: *mut u64));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_encode_document(handle: CitizenSdkHandle, input: CitizenSdkBytesView, output: *mut u8, capacity: u64, required: *mut u64));
    #[cfg(not(feature = "qr"))]
    qr_unavailable!(citizensdk_qr_prepare_account_authorization(handle: CitizenSdkHandle, action: u32, payload: CitizenSdkBytesView, account: CitizenSdkBytesView, output: *mut u8, capacity: u64, required: *mut u64));

    #[cfg(not(feature = "qr"))]
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_qr_consume_sign_response_bytes(_: crate::abi::value::CitizenSdkHandle, _: crate::abi::value::CitizenSdkBytesView, _: *mut u8, _: u64, _: *mut u64) -> i32 { crate::abi::value::CitizenSdkErrorCode::Unsupported as i32 }

}

// The ZXing 3.1.1 C API owns image and barcode objects; this boundary only
// checks SDK spans and translates its existing byte-buffer contract.
#[cfg(feature = "image")]
#[allow(unsafe_code)]
mod image {
    use std::ffi::{c_char, c_int, c_void};
    use std::{ptr, slice, str};

    const OK: i32 = 0;
    const INVALID_ARGUMENT: i32 = 1;
    const CAPACITY_EXCEEDED: i32 = 2;
    const NO_CODE: i32 = 3;
    const MULTIPLE_CODES: i32 = 4;
    const INVALID_UTF8: i32 = 5;
    const BUFFER_TOO_SMALL: i32 = 6;
    const LIBRARY_ERROR: i32 = 7;
    const LUM: u32 = 0x01000000;
    const QR: u32 = u16::from_le_bytes(*b"Q ") as u32;
    const MODEL_2: u32 = u16::from_le_bytes(*b"Q2") as u32;
    const MAX_TEXT: usize = 2331;
    const MAX_DIMENSION: u32 = 4096;
    const MAX_PIXELS: usize = 16 * 1024 * 1024;

    extern "C" {
        fn ZXing_Version() -> *const c_char;
        fn ZXing_ImageView_new(data: *const u8, width: c_int, height: c_int, format: u32,
                              row_stride: c_int, pixel_stride: c_int) -> *mut c_void;
        fn ZXing_ImageView_delete(image: *mut c_void);
        fn ZXing_ReaderOptions_new() -> *mut c_void;
        fn ZXing_ReaderOptions_delete(options: *mut c_void);
        fn ZXing_ReaderOptions_setFormats(options: *mut c_void, format: *const u32, count: c_int);
        fn ZXing_ReaderOptions_setTryHarder(options: *mut c_void, value: bool);
        fn ZXing_ReaderOptions_setTryRotate(options: *mut c_void, value: bool);
        fn ZXing_ReaderOptions_setTryInvert(options: *mut c_void, value: bool);
        fn ZXing_ReaderOptions_setReturnErrors(options: *mut c_void, value: bool);
        fn ZXing_ReaderOptions_setTextMode(options: *mut c_void, value: u32);
        fn ZXing_ReaderOptions_setMaxNumberOfSymbols(options: *mut c_void, count: c_int);
        fn ZXing_ReadBarcodes(image: *const c_void, options: *const c_void) -> *mut c_void;
        fn ZXing_Barcodes_delete(codes: *mut c_void);
        fn ZXing_Barcodes_size(codes: *const c_void) -> c_int;
        fn ZXing_Barcodes_at(codes: *const c_void, index: c_int) -> *const c_void;
        fn ZXing_Barcode_isValid(code: *const c_void) -> bool;
        fn ZXing_Barcode_format(code: *const c_void) -> u32;
        fn ZXing_Barcode_bytes(code: *const c_void, size: *mut c_int) -> *mut u8;
        fn ZXing_free(pointer: *mut c_void);
        fn ZXing_Barcode_delete(code: *mut c_void);
        fn ZXing_CreatorOptions_new(format: u32) -> *mut c_void;
        fn ZXing_CreatorOptions_delete(options: *mut c_void);
        fn ZXing_CreatorOptions_setOptions(options: *mut c_void, text: *const c_char);
        fn ZXing_WriterOptions_new() -> *mut c_void;
        fn ZXing_WriterOptions_delete(options: *mut c_void);
        fn ZXing_WriterOptions_setScale(options: *mut c_void, scale: c_int);
        fn ZXing_WriterOptions_setAddHRT(options: *mut c_void, value: bool);
        fn ZXing_WriterOptions_setAddQuietZones(options: *mut c_void, value: bool);
        fn ZXing_CreateBarcodeFromText(text: *const c_char, size: c_int, options: *const c_void) -> *mut c_void;
        fn ZXing_WriteBarcodeToImage(code: *const c_void, options: *const c_void) -> *mut c_void;
        fn ZXing_Image_delete(image: *mut c_void);
        fn ZXing_Image_format(image: *const c_void) -> u32;
        fn ZXing_Image_width(image: *const c_void) -> c_int;
        fn ZXing_Image_height(image: *const c_void) -> c_int;
        fn ZXing_Image_data(image: *const c_void) -> *const u8;
    }

    struct Owned(ptr::NonNull<c_void>, unsafe extern "C" fn(*mut c_void));

    impl Owned {
        fn new(value: *mut c_void, delete: unsafe extern "C" fn(*mut c_void), error: i32)
            -> Result<Self, i32>
        {
            ptr::NonNull::new(value).map(|value| Self(value, delete)).ok_or(error)
        }

        fn get(&self) -> *mut c_void {
            self.0.as_ptr()
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { (self.1)(self.get()) }
        }
    }

    unsafe fn copy(bytes: &[u8], output: *mut u8, capacity: usize, size: *mut usize) -> i32 {
        *size = bytes.len();
        if output.is_null() || capacity < bytes.len() {
            return BUFFER_TOO_SMALL;
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), output, bytes.len());
        OK
    }

    unsafe fn read(data: *const u8, width: u32, height: u32, stride: u32, multiple: bool)
        -> Result<Vec<u8>, i32>
    {
        let image = Owned::new(ZXing_ImageView_new(data, width as i32, height as i32,
            LUM, stride as i32, 1), ZXing_ImageView_delete, LIBRARY_ERROR)?;
        let options = Owned::new(ZXing_ReaderOptions_new(), ZXing_ReaderOptions_delete, LIBRARY_ERROR)?;
        ZXing_ReaderOptions_setFormats(options.get(), &MODEL_2, 1);
        ZXing_ReaderOptions_setTryHarder(options.get(), true);
        ZXing_ReaderOptions_setTryRotate(options.get(), true);
        ZXing_ReaderOptions_setTryInvert(options.get(), true);
        ZXing_ReaderOptions_setReturnErrors(options.get(), false);
        ZXing_ReaderOptions_setTextMode(options.get(), 0); // Plain
        ZXing_ReaderOptions_setMaxNumberOfSymbols(options.get(), if multiple { 64 } else { 2 });
        let codes = Owned::new(ZXing_ReadBarcodes(image.get(), options.get()),
            ZXing_Barcodes_delete, LIBRARY_ERROR)?;
        let count = ZXing_Barcodes_size(codes.get());
        if count == 0 { return Err(NO_CODE); }
        if !multiple && count != 1 { return Err(MULTIPLE_CODES); }
        if !(1..=64).contains(&count) { return Err(CAPACITY_EXCEEDED); }

        let mut packed = Vec::new();
        if multiple { packed.extend_from_slice(&(count as u32).to_le_bytes()); }
        for index in 0..count {
            let code = ZXing_Barcodes_at(codes.get(), index);
            if code.is_null() || !ZXing_Barcode_isValid(code) || ZXing_Barcode_format(code) != QR {
                return Err(NO_CODE);
            }
            let mut length = 0;
            let bytes = Owned::new(ZXing_Barcode_bytes(code, &mut length).cast(),
                ZXing_free, CAPACITY_EXCEEDED)?;
            if length <= 0 || length as usize > MAX_TEXT { return Err(CAPACITY_EXCEEDED); }
            let text = slice::from_raw_parts(bytes.get().cast::<u8>(), length as usize);
            str::from_utf8(text).map_err(|_| INVALID_UTF8)?;
            if multiple { packed.extend_from_slice(&(length as u32).to_le_bytes()); }
            packed.extend_from_slice(text);
        }
        Ok(packed)
    }

    unsafe fn decode(data: *const u8, data_size: usize, width: u32, height: u32,
        stride: u32, output: *mut u8, capacity: usize, size: *mut usize, multiple: bool) -> i32
    {
        if size.is_null() { return INVALID_ARGUMENT; }
        *size = 0;
        if data.is_null() || output.is_null() && capacity != 0
            || !(1..=MAX_DIMENSION).contains(&width) || !(1..=MAX_DIMENSION).contains(&height)
            || !(width..=MAX_DIMENSION * 4).contains(&stride) || data_size > i32::MAX as usize
            || ((height - 1) * stride + width) as usize > data_size
        {
            return INVALID_ARGUMENT;
        }
        match read(data, width, height, stride, multiple) {
            Ok(bytes) => copy(&bytes, output, capacity, size),
            Err(error) => error,
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_qr_image_decode_luminance(
        data: *const u8, length: usize, width: u32, height: u32, stride: u32,
        output: *mut u8, capacity: usize, size: *mut usize,
    ) -> i32 {
        decode(data, length, width, height, stride, output, capacity, size, false)
    }

    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_qr_image_decode_luminance_all(
        data: *const u8, length: usize, width: u32, height: u32, stride: u32,
        output: *mut u8, capacity: usize, size: *mut usize,
    ) -> i32 {
        decode(data, length, width, height, stride, output, capacity, size, true)
    }

    unsafe fn write(text: *const u8, length: usize, scale: u32) -> Result<Owned, i32> {
        let creator = Owned::new(ZXing_CreatorOptions_new(MODEL_2),
            ZXing_CreatorOptions_delete, LIBRARY_ERROR)?;
        let writer = Owned::new(ZXing_WriterOptions_new(), ZXing_WriterOptions_delete, LIBRARY_ERROR)?;
        ZXing_CreatorOptions_setOptions(creator.get(), c"ecLevel=M, eci=UTF-8".as_ptr());
        ZXing_WriterOptions_setScale(writer.get(), scale as i32);
        ZXing_WriterOptions_setAddHRT(writer.get(), false);
        ZXing_WriterOptions_setAddQuietZones(writer.get(), true);
        let code = Owned::new(ZXing_CreateBarcodeFromText(text.cast(), length as i32, creator.get()),
            ZXing_Barcode_delete, CAPACITY_EXCEEDED)?;
        if !ZXing_Barcode_isValid(code.get()) { return Err(CAPACITY_EXCEEDED); }
        Owned::new(ZXing_WriteBarcodeToImage(code.get(), writer.get()), ZXing_Image_delete,
            LIBRARY_ERROR)
    }

    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_qr_image_encode_text(
        text: *const u8, length: usize, scale: u32, output: *mut u8, capacity: usize,
        width: *mut u32, height: *mut u32, size: *mut usize,
    ) -> i32 {
        if !width.is_null() { *width = 0; }
        if !height.is_null() { *height = 0; }
        if !size.is_null() { *size = 0; }
        if width.is_null() || height.is_null() || size.is_null() || text.is_null()
            || output.is_null() && capacity != 0 || !(1..=MAX_TEXT).contains(&length)
            || !(1..=16).contains(&scale) || str::from_utf8(slice::from_raw_parts(text, length)).is_err()
        {
            return INVALID_ARGUMENT;
        }
        let image = match write(text, length, scale) {
            Ok(image) => image,
            Err(error) => return error,
        };
        let w = ZXing_Image_width(image.get());
        let h = ZXing_Image_height(image.get());
        let data = ZXing_Image_data(image.get());
        if w <= 0 || h <= 0 || data.is_null() || ZXing_Image_format(image.get()) != LUM {
            return LIBRARY_ERROR;
        }
        let pixels = w as usize * h as usize;
        if pixels > MAX_PIXELS { return CAPACITY_EXCEEDED; }
        *width = w as u32;
        *height = h as u32;
        copy(slice::from_raw_parts(data, pixels), output, capacity, size)
    }

    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_qr_image_zxing_version() -> *const c_char {
        ZXing_Version()
    }
}
