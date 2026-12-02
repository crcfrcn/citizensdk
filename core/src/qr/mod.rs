//! 编解码QR_V1二维码并公开受控扫码签名会话。 / Code and decode the QR_V1 QR code and publish the controlled scanning signature session.

#![forbid(unsafe_code)]

pub mod session;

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

/// 原用户码仅声明CID与账户；真实链上绑定由对应能力核验，解析不把声明当作认证。 / The original user code only declares CID and account; the real chain binding is verified by the corresponding ability, and the resolution does not regard the declaration as authentication.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserContactCode {
    pub cid_number: String,
    pub account_id: AccountId32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserTransferCode {
    pub request_id: String,
    pub expires_at: u64,
    pub account_id: AccountId32,
    pub amount: String,
    pub symbol: String,
    pub memo: String,
    pub bank_cid_number: String,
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
    // 承接原App现有k3/k4/k6，不重新定义wire；冷导入通过独立用途只接k5。 / Retain the original App k3/k4/k6 behavior without redefining the wire format; cold import accepts only k5 through a separate purpose.
    match kind {
        1 => parse_sign_request(envelope, now_epoch_seconds),
        2 => parse_sign_response(envelope, now_epoch_seconds),
        3 => parse_user_contact(envelope),
        4 => parse_user_transfer(envelope, now_epoch_seconds),
        5 => parse_account_id(envelope),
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
            exact_keys(fields, &["kind", "cid_number", "account_id"])?;
            QrCode::UserContact(UserContactCode {
                cid_number: string(fields, "cid_number")?.to_owned(),
                account_id: account("account_id")?,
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
                    "bank_cid_number",
                ],
            )?;
            QrCode::UserTransfer(UserTransferCode {
                request_id: string(fields, "request_id")?.to_owned(),
                expires_at: expiry(fields)?,
                account_id: account("account_id")?,
                amount: string(fields, "amount")?.to_owned(),
                symbol: string(fields, "symbol")?.to_owned(),
                memo: string(fields, "memo")?.to_owned(),
                bank_cid_number: string(fields, "bank_cid_number")?.to_owned(),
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

/// 原a10/a11模板的纯数据准备；不读取链、不改账户、不签名，也不替代服务资格校验。 / Pure data preparation of the original a10/a11 template; do not read the chain, do not change the account, do not sign, and do not replace the service qualification verification.
pub fn prepare_account_authorization(action: u32, payload: &[u8], account_id: &str) -> Value {
    fn rejected(reason: u8) -> Value {
        serde_json::json!({"reason": reason, "genesis_hash": null, "cid_number": null,
            "current_account_id": null, "expected_binding_revision": null,
            "expires_at": null, "materialized_payload": null})
    }
    type Template = ([u8; 32], String, Option<[u8; 32]>, u64, u64, usize);
    fn template(action: u32, payload: &[u8]) -> Option<Template> {
        if !matches!(action, 10 | 11) || payload.len() > MAX_REVIEW_PAYLOAD_BYTES {
            return None;
        }
        let genesis = payload.get(..32)?.try_into().ok()?;
        let compact = *payload.get(32)?;
        // CID至多32字节，只允许最短SCALE compact mode0，不接收等价长编码。 / CID is up to 32 bytes, only the shortest SCALE compact mode 0 is allowed, and the equivalent long coding is not received.
        if compact & 3 != 0 {
            return None;
        }
        let length = usize::from(compact >> 2);
        if length == 0 || length > 32 {
            return None;
        }
        let cid = payload.get(33..33 + length)?;
        if !cid.iter().all(|b| (0x21..=0x7e).contains(b)) {
            return None;
        }
        let cid = String::from_utf8(cid.to_vec()).ok()?;
        let mut at = 33 + length;
        let current = if action == 11 {
            let current = payload.get(at..at + 32)?.try_into().ok()?;
            at += 32;
            Some(current)
        } else {
            None
        };
        let slot = at;
        if payload.get(at..at + 32)?.iter().any(|b| *b != 0) {
            return None;
        }
        at += 32;
        if payload.len() != at + 16 {
            return None;
        }
        let revision = u64::from_le_bytes(payload.get(at..at + 8)?.try_into().ok()?);
        let expiry = u64::from_le_bytes(payload.get(at + 8..at + 16)?.try_into().ok()?);
        if expiry == 0 || (action == 10 && revision != 0) || (action == 11 && revision == 0) {
            return None;
        }
        Some((genesis, cid, current, revision, expiry, slot))
    }
    let Some((genesis, cid, current, revision, expiry, slot)) = template(action, payload) else {
        return rejected(1);
    };
    let Ok(account) = account_id.parse::<AccountId32>() else {
        return rejected(2);
    };
    if current == Some(account.into_bytes()) {
        return rejected(3);
    }
    let mut materialized = payload.to_vec();
    materialized[slot..slot + 32].copy_from_slice(account.as_bytes());
    serde_json::json!({"reason": 0, "genesis_hash": hex(&genesis), "cid_number": cid,
        "current_account_id": current.map(|id| AccountId32::from_bytes(id).to_string()), "expected_binding_revision": revision.to_string(),
        "expires_at": expiry.to_string(), "materialized_payload": hex(&materialized)})
}
impl QrCode {
    pub const fn scan_purpose_mask(&self) -> u8 {
        use QrScanPurpose::*;
        match self {
            Self::SignRequest(_) => SigningRequest.bit() | GeneralScan.bit(),
            Self::SignResponse(_) => ExternalSignature.bit(),
            Self::UserContact(_) => {
                TransferRecipient.bit() | Contact.bit() | GeneralScan.bit() | AccountTarget.bit()
            }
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
                "account_id": v.account_id.to_string(),
            }),
            Self::UserTransfer(v) => serde_json::json!({
                "kind": 4, "canonical_text": v.encode()?, "request_id": v.request_id,
                "expires_at": v.expires_at, "account_id": v.account_id.to_string(),
                "amount": v.amount, "symbol": v.symbol, "memo": v.memo,
                "bank_cid_number": v.bank_cid_number,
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

impl SignRequest {
    /// 读取明确签名账户；普通链签名不能对匿名模板猜默认账户。 / Read the explicit signature account; the ordinary chain signature cannot guess the default account for the anonymous template.
    pub fn require_signer(&self) -> QrResult<AccountId32> {
        self.signer_account_id
            .ok_or_else(|| invalid_field("请求尚未指定签名账户"))
    }
    /// 仅供 SDK Rust 审阅/验签管线使用，不是公开语言绑定的拆分签名入口。 / It is only for SDK Rust review/signature verification pipeline, and it is not a split signature entrance for open language binding.
    #[doc(hidden)]
    pub fn signing_message(&self) -> QrResult<Vec<u8>> {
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
        validate_cid(&self.cid_number)?;
        checked_json(serde_json::json!({"p": QR_V1, "k": 3,
            "b": {"c": self.cid_number, "n": self.account_id.to_string()}}))
    }
}

impl UserTransferCode {
    pub fn encode(&self) -> QrResult<String> {
        validate_business_id(&self.request_id)?;
        validate_expiry_value(self.expires_at)?;
        validate_cid(&self.bank_cid_number)?;
        if self.amount.is_empty() || self.symbol.is_empty() {
            return Err(invalid_field("收款金额和币种不能为空"));
        }
        checked_json(
            serde_json::json!({"p": QR_V1, "k": 4, "i": self.request_id, "e": self.expires_at,
            "b": {"n": self.account_id.to_string(), "v": self.amount, "t": self.symbol,
                "m": self.memo, "l": self.bank_cid_number}}),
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
    Ok(mldsa::review_message(account, review_payload).to_vec())
}

fn parse_sign_request(envelope: &Map<String, Value>, now: u64) -> QrResult<QrCode> {
    exact_keys(envelope, &["p", "k", "i", "e", "b"])?;
    let request_id = string(envelope, "i")?.to_owned();
    validate_request_id(&request_id)?;
    let expires_at = unsigned(envelope, "e")?;
    validate_expiry(expires_at, now)?;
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
    validate_expiry(expires_at, now)?;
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
            mldsa::PublicKey(decode_fixed::<1952>(string(body, "q")?, "PQ public key")?),
            mldsa::Signature(decode_fixed::<3309>(string(body, "s")?, "PQ signature")?),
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
    exact_keys(body, &["c", "n"])?;
    let cid_number = string(body, "c")?.to_owned();
    validate_cid(&cid_number)?;
    Ok(QrCode::UserContact(UserContactCode {
        cid_number,
        account_id: parse_account_text(string(body, "n")?)?,
    }))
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
    let bank_cid_number = string(body, "l")?.to_owned();
    validate_cid(&bank_cid_number)?;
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
        bank_cid_number,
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
#[path = "../../tests/qr/codec.rs"]
mod tests;

fn checked_request_json(value: Value) -> QrResult<String> {
    // 业务上限保持64KiB；显示密度由公共UR编码器判断，不再要求请求塞进单张码。 / The service limit is maintained at 64KiB; the display density is judged by the public UR encoder, and requests are no longer required to be stuffed into single code.
    checked_json(value)
}

#[cfg(feature = "chain")]
pub mod review;
