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
        if ttl_seconds == 0 || ttl_seconds > 300 {
            return Err(QrError::new(
                QrErrorCode::InvalidField,
                "二维码签名期限必须位于 1 到 300 秒",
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
        if expires_at <= now || expires_at.saturating_sub(now) > 300 {
            return Err(QrError::new(
                QrErrorCode::InvalidField,
                "二维码签名期限必须位于当前时间之后 1 到 300 秒",
            ));
        }
        self.sessions
            .retain(|_, session| session.request.expires_at > now);
        if self.sessions.len() >= MAX_ACTIVE_SESSIONS {
            return Err(QrError::new(
                QrErrorCode::CapacityExceeded,
                "同一实例的有效二维码签名会话超过上限",
            ));
        }
        let request_id = crate::qr::new_request_id("")?;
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
        let message = crate::sign::signing_message_for_account(
            signer_account_id,
            &request.review_payload,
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
#[path = "../../tests/qr/session.rs"]
mod tests;
