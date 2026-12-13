//! 集中签名值、载荷编码、算法及受控账户签名服务。 / Centralized signature value, load coding, algorithm and controlled account signature services.

#![deny(unsafe_code)]

// sr 同步算法与账户签名适配；PQ 算法及账户派生关系复用 mldsa。 / Sr synchronization algorithm and account signature adaptation; PQ algorithm and account derivative relationship reuse mldsa.

use crate::{
    error::{ContractError, ContractErrorCode, ContractResult},
    wallet::vault::SecretBuffer,
};
use {
    schnorrkel::derive::ChainCode,
    schnorrkel::{signing_context, ExpansionMode, MiniSecretKey, PublicKey, SecretKey, Signature},
};
use zeroize::Zeroizing;

fn invalid(message: &str) -> ContractError {
    ContractError::new(ContractErrorCode::InvalidArgument, message)
}

pub fn derive_hard(
    parent: &SecretBuffer,
    junction: DerivationJunction,
) -> ContractResult<SecretBuffer> {
    parent.with_secret(|bytes| {
        let mini = Zeroizing::new(
            MiniSecretKey::from_bytes(bytes)
                .map_err(|_| invalid("sr25519 secret 必须是有效的 32 字节 mini-secret"))?,
        );
        let secret: Zeroizing<SecretKey> = Zeroizing::new(mini.expand(ExpansionMode::Ed25519));
        let (child, _) =
            secret.hard_derive_mini_secret_key(Some(ChainCode(*junction.chain_code())), b"");
        let child = Zeroizing::new(child);
        SecretBuffer::try_new(Zeroizing::new(child.to_bytes()).to_vec())
    })
}

pub fn public_key(secret: &SecretBuffer) -> ContractResult<Sr25519PublicKey> {
    secret.with_secret(|bytes| {
        let mini = Zeroizing::new(
            MiniSecretKey::from_bytes(bytes)
                .map_err(|_| invalid("sr25519 secret 必须是有效的 32 字节 mini-secret"))?,
        );
        let key = Zeroizing::new(mini.expand_to_keypair(ExpansionMode::Ed25519));
        Ok(Sr25519PublicKey::from_bytes(key.public.to_bytes()))
    })
}

pub fn sign(secret: &SecretBuffer, message: impl AsRef<[u8]>) -> ContractResult<Sr25519Signature> {
    secret.with_secret(|bytes| {
        let mini = Zeroizing::new(
            MiniSecretKey::from_bytes(bytes)
                .map_err(|_| invalid("sr25519 secret 必须是有效的 32 字节 mini-secret"))?,
        );
        let key = Zeroizing::new(mini.expand_to_keypair(ExpansionMode::Ed25519));
        Ok(Sr25519Signature::from_bytes(
            key.sign(signing_context(SR25519_SIGNING_CONTEXT).bytes(message.as_ref()))
                .to_bytes(),
        ))
    })
}

pub fn verify_sr25519(
    public: Sr25519PublicKey,
    message: impl AsRef<[u8]>,
    signature: Sr25519Signature,
) -> ContractResult<bool> {
    let public =
        PublicKey::from_bytes(public.as_bytes()).map_err(|_| invalid("sr25519 公钥编码无效"))?;
    let signature =
        Signature::from_bytes(signature.as_bytes()).map_err(|_| invalid("sr25519 签名编码无效"))?;
    Ok(public
        .verify(
            signing_context(SR25519_SIGNING_CONTEXT).bytes(message.as_ref()),
            &signature,
        )
        .is_ok())
}

/// 按 AccountId 验签；sr 公钥可经既有转换传入，PQ 从签名信封取得真实公钥。 / According to AccountId signature verification; sr public key can be transmitted through existing conversion, and PQ obtains the real public key from the signature envelope.
pub fn verify(
    account: impl Into<crate::chain::AccountId32>,
    message: impl AsRef<[u8]>,
    signature: impl Into<crate::sign::AccountSignature>,
) -> ContractResult<bool> {
    let account = account.into();
    match signature.into() {
        crate::sign::AccountSignature::Sr25519(signature) => verify_sr25519(
            Sr25519PublicKey::from_bytes(account.into_bytes()),
            message,
            signature,
        ),
        crate::sign::AccountSignature::Mldsa65(value) => Ok(mldsa::verify_account_signature(
            account.as_bytes(),
            &value.0,
            message.as_ref(),
            &value.1,
        )),
    }
}

pub fn pq_public_key(secret: &SecretBuffer) -> ContractResult<mldsa::PublicKey> {
    secret.with_secret(|bytes| {
        let child: &[u8; 32] = bytes
            .try_into()
            .map_err(|_| invalid("account seed must be 32 bytes"))?;
        Ok(mldsa::public_key(child))
    })
}
pub fn matches_account(
    secret: &SecretBuffer,
    account: crate::chain::AccountId32,
) -> ContractResult<bool> {
    if public_key(secret)?.as_bytes() == account.as_bytes() {
        return Ok(true);
    }
    Ok(mldsa::account_id(&pq_public_key(secret)?) == account.into_bytes())
}
pub fn sign_account(
    secret: &SecretBuffer,
    account: crate::chain::AccountId32,
    message: &[u8],
) -> ContractResult<crate::sign::AccountSignature> {
    if public_key(secret)?.as_bytes() == account.as_bytes() {
        if !mldsa::legacy_derivation_allowed() {
            return Err(ContractError::new(
                ContractErrorCode::Unsupported,
                "sr25519 accounts are disabled in operation",
            ));
        }
        return sign(secret, message).map(Into::into);
    }
    secret.with_secret(|bytes| {
        let child: &[u8; 32] = bytes
            .try_into()
            .map_err(|_| invalid("account seed must be 32 bytes"))?;
        let (public, signature) = mldsa::sign_with_public(child, message).map_err(invalid)?;
        if mldsa::account_id(&public) != account.into_bytes() {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "account seed does not match AccountId",
            ));
        }
        Ok(crate::sign::AccountSignature::pq(public, signature))
    })
}

// 定义不透明签名意图和账户修改授权，提供共用载荷编码及摘要。 / Define the non-transparent signature intention and account modification authorization, and provide the shared payload code and summary.

use std::collections::BTreeSet;

use blake2::digest::Update;
use blake2::digest::VariableOutput;
use blake2::Blake2bVar;

use crate::chain::AccountId32;
use crate::chain::Hash32;

/// 热签名可能会接受相当大的不透明文件，同时仍然放置硬分配约束。 / Hot signing may accept sizeable opaque documents while still placing a hard allocation bound.
pub const MAX_SIGNING_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
/// 域是协议判别器，而不是无限的应用程序消息。 / A domain is a protocol discriminator, not an unbounded application message.
pub const MAX_SIGNING_DOMAIN_BYTES: usize = 32;
/// 所有外部签署会议共享相同的有限终身合同。 / All external signing sessions share the same bounded lifetime contract.
pub const MAX_EXTERNAL_SIGNING_TTL_SECONDS: u64 =
    qr_protocol::sign::QR_SIGN_REQUEST_LIFETIME_SECS;
/// 现有的独立CitizenWallet使用QR_V1动作12进行此SDK钱包突变。 / The existing independent CitizenWallet uses QR_V1 action 12 for this SDK wallet mutation.
pub const DEFAULT_ACCOUNT_CHANGE_QR_ACTION: u16 = 12;
/// CitizenChain 本地默认账户变更使用的稳定域：`GMB || 0x21`。 / CitizenChain's stable domain for the local default-account mutation: `GMB || 0x21`.
pub const DEFAULT_ACCOUNT_CHANGE_DOMAIN: &[u8] = b"GMB\x21";
/// 钱包变更载荷刻意保持与独立钱包的兼容。 / The wallet mutation payload deliberately remains compatible with the independent wallet.
pub const DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES: usize = 16;
/// 有界的全帐户排列可以防止敌对有效负载放大。 / A bounded full account permutation prevents hostile payload amplification.
pub const MAX_DEFAULT_ACCOUNT_CHANGE_ACCOUNTS: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SigningTransform {
    /// 在不透明的有效负载上按字节签名。 / Sign the opaque payload byte-for-byte.
    Raw,
    /// 原生交易审阅材料；两种算法均签署账户绑定的 V5 摘要。 / Native transaction review materials; both algorithms sign the V5 summary of account binding.
    SubstrateSigningPayload,
    /// 在不给域字节分配含义的情况下签署`blake2_256(domain || payload)`。 / Sign `blake2_256(domain || payload)` without assigning meaning to the domain bytes.
    Blake2Domain(Vec<u8>),
}

impl SigningTransform {
    pub fn validate(&self) -> ContractResult<()> {
        if let Self::Blake2Domain(domain) = self {
            if domain.is_empty() || domain.len() > MAX_SIGNING_DOMAIN_BYTES {
                return Err(invalid("签名域长度必须位于 1..32 字节"));
            }
        }
        Ok(())
    }
}

/// 使用WalletState中已经存在的一个帐户签署字节的应用程序中立请求。 / An application-neutral request to sign bytes with one account already present in WalletState.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SigningIntent {
    account_id: AccountId32,
    payload: Vec<u8>,
    transform: SigningTransform,
}

impl SigningIntent {
    pub fn try_new(
        account_id: AccountId32,
        payload: Vec<u8>,
        transform: SigningTransform,
    ) -> ContractResult<Self> {
        if payload.is_empty() || payload.len() > MAX_SIGNING_PAYLOAD_BYTES {
            return Err(invalid("签名载荷长度必须位于 1..16MiB"));
        }
        transform.validate()?;
        Ok(Self {
            account_id,
            payload,
            transform,
        })
    }

    pub const fn account_id(&self) -> AccountId32 {
        self.account_id
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    pub const fn transform(&self) -> &SigningTransform {
        &self.transform
    }

    /// 重建所选帐户必须签名的确切字节。 / Rebuild the exact bytes that the selected account must sign.
    pub fn signing_message(&self) -> ContractResult<Vec<u8>> {
        signing_message_for_account(self.account_id, &self.payload, &self.transform, 0)
    }

    /// 原始不透明有效载荷上的稳定相关哈希，独立于其变换。 / Stable correlation hash over the original opaque payload, independent of its transform.
    pub fn payload_hash(&self) -> ContractResult<Hash32> {
        Ok(Hash32::from_bytes(blake2_256(&self.payload)?))
    }
}

/// 无需查找钱包即可应用通用转换。 传输适配器使用此来 验证已绑定的会话；应用程序代码通常应构建[`SigningIntent`]。
/// Apply a generic transform without requiring a wallet lookup. Transport adapters use this to
/// verify an already-bound session; application code should normally construct [`SigningIntent`].
pub fn apply_signing_transform(
    payload: &[u8],
    transform: &SigningTransform,
) -> ContractResult<Vec<u8>> {
    if payload.is_empty() || payload.len() > MAX_SIGNING_PAYLOAD_BYTES {
        return Err(invalid("签名载荷长度必须位于 1..16MiB"));
    }
    transform.validate()?;
    match transform {
        SigningTransform::Raw => Ok(payload.to_vec()),
        SigningTransform::SubstrateSigningPayload => Err(invalid("V5 交易签名必须指定账户")),
        SigningTransform::Blake2Domain(domain) => {
            let mut bytes = Vec::with_capacity(domain.len() + payload.len());
            bytes.extend_from_slice(domain);
            bytes.extend_from_slice(payload);
            Ok(blake2_256(&bytes)?.to_vec())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SigningCompletion {
    account_id: AccountId32,
    payload_hash: Hash32,
    signature: AccountSignature,
}

impl SigningCompletion {
    pub fn new(
        account_id: AccountId32,
        payload_hash: Hash32,
        signature: impl Into<AccountSignature>,
    ) -> Self {
        Self {
            account_id,
            payload_hash,
            signature: signature.into(),
        }
    }

    pub const fn account_id(&self) -> AccountId32 {
        self.account_id
    }

    pub const fn payload_hash(&self) -> Hash32 {
        self.payload_hash
    }

    pub fn signature(&self) -> AccountSignature {
        self.signature.clone()
    }

    pub fn signature_bytes(&self) -> &[u8] {
        self.signature.as_bytes()
    }
}

/// 由原宿主移入的有界载荷原语；只有数据转换，没有账户选择、认证或签名副作用。 / The bounded load original language transferred from the original host; only data conversion, no side effects of account selection, authentication or signature.
pub enum SigningPayload<'a> {
    Message {
        op_tag: u8,
        scale_payload: &'a [u8],
    },
    BinaryPrefix {
        op_tag: u8,
    },
    RoleAccess {
        cid_number: &'a str,
        institution_code: [u8; 4],
        kind: u8,
        signer_public_key: [u8; 32],
        timestamp: u64,
        nonce: [u8; 16],
    },
    ClearingDecrypt {
        cid_number: &'a str,
        signer_public_key: [u8; 32],
        timestamp: u64,
        nonce: [u8; 16],
    },
    ScaleString(&'a str),
    U64Le(u64),
}

/// 六种原语共用现有Rust哈希/SCALE实现，绑定层不保留第二份算法。 / Six original languages share the existing Rust hash/SCALE implementation, and the binding layer does not retain the second algorithm.
pub fn encode_signing_payload(input: SigningPayload<'_>) -> ContractResult<Vec<u8>> {
    fn prefix(tag: u8) -> Vec<u8> {
        vec![b'G', b'M', b'B', tag]
    }
    fn binary_payload(
        tag: u8,
        cid: &str,
        fields: &[u8],
        timestamp: u64,
        nonce: [u8; 16],
    ) -> ContractResult<Vec<u8>> {
        let cid = cid.as_bytes();
        if cid.is_empty() || cid.len() > 32 {
            return Err(invalid("CID字段长度必须为1..32字节"));
        }
        let mut bytes = prefix(tag);
        bytes.extend_from_slice(cid);
        bytes.resize(4 + 32, 0);
        bytes.extend_from_slice(fields);
        bytes.extend_from_slice(&timestamp.to_le_bytes());
        bytes.extend_from_slice(&nonce);
        Ok(bytes)
    }
    match input {
        SigningPayload::Message {
            op_tag,
            scale_payload,
        } => {
            if scale_payload.len() > MAX_SIGNING_PAYLOAD_BYTES {
                return Err(invalid("签名消息超过16MiB"));
            }
            let mut bytes = prefix(op_tag);
            bytes.extend_from_slice(scale_payload);
            // 与普通SigningTransform共用唯一blake2_256；空SCALE载荷仍是有效的原语输入。 / Share the unique blake2_256 with ordinary SigningTransform; the empty SCALE load is still a valid original input.
            Ok(blake2_256(&bytes)?.to_vec())
        }
        SigningPayload::BinaryPrefix { op_tag } => Ok(prefix(op_tag)),
        SigningPayload::RoleAccess {
            cid_number,
            institution_code,
            kind,
            signer_public_key,
            timestamp,
            nonce,
        } => {
            let mut fields = Vec::with_capacity(37);
            fields.extend_from_slice(&institution_code);
            fields.push(kind);
            fields.extend_from_slice(&signer_public_key);
            binary_payload(0x18, cid_number, &fields, timestamp, nonce)
        }
        SigningPayload::ClearingDecrypt {
            cid_number,
            signer_public_key,
            timestamp,
            nonce,
        } => binary_payload(0x19, cid_number, &signer_public_key, timestamp, nonce),
        SigningPayload::ScaleString(value) => {
            if value.len() > MAX_SIGNING_PAYLOAD_BYTES - 5 {
                return Err(invalid("SCALE字符串超过载荷上限"));
            }
            let mut bytes = Vec::with_capacity(value.len() + 5);
            encode_scale_compact_len(value.len(), &mut bytes)?;
            bytes.extend_from_slice(value.as_bytes());
            Ok(bytes)
        }
        SigningPayload::U64Le(value) => Ok(value.to_le_bytes().to_vec()),
    }
}

/// SDK 拥有的默认账户列表变更所用的不可变授权快照。 / Immutable authorization snapshot for the SDK-owned default-account list mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefaultAccountChangeAuthorization {
    expected_revision: u64,
    current_default_account_id: AccountId32,
    before_account_ids: Vec<AccountId32>,
    ordered_account_ids: Vec<AccountId32>,
    expires_at: u64,
    nonce: [u8; DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES],
    payload: Vec<u8>,
}

impl DefaultAccountChangeAuthorization {
    #[allow(clippy::too_many_arguments)]
    pub fn try_new(
        genesis_hash: Hash32,
        expected_revision: u64,
        current_default_account_id: AccountId32,
        before_account_ids: Vec<AccountId32>,
        ordered_account_ids: Vec<AccountId32>,
        expires_at: u64,
        nonce: [u8; DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES],
    ) -> ContractResult<Self> {
        validate_default_account_change(
            current_default_account_id,
            &before_account_ids,
            &ordered_account_ids,
        )?;
        if expires_at == 0 || expires_at > i64::MAX as u64 {
            return Err(invalid("默认账户授权期限超出跨平台整数范围"));
        }
        let mut payload = Vec::with_capacity(
            32 + 32 + 2 + ordered_account_ids.len() * 32 + 8 + DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES,
        );
        payload.extend_from_slice(genesis_hash.as_bytes());
        payload.extend_from_slice(current_default_account_id.as_bytes());
        encode_scale_compact_len(ordered_account_ids.len(), &mut payload)?;
        for account_id in &ordered_account_ids {
            payload.extend_from_slice(account_id.as_bytes());
        }
        payload.extend_from_slice(&expires_at.to_le_bytes());
        payload.extend_from_slice(&nonce);
        Ok(Self {
            expected_revision,
            current_default_account_id,
            before_account_ids,
            ordered_account_ids,
            expires_at,
            nonce,
            payload,
        })
    }

    pub const fn expected_revision(&self) -> u64 {
        self.expected_revision
    }

    pub const fn current_default_account_id(&self) -> AccountId32 {
        self.current_default_account_id
    }

    pub fn before_account_ids(&self) -> &[AccountId32] {
        &self.before_account_ids
    }

    pub fn ordered_account_ids(&self) -> &[AccountId32] {
        &self.ordered_account_ids
    }

    pub const fn expires_at(&self) -> u64 {
        self.expires_at
    }

    pub const fn nonce(&self) -> &[u8; DEFAULT_ACCOUNT_CHANGE_NONCE_BYTES] {
        &self.nonce
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    pub fn signing_intent(&self) -> ContractResult<SigningIntent> {
        SigningIntent::try_new(
            self.current_default_account_id,
            self.payload.clone(),
            SigningTransform::Blake2Domain(DEFAULT_ACCOUNT_CHANGE_DOMAIN.to_vec()),
        )
    }
}

pub fn blake2_256(bytes: &[u8]) -> ContractResult<[u8; 32]> {
    let mut output = [0_u8; 32];
    let mut hasher =
        Blake2bVar::new(output.len()).map_err(|_| payload_failure("无法初始化 blake2_256"))?;
    hasher.update(bytes);
    hasher
        .finalize_variable(&mut output)
        .map_err(|_| payload_failure("无法生成 blake2_256"))?;
    Ok(output)
}

fn validate_default_account_change(
    current_default_account_id: AccountId32,
    before_account_ids: &[AccountId32],
    ordered_account_ids: &[AccountId32],
) -> ContractResult<()> {
    if before_account_ids.is_empty()
        || before_account_ids.len() > MAX_DEFAULT_ACCOUNT_CHANGE_ACCOUNTS
        || before_account_ids.first().copied() != Some(current_default_account_id)
        || before_account_ids.len() != ordered_account_ids.len()
        || ordered_account_ids.first().copied() == Some(current_default_account_id)
    {
        return Err(invalid(
            "默认账户变更必须覆盖当前完整账户排列且首项确实改变",
        ));
    }
    let before = before_account_ids.iter().copied().collect::<BTreeSet<_>>();
    let ordered = ordered_account_ids.iter().copied().collect::<BTreeSet<_>>();
    if before.len() != before_account_ids.len()
        || ordered.len() != ordered_account_ids.len()
        || before != ordered
    {
        return Err(invalid("默认账户变更目标必须是当前账户的完整无重复排列"));
    }
    Ok(())
}

fn encode_scale_compact_len(length: usize, output: &mut Vec<u8>) -> ContractResult<()> {
    let length = u32::try_from(length).map_err(|_| invalid("SCALE长度超出u32"))?;
    if length < 1 << 6 {
        output.push((length << 2) as u8);
    } else if length < 1 << 14 {
        output.extend_from_slice(&(((length << 2) | 1) as u16).to_le_bytes());
    } else if length < 1 << 30 {
        output.extend_from_slice(&((length << 2) | 2).to_le_bytes());
    } else {
        return Err(invalid("SCALE长度超出已登记compact范围"));
    }
    Ok(())
}

fn payload_failure(message: &'static str) -> ContractError {
    ContractError::new(ContractErrorCode::Internal, message)
}
#[cfg(test)]
mod tests {
    //! 验证签名载荷原语、域隔离、账户绑定及非法载荷拒绝。 / Verify the signature load original language, domain isolation, account binding and illegal load rejection.

    use super::*;

    #[test]
    fn payload_primitives_keep_original_domains_layouts_and_compact_boundaries() {
        assert_eq!(
            encode_signing_payload(SigningPayload::BinaryPrefix { op_tag: 0x18 }).unwrap(),
            b"GMB\x18"
        );
        assert_eq!(
            encode_signing_payload(SigningPayload::Message {
                op_tag: 0x10,
                scale_payload: &[]
            })
            .unwrap(),
            blake2_256(b"GMB\x10").unwrap()
        );
        assert_eq!(
            encode_signing_payload(SigningPayload::U64Le(u64::MAX)).unwrap(),
            vec![255; 8]
        );
        assert_eq!(
            encode_signing_payload(SigningPayload::ScaleString("公民")).unwrap(),
            [vec![24], "公民".as_bytes().to_vec()].concat()
        );
        for (length, prefix) in [
            (63, vec![252]),
            (64, vec![1, 1]),
            (16383, vec![253, 255]),
            (16384, vec![2, 0, 1, 0]),
        ] {
            let text = "x".repeat(length);
            let encoded = encode_signing_payload(SigningPayload::ScaleString(&text)).unwrap();
            assert_eq!(&encoded[..prefix.len()], prefix.as_slice());
            assert_eq!(&encoded[prefix.len()..], text.as_bytes());
        }
        let role_access = encode_signing_payload(SigningPayload::RoleAccess {
            cid_number: "CID-7",
            institution_code: [1, 2, 3, 4],
            kind: 9,
            signer_public_key: [7; 32],
            timestamp: 0x0807060504030201,
            nonce: [8; 16],
        })
        .unwrap();
        assert_eq!(role_access.len(), 97);
        assert_eq!(&role_access[..9], b"GMB\x18CID-7");
        assert_eq!(&role_access[9..36], &[0; 27]);
        assert_eq!(&role_access[36..41], &[1, 2, 3, 4, 9]);
        assert_eq!(&role_access[41..73], &[7; 32]);
        assert_eq!(&role_access[73..81], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&role_access[81..], &[8; 16]);
        let clearing_decrypt = encode_signing_payload(SigningPayload::ClearingDecrypt {
            cid_number: "C",
            signer_public_key: [7; 32],
            timestamp: 1,
            nonce: [8; 16],
        })
        .unwrap();
        assert_eq!(clearing_decrypt.len(), 92);
        assert_eq!(&clearing_decrypt[..5], b"GMB\x19C");
        assert!(encode_signing_payload(SigningPayload::ClearingDecrypt {
            cid_number: "",
            signer_public_key: [7; 32],
            timestamp: 1,
            nonce: [8; 16],
        })
        .is_err());
        assert!(encode_signing_payload(SigningPayload::ClearingDecrypt {
            cid_number: &"x".repeat(33),
            signer_public_key: [7; 32],
            timestamp: 1,
            nonce: [8; 16],
        })
        .is_err());
    }

    fn account(byte: u8) -> AccountId32 {
        AccountId32::from_bytes([byte; 32])
    }

    #[test]
    fn transforms_have_exact_boundaries_and_domain_separation() {
        for length in [255, 256] {
            let payload = vec![0x55; length];
            let intent = SigningIntent::try_new(
                account(1),
                payload.clone(),
                SigningTransform::SubstrateSigningPayload,
            )
            .unwrap();
            assert_eq!(
                intent.signing_message().unwrap(),
                mldsa::review_message(account(1).as_bytes(), &payload)
            );
        }
        let payload = vec![0x55; 257];
        let intent = SigningIntent::try_new(
            account(1),
            payload.clone(),
            SigningTransform::SubstrateSigningPayload,
        )
        .unwrap();
        assert_eq!(
            intent.signing_message().unwrap(),
            mldsa::review_message(account(1).as_bytes(), &payload)
        );

        let first = SigningIntent::try_new(
            account(1),
            b"opaque".to_vec(),
            SigningTransform::Blake2Domain(b"consumer-a".to_vec()),
        )
        .unwrap();
        let second = SigningIntent::try_new(
            account(1),
            b"opaque".to_vec(),
            SigningTransform::Blake2Domain(b"consumer-b".to_vec()),
        )
        .unwrap();
        assert_ne!(
            first.signing_message().unwrap(),
            second.signing_message().unwrap()
        );
        assert_eq!(
            SigningIntent::try_new(account(1), b"raw".to_vec(), SigningTransform::Raw)
                .unwrap()
                .signing_message()
                .unwrap(),
            b"raw"
        );
    }

    #[test]
    fn three_unrelated_consumers_remain_opaque_to_the_contract() {
        let fixtures: &[(u16, &[u8])] = &[
            (7, b"reference-app:document"),
            (12, &[0xde, 0xad, 0xbe, 0xef]),
            (u16::MAX, b"travel-order-or-third-party-payload"),
        ];
        for (_, payload) in fixtures {
            let intent =
                SigningIntent::try_new(account(9), payload.to_vec(), SigningTransform::Raw).unwrap();
            assert_eq!(intent.payload(), *payload);
        }
    }

    #[test]
    fn invalid_payloads_and_domains_fail_closed() {
        assert!(SigningIntent::try_new(account(1), Vec::new(), SigningTransform::Raw).is_err());
        assert!(SigningIntent::try_new(
            account(1),
            vec![1],
            SigningTransform::Blake2Domain(Vec::new())
        )
        .is_err());
        assert!(SigningIntent::try_new(
            account(1),
            vec![1],
            SigningTransform::Blake2Domain(vec![0; MAX_SIGNING_DOMAIN_BYTES + 1])
        )
        .is_err());
    }

    #[test]
    fn default_account_payload_matches_the_independent_wallet_layout() {
        let before = vec![account(1), account(2), account(3)];
        let ordered = vec![account(2), account(1), account(3)];
        let authorization = DefaultAccountChangeAuthorization::try_new(
            Hash32::from_bytes([0xaa; 32]),
            41,
            account(1),
            before.clone(),
            ordered.clone(),
            99,
            [0xbb; 16],
        )
        .unwrap();
        let payload = authorization.payload();
        assert_eq!(&payload[..32], &[0xaa; 32]);
        assert_eq!(&payload[32..64], account(1).as_bytes());
        assert_eq!(payload[64], 3 << 2);
        assert_eq!(&payload[65..97], account(2).as_bytes());
        assert_eq!(
            &payload[payload.len() - 24..payload.len() - 16],
            &99_u64.to_le_bytes()
        );
        assert_eq!(&payload[payload.len() - 16..], &[0xbb; 16]);
        assert_eq!(authorization.before_account_ids(), before);
        assert_eq!(authorization.ordered_account_ids(), ordered);
        assert_eq!(
            authorization.signing_intent().unwrap().transform(),
            &SigningTransform::Blake2Domain(DEFAULT_ACCOUNT_CHANGE_DOMAIN.to_vec())
        );
    }

    #[test]
    fn u32_year_cid_uses_the_original_fixed_binary_slots() {
        // 规范 u32 最大年份 CID 恰好占满既有 32 字节；旧短 CID 金标仍保留在原测试中。 / The maximum year CID of the specification u32 happens to occupy the existing 32 bytes; the old short CID golden fixtures are still retained in the original test.
        let cid = "GD001-CGOVU-000000001-4294967295";
        assert_eq!(cid.len(), 32);
        let role_access = encode_signing_payload(SigningPayload::RoleAccess {
            cid_number: cid,
            institution_code: *b"CGOV",
            kind: 0,
            signer_public_key: [7; 32],
            timestamp: 123,
            nonce: [8; 16],
        })
        .unwrap();
        assert_eq!(role_access.len(), 97);
        assert_eq!(&role_access[4..36], cid.as_bytes());
        assert_eq!(&role_access[36..40], b"CGOV");
        assert_eq!(&role_access[41..73], &[7; 32]);
        assert_eq!(&role_access[73..81], &123u64.to_le_bytes());
        assert_eq!(&role_access[81..97], &[8; 16]);
        let clearing_decrypt = encode_signing_payload(SigningPayload::ClearingDecrypt {
            cid_number: cid,
            signer_public_key: [7; 32],
            timestamp: 123,
            nonce: [8; 16],
        })
        .unwrap();
        assert_eq!(clearing_decrypt.len(), 92);
        assert_eq!(&clearing_decrypt[4..36], cid.as_bytes());
        assert_eq!(&clearing_decrypt[36..68], &[7; 32]);
        assert_eq!(&clearing_decrypt[68..76], &123u64.to_le_bytes());
        assert_eq!(&clearing_decrypt[76..92], &[8; 16]);
    }

    #[test]
    fn v5_both_algorithms_keep_payload_bounds_and_bind_the_account() {
        let transform = SigningTransform::SubstrateSigningPayload;
        let payload = b"full review";
        for algorithm in [0, 1, 2] {
            let message =
                signing_message_for_account(account(1), payload, &transform, algorithm).unwrap();
            assert_eq!(
                message,
                mldsa::review_message(account(1).as_bytes(), payload)
            );
            assert_ne!(
                message,
                signing_message_for_account(account(2), payload, &transform, algorithm).unwrap()
            );
            assert!(signing_message_for_account(account(1), &[], &transform, algorithm).is_err());
            assert!(signing_message_for_account(
                account(1),
                &vec![1; MAX_SIGNING_PAYLOAD_BYTES + 1],
                &transform,
                algorithm
            )
            .is_err());
        }
        assert!(signing_message_for_account(account(1), payload, &transform, 3).is_err());
        assert!(apply_signing_transform(payload, &transform).is_err());
    }
}

// 密码学公开值类型与签名原语归同一实现，不保留签名器接口。 / The cryptographic public value type and the signature original language belong to the same implementation, and the signer interface is not retained.

/// 与当前 CitizenChain/Substrate 已验证实现逐字节一致的签名上下文。 / The signature context that has been verified to achieve byte-by-byte consistency with the current CitizenChain/Substrate.
pub const SR25519_SIGNING_CONTEXT: &[u8] = b"substrate";

/// Substrate 硬派生 junction 的 32 字节 chain code。 / Substrate the 32-byte chain code of hard-derived junction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DerivationJunction([u8; 32]);

impl DerivationJunction {
    pub const fn from_chain_code(chain_code: [u8; 32]) -> Self {
        Self(chain_code)
    }

    pub const fn chain_code(&self) -> &[u8; 32] {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sr25519PublicKey([u8; 32]);

impl Sr25519PublicKey {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl From<Sr25519PublicKey> for mldsa::AccountPublicKey {
    fn from(public: Sr25519PublicKey) -> Self {
        Self::Sr25519(*public.as_bytes())
    }
}

/// sr 公钥的32字节原值就是该算法的AccountId；转换后进入同一验签实现。 / The original value of 32 bytes of sr public key is the AccountId of the algorithm; after conversion, enter the same signature verification implementation.
impl From<Sr25519PublicKey> for AccountId32 {
    fn from(public: Sr25519PublicKey) -> Self {
        Self::from_bytes(*public.as_bytes())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sr25519Signature([u8; 64]);

impl Sr25519Signature {
    pub const fn from_bytes(bytes: [u8; 64]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }
}

/// 公开签名结果携带首次认证或冷签传输所需的 PQ 公钥，不携带私密材料。 / The public signature result carries the PQ public key required for the first authentication or cold signature transmission, and does not carry private materials.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccountSignature {
    Sr25519(Sr25519Signature),
    Mldsa65(std::sync::Arc<(mldsa::PublicKey, mldsa::Signature)>),
}
impl From<Sr25519Signature> for AccountSignature {
    fn from(value: Sr25519Signature) -> Self {
        Self::Sr25519(value)
    }
}
impl AccountSignature {
    pub const fn from_bytes(bytes: [u8; 64]) -> Self {
        Self::Sr25519(Sr25519Signature::from_bytes(bytes))
    }
    pub fn pq(public: mldsa::PublicKey, signature: mldsa::Signature) -> Self {
        Self::Mldsa65(std::sync::Arc::new((public, signature)))
    }
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Sr25519(value) => value.as_bytes(),
            Self::Mldsa65(value) => &value.1 .0,
        }
    }
    pub fn public_key(&self) -> Option<&mldsa::PublicKey> {
        match self {
            Self::Mldsa65(value) => Some(&value.0),
            _ => None,
        }
    }
    pub const fn algorithm(&self) -> u8 {
        match self {
            Self::Sr25519(_) => 1,
            Self::Mldsa65(_) => 2,
        }
    }
}

pub fn signing_message_for_account(
    account: AccountId32,
    payload: &[u8],
    transform: &SigningTransform,
    algorithm: u8,
) -> ContractResult<Vec<u8>> {
    if payload.is_empty() || payload.len() > MAX_SIGNING_PAYLOAD_BYTES {
        return Err(invalid("签名载荷长度必须位于 1..16MiB"));
    }
    transform.validate()?;
    if !matches!(algorithm, 0 | 1 | 2) {
        return Err(invalid("未知账户签名算法"));
    }
    if matches!(transform, SigningTransform::SubstrateSigningPayload) {
        Ok(mldsa::review_message(account.as_bytes(), payload).to_vec())
    } else {
        apply_signing_transform(payload, transform)
    }
}

impl AccountSignature {
    pub fn to_wire(&self) -> Vec<u8> {
        match self {
            Self::Sr25519(value) => value.as_bytes().to_vec(),
            Self::Mldsa65(value) => mldsa::encode_pq_signature(&value.0, &value.1),
        }
    }
    pub fn from_wire(bytes: &[u8]) -> ContractResult<Self> {
        let (public, signature) = mldsa::signature_parts(bytes).map_err(invalid)?;
        if public.is_none() {
            return Ok(Self::from_bytes(
                signature
                    .try_into()
                    .map_err(|_| invalid("签名类型转换失败"))?,
            ));
        }
        let (public, signature) = mldsa::decode_pq_signature(bytes).map_err(invalid)?;
        Ok(Self::pq(public, signature))
    }
}
use std::sync::Arc;
use crate::store::contract::EncryptedSecretBlobStore;
use crate::store::contract::WalletProfileStore;

use crate::wallet::vault::SecretVault;

use crate::error::EngineError;

use crate::wallet::wallet_operation_gate;
use crate::wallet::vault::require_secure_device;
use crate::wallet::model::current_account;

/// 独立签名服务只读取 SDK 安全账户归属资料，不创建钱包、不执行备份或账户管理。 / The independent signature service only reads the SDK security account ownership information, and does not create a wallet, backup or account management.
/// 与钱包共用操作门和 exact generation/owner 复核，秘密仅由金库解锁至可清零缓冲区。 / Share the wallet operation gate and exact generation/owner checks; only the vault unlocks secrets into zeroable buffers.
#[derive(Clone)]
pub(crate) struct SigningService {
    network:Arc<crate::chain::assets::ChainConfig>,
    operation_gate:Arc<futures::lock::Mutex<()>>,
    vault: Arc<dyn SecretVault>,
    profiles: Arc<dyn WalletProfileStore>,
    encrypted_secrets: Arc<dyn EncryptedSecretBlobStore>,
}

impl SigningService {
    pub(crate) fn new(
        network:Arc<crate::chain::assets::ChainConfig>,
        scope:&str,
        vault: Arc<dyn SecretVault>,
        profiles: Arc<dyn WalletProfileStore>,
        encrypted_secrets: Arc<dyn EncryptedSecretBlobStore>,
    ) -> Self {
        Self {
            network,
            operation_gate:wallet_operation_gate(scope),
            vault,
            profiles,
            encrypted_secrets,
        }
    }

    /// 使用指定本机账户进行 sr25519 签名；不存在任何私钥导出旁路。 / Use the designated local account to sign sr25519; there is no private key export bypass.
    pub async fn sign(
        &self,
        account_id: AccountId32,
        message: Vec<u8>,
    ) -> Result<AccountSignature, EngineError> {
        self.sign_guarded(account_id, message, &|| Ok(())).await
    }

    /// QR 在认证前后复查有效期与取消；已经派发的金库 future 必须实际排空。 / QR operations recheck expiry and cancellation before and after authentication; an already-dispatched vault future must actually drain.
    pub(crate) async fn sign_guarded(
        &self,
        account_id: AccountId32,
        message: Vec<u8>,
        ensure_current: &(dyn Fn() -> Result<(), EngineError> + Send + Sync),
    ) -> Result<AccountSignature, EngineError> {
        let gate_span = crate::transaction::diagnostic::Span::start("wallet_lock");
        let _guard = self.operation_gate.lock().await;
        gate_span.finish();
        self.sign_locked(account_id, message, ensure_current).await
    }

    pub(crate) async fn sign_intent_guarded(
        &self,
        intent: &crate::sign::SigningIntent,
        ensure_current: &(dyn Fn() -> Result<(), EngineError> + Send + Sync),
    ) -> Result<AccountSignature, EngineError> {
        let wait = crate::transaction::diagnostic::Span::start("sign_operation_gate_wait");
        let _guard = self.operation_gate.lock().await;
        wait.finish();
        self.sign_locked_transformed(
            intent.account_id(),
            intent.payload().to_vec(),
            ensure_current,
            Some(intent.transform()),
        )
        .await
    }

    pub(crate) async fn sign_locked(
        &self,
        account_id: AccountId32,
        message: Vec<u8>,
        ensure_current: &(dyn Fn() -> Result<(), EngineError> + Send + Sync),
    ) -> Result<AccountSignature, EngineError> {
        self.sign_locked_transformed(account_id, message, ensure_current, None)
            .await
    }

    /// 调用方已持有钱包操作锁，一次金库解封覆盖消息选择与签名。 / The caller already holds the wallet operation lock; one vault unseal covers message selection and signing.
    async fn sign_locked_transformed(
        &self,
        account_id: AccountId32,
        message: Vec<u8>,
        ensure_current: &(dyn Fn() -> Result<(), EngineError> + Send + Sync),
        transform: Option<&crate::sign::SigningTransform>,
    ) -> Result<AccountSignature, EngineError> {
        use crate::transaction::diagnostic;
        ensure_current()?;
        diagnostic::measure("sign_secure_device", require_secure_device(self.vault.as_ref())).await?;
        let (profile, account) = diagnostic::measure("sign_account_profile",
            current_account(self.network.cc58_prefix, self.profiles.as_ref(), account_id, None),
        ).await?;
        let snapshot = diagnostic::measure("sign_encrypted_secret",
            self.encrypted_secrets.load(account.secret_ref()),
        ).await?;
        let envelope = snapshot.envelope().cloned().ok_or_else(|| {
            EngineError::contract(
                ContractErrorCode::AuthenticationRequired,
                "指定账户的设备密文不存在",
            )
        })?;
        ensure_current()?;
        let vault_span = crate::transaction::diagnostic::Span::start("vault_open");
        let secret = self.vault.open(account.secret_ref(), envelope).await?;
        vault_span.finish();
        ensure_current()?;

        // 用户认证可能阻塞；解锁后再次核对 exact generation/owner，删除或重建不得越过签名。 / User authentication may be blocked; check exact generation/owner again after unlocking, and delete or rebuild must not cross the signature.
        let (_, current) = current_account(
            self.network.cc58_prefix,
            self.profiles.as_ref(),
            account_id,
            Some((profile.generation(), account.secret_ref().owner())),
        )
        .await?;
        if current.secret_ref() != account.secret_ref() {
            return Err(EngineError::contract(ContractErrorCode::Conflict,"签名账户 SecretRef 已改变"));
        }
        let message = if let Some(transform) = transform {
            let algorithm = if crate::sign::public_key(&secret)?.as_bytes() == account_id.as_bytes()
            {
                1
            } else {
                2
            };
            crate::sign::signing_message_for_account(account_id, &message, transform, algorithm)?
        } else {
            message
        };
        self.sign_verified_secret(account_id, &secret, message, ensure_current)
            .await
    }

    /// 普通签名与账户校验共用此入口，按账户派生来源调用对应的同步签名实现。 / Ordinary signatures and account verification share this entrance, and the corresponding synchronous signature is called according to the derived source of the account.
    pub(crate) async fn sign_verified_secret(
        &self,
        account_id: AccountId32,
        secret: &SecretBuffer,
        message: Vec<u8>,
        ensure_current: &(dyn Fn() -> Result<(), EngineError> + Send + Sync),
    ) -> Result<AccountSignature, EngineError> {
        ensure_current()?;
        let span = crate::transaction::diagnostic::Span::start("sr25519_sign");
        let result =
            crate::sign::sign_account(secret, account_id, &message).map_err(EngineError::from);
        if result.is_ok() {
            span.finish();
        }
        result
    }
}


#[allow(unsafe_code)]
pub(crate) mod abi {
    use std::ptr;

    use crate::abi::error::{FfiError, FfiResult};
    use crate::abi::ownership::{self, ResultPayload, SigningOutcomePayload};
    use crate::abi::value::*;
    use crate::abi::{accept_and_write, account_id_from_pointer, account_id_to_abi, copy_to_host,
        copy_view, ensure_copy_destination, ffi_status, require_output, utf8,
        validate_output_versioned, wrong_result, MAX_ABI_INPUT_BYTES};
    #[cfg(not(all(feature = "qr", feature = "wallet", feature = "signing")))]
    use crate::abi::module_unsupported;
    use crate::capability::Modules;
    use crate::wallet::model::WalletSignMode;
    use super::{SigningIntent, SigningTransform};

    /// 纯验签复用既有 sr25519 实现，无实例、金库或链资源，也不开放原始签名密钥。 / Pure signature verification reuses the existing sr25519 implementation without instance, vault, or chain resources, and exposes no raw signing key.
    ///
    /// # 安全 帐户视图和字节视图必须是可读的；out_valid必须是可写的。
    /// # Safety
    /// Account and byte views must be readable; out_valid must be writable.
    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_verify_signature(
        account_id: *const CitizenSdkAccountId,
        signature: CitizenSdkBytesView,
        message: CitizenSdkBytesView,
        out_valid: *mut u8,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_valid, "out_valid")?;
            #[cfg(not(feature = "signing"))]
            {
                let _ = (account_id, signature, message);
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "signing is not compiled into this build",
                ))
            }
            #[cfg(feature = "signing")]
            {
                use {crate::chain::AccountId32, crate::sign::AccountSignature};
                if account_id.is_null() {
                    return Err(FfiError::invalid("account_id is null"));
                }
                let signer_account_id = AccountId32::from_bytes(ptr::read(account_id).bytes);
                let signature = AccountSignature::from_wire(&copy_view(signature, "signature", 5261)?)?;
                let message = copy_view(message, "message", MAX_ABI_INPUT_BYTES)?;
                let valid = crate::sign::verify(signer_account_id, message, signature)?;
                ptr::write(out_valid, u8::from(valid));
                Ok(())
            }
        })
    }

    /// 载荷字段采用明确struct而不是Value覆盖：serde自动拒绝重复键、缺字段和未知字段。 / The load field is covered with explicit struct instead of Value: serde automatically rejects duplicate keys, missing fields and unknown fields.
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PayloadTagFields {
        op_tag: u8,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PayloadRoleAccessFields {
        cid_number: String,
        institution_code: String,
        kind: u8,
        signer_public_key: String,
        timestamp: String,
        nonce: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PayloadClearingDecryptFields {
        cid_number: String,
        signer_public_key: String,
        timestamp: String,
        nonce: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PayloadEmptyFields {}
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PayloadU64Fields {
        value: String,
    }

    fn payload_fields<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> FfiResult<T> {
        serde_json::from_slice(bytes).map_err(|_| FfiError::invalid("载荷字段结构无效"))
    }
    fn payload_hex<const N: usize>(text: &str) -> FfiResult<[u8; N]> {
        let raw = text
            .strip_prefix("0x")
            .ok_or_else(|| FfiError::invalid("载荷字节前缀无效"))?;
        if raw.len() != N * 2
            || !raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(FfiError::invalid("载荷字节长度或编码无效"));
        }
        let mut result = [0; N];
        for (index, pair) in raw.as_bytes().chunks_exact(2).enumerate() {
            let digit = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
            result[index] = (digit(pair[0]) << 4) | digit(pair[1]);
        }
        Ok(result)
    }
    fn payload_u64(text: &str) -> FfiResult<u64> {
        if text.is_empty()
            || (text.len() > 1 && text.starts_with('0'))
            || !text.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(FfiError::invalid("载荷整数必须是规范u64十进制"));
        }
        text.parse()
            .map_err(|_| FfiError::invalid("载荷整数超出u64"))
    }

    pub(crate) fn encode_payload(kind: u32, fields: &[u8], payload: &[u8]) -> FfiResult<Vec<u8>> {
        use {crate::sign::encode_signing_payload, crate::sign::SigningPayload};
        if !matches!(kind, 1 | 5) && !payload.is_empty() {
            return Err(FfiError::invalid("此载荷种类不接收附加字节"));
        }
        Ok(match kind {
            1 => {
                let f: PayloadTagFields = payload_fields(fields)?;
                encode_signing_payload(SigningPayload::Message {
                    op_tag: f.op_tag,
                    scale_payload: payload,
                })?
            }
            2 => {
                let f: PayloadTagFields = payload_fields(fields)?;
                encode_signing_payload(SigningPayload::BinaryPrefix { op_tag: f.op_tag })?
            }
            3 => {
                let f: PayloadRoleAccessFields = payload_fields(fields)?;
                encode_signing_payload(SigningPayload::RoleAccess {
                    cid_number: &f.cid_number,
                    institution_code: payload_hex(&f.institution_code)?,
                    kind: f.kind,
                    signer_public_key: payload_hex(&f.signer_public_key)?,
                    timestamp: payload_u64(&f.timestamp)?,
                    nonce: payload_hex(&f.nonce)?,
                })?
            }
            4 => {
                let f: PayloadClearingDecryptFields = payload_fields(fields)?;
                encode_signing_payload(SigningPayload::ClearingDecrypt {
                    cid_number: &f.cid_number,
                    signer_public_key: payload_hex(&f.signer_public_key)?,
                    timestamp: payload_u64(&f.timestamp)?,
                    nonce: payload_hex(&f.nonce)?,
                })?
            }
            5 => {
                let _: PayloadEmptyFields = payload_fields(fields)?;
                let text = std::str::from_utf8(payload)
                    .map_err(|_| FfiError::invalid("SCALE字符串必须是UTF8"))?;
                encode_signing_payload(SigningPayload::ScaleString(text))?
            }
            6 => {
                let f: PayloadU64Fields = payload_fields(fields)?;
                encode_signing_payload(SigningPayload::U64Le(payload_u64(&f.value)?))?
            }
            _ => return Err(FfiError::invalid("未知签名载荷原语")),
        })
    }

    #[no_mangle]
    pub unsafe extern "C" fn citizensdk_encode_signing_payload(
        payload_kind: u32,
        fields_json: CitizenSdkBytesView,
        payload_bytes: CitizenSdkBytesView,
        buffer: *mut u8,
        capacity: u64,
        out_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            let fields = copy_view(fields_json, "payload fields", 4096)?;
            let payload = copy_view(payload_bytes, "payload", MAX_ABI_INPUT_BYTES)?;
            let output = encode_payload(payload_kind, &fields, &payload)?;
            copy_to_host(&output, buffer, capacity, out_required)
        })
    }

    #[no_mangle]
    /// 在Rust中用选定的钱包帐户签署应用程序有效负载。 / Signs an application payload with the selected wallet account in Rust.
    ///
    /// # 安全 输入仅用于此调用，`out_request_id`是可写入的。
    /// # Safety
    /// Inputs are borrowed only for this call and `out_request_id` is writable.
    pub unsafe extern "C" fn citizensdk_sign_wallet_payload(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        message: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "signing"))]
        {
            let _ = (handle, account_id, message, out_request_id);
            ffi_status(|| {
                Err(FfiError::new(
                    CitizenSdkErrorCode::Unsupported,
                    "当前构建不包含所需模块",
                ))
            })
        }
        #[cfg(feature = "signing")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                let message = copy_view(message, "signing message", MAX_ABI_INPUT_BYTES)?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let signature = runtime
                        .drive_local(runtime.engine().sign_wallet_payload(account_id, message))??;
                    Ok(ResultPayload::Signature(signature))
                })
            })
        }
    }

    fn signing_transform(kind: u32, domain: Vec<u8>) -> FfiResult<SigningTransform> {
        match kind {
            value if value == CitizenSdkSigningTransform::Raw as u32 => {
                if !domain.is_empty() {
                    return Err(FfiError::invalid("raw transform 不接受 domain"));
                }
                Ok(SigningTransform::Raw)
            }
            value if value == CitizenSdkSigningTransform::SubstrateSigningPayload as u32 => {
                if !domain.is_empty() {
                    return Err(FfiError::invalid(
                        "substrate signing payload transform 不接受 domain",
                    ));
                }
                Ok(SigningTransform::SubstrateSigningPayload)
            }
            value if value == CitizenSdkSigningTransform::Blake2Domain as u32 => {
                let transform = SigningTransform::Blake2Domain(domain);
                transform.validate().map_err(FfiError::from)?;
                Ok(transform)
            }
            _ => Err(FfiError::invalid("未知 signing transform")),
        }
    }

    fn external_transport(value: u32) -> FfiResult<CitizenSdkExternalSignerTransport> {
        match value {
            0 => Ok(CitizenSdkExternalSignerTransport::None),
            1 => Ok(CitizenSdkExternalSignerTransport::QrV1),
            _ => Err(FfiError::invalid("未知 external signer transport")),
        }
    }

    #[no_mangle]
    /// 启动一个独立于产品的签名意图，并将其从存储的WalletState路由。 / Starts one product-independent signing intent and routes it from stored WalletState.
    ///
    /// # 安全 所有输入视图仅用于此调用；`out_request_id`必须是可写的。
    /// # Safety
    /// All input views are borrowed only for this call; `out_request_id` must be writable.
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "C" fn citizensdk_begin_signing(
        handle: CitizenSdkHandle,
        account_id: *const CitizenSdkAccountId,
        payload: CitizenSdkBytesView,
        transform: u32,
        domain: CitizenSdkBytesView,
        external_signer_transport: u32,
        opaque_action: u16,
        ttl_seconds: u64,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(all(feature = "wallet", feature = "signing")))]
        {
            let _ = (
                handle,
                account_id,
                payload,
                transform,
                domain,
                external_signer_transport,
                opaque_action,
                ttl_seconds,
                out_request_id,
            );
            ffi_status(|| Err(module_unsupported("wallet signing")))
        }
        #[cfg(all(feature = "wallet", feature = "signing"))]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                let account_id = account_id_from_pointer(account_id, "account_id")?;
                let payload = copy_view(payload, "opaque signing payload", MAX_ABI_INPUT_BYTES)?;
                let domain = copy_view(
                    domain,
                    "signing domain",
                    crate::sign::MAX_SIGNING_DOMAIN_BYTES,
                )?;
                let transform = signing_transform(transform, domain)?;
                let transport = external_transport(external_signer_transport)?;
                if ttl_seconds == 0 || ttl_seconds > crate::sign::MAX_EXTERNAL_SIGNING_TTL_SECONDS {
                    return Err(FfiError::invalid("签名期限超出协议允许范围"));
                }
                let intent = SigningIntent::try_new(account_id, payload, transform)?;
                accept_and_write(runtime, out_request_id, move |runtime, _, _| {
                    runtime.refresh_local_wallet_capabilities()?;
                    let mode = runtime
                        .drive_local(runtime.engine().wallet_account_sign_mode(account_id))??
                        .ok_or_else(|| {
                            FfiError::new(CitizenSdkErrorCode::NotFound, "签名账户不存在")
                        })?;
                    match mode {
                        WalletSignMode::Hot => {
                            let completion =
                                runtime.drive_local(runtime.engine().sign_wallet_intent(intent))??;
                            Ok(ResultPayload::SigningOutcome(
                                SigningOutcomePayload::Completed(completion),
                            ))
                        }
                        WalletSignMode::Cold => {
                            if transport != CitizenSdkExternalSignerTransport::QrV1 {
                                return Err(FfiError::new(
                                    CitizenSdkErrorCode::Unsupported,
                                    "冷账户需要明确选择可用 external signer transport",
                                ));
                            }
                            #[cfg(not(feature = "qr"))]
                            {
                                let _ = (opaque_action, ttl_seconds, intent);
                                Err(module_unsupported("qr external signer transport"))
                            }
                            #[cfg(feature = "qr")]
                            {
                                if !runtime.has_modules(Modules::QR) {
                                    return Err(FfiError::new(
                                        CitizenSdkErrorCode::Unsupported,
                                        "实例没有 QR external signer transport",
                                    ));
                                }
                                let pending = crate::abi::qr::create_external_qr_session(
                                    handle,
                                    opaque_action,
                                    &intent,
                                    ttl_seconds,
                                )?;
                                Ok(ResultPayload::SigningOutcome(
                                    SigningOutcomePayload::ExternalPending(pending),
                                ))
                            }
                        }
                    }
                })
            })
        }
    }

    #[no_mangle]
    /// 接受并验证确切的例项本地外部签名会话的一个响应。 / Accepts and verifies one response for the exact instance-local external signing session.
    ///
    /// # 安全 文本视图仅用于此呼叫；`out_request_id`必须是可写的。
    /// # Safety
    /// Text views are borrowed only for this call; `out_request_id` must be writable.
    pub unsafe extern "C" fn citizensdk_consume_external_signature(
        handle: CitizenSdkHandle,
        session_id: CitizenSdkBytesView,
        response: CitizenSdkBytesView,
        out_request_id: *mut CitizenSdkRequestId,
    ) -> i32 {
        #[cfg(not(feature = "qr"))]
        {
            let _ = (handle, session_id, response, out_request_id);
            ffi_status(|| Err(module_unsupported("qr external signer transport")))
        }
        #[cfg(feature = "qr")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                if !runtime.has_modules(Modules::QR) {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Unsupported,
                        "实例没有 QR external signer transport",
                    ));
                }
                let session_id = utf8(session_id, "signing session_id", 128)?;
                let response = utf8(
                    response,
                    "external signing response",
                    crate::qr::MAX_QR_JSON_BYTES,
                )?;
                accept_and_write(runtime, out_request_id, move |_, _, _| {
                    let completion = crate::abi::qr::consume_external_qr_session(
                        handle,
                        &session_id,
                        &response,
                    )?;
                    Ok(ResultPayload::SigningOutcome(
                        SigningOutcomePayload::Completed(completion),
                    ))
                })
            })
        }
    }

    #[no_mangle]
    /// 取消未消耗的统一签名或默认帐户外部会话。 / Cancels an unconsumed unified signing or default-account external session.
    ///
    /// # 安全 `session_id`是借用的，`out_cancelled`必须是可写一个字节的。
    /// # Safety
    /// `session_id` is borrowed and `out_cancelled` must be writable for one byte.
    pub unsafe extern "C" fn citizensdk_cancel_signing_session(
        handle: CitizenSdkHandle,
        session_id: CitizenSdkBytesView,
        out_cancelled: *mut u8,
    ) -> i32 {
        #[cfg(not(feature = "qr"))]
        {
            let _ = (handle, session_id, out_cancelled);
            ffi_status(|| Err(module_unsupported("qr external signer transport")))
        }
        #[cfg(feature = "qr")]
        {
            ffi_status(|| {
                let runtime = crate::abi::ownership::get_instance(handle)?;
                if !runtime.has_modules(Modules::QR) {
                    return Err(FfiError::new(
                        CitizenSdkErrorCode::Unsupported,
                        "实例没有 QR external signer transport",
                    ));
                }
                require_output(out_cancelled, "out_cancelled")?;
                let session_id = utf8(session_id, "signing session_id", 128)?;
                let cancelled =
                    crate::abi::qr::cancel_unified_signing_session(handle, &session_id)?;
                ptr::write(out_cancelled, u8::from(cancelled));
                Ok(())
            })
        }
    }

    #[no_mangle]
    /// 在任何写入之前，复制一个通用签名结果，所有变量输出都预先检查过。 / Copies one generic signing outcome with all variable outputs preflighted before any write.
    ///
    /// # 安全 `out_info`是版本化/可写入的，所有缓冲/所需对都遵循公共副本合同。
    /// # Safety
    /// `out_info` is versioned/writable and all buffer/required pairs follow the public copy contract.
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "C" fn citizensdk_result_get_signing_outcome(
        result: CitizenSdkResultHandle,
        out_info: *mut CitizenSdkSigningOutcomeInfo,
        signature_buffer: *mut u8,
        signature_capacity: u64,
        out_signature_required: *mut u64,
        session_id_buffer: *mut u8,
        session_id_capacity: u64,
        out_session_id_required: *mut u64,
        transport_request_buffer: *mut u8,
        transport_request_capacity: u64,
        out_transport_request_required: *mut u64,
    ) -> i32 {
        ffi_status(|| {
            validate_output_versioned(out_info, "signing outcome info")?;
            let owned = ownership::get(result)?;
            let ResultPayload::SigningOutcome(outcome) = &owned.payload else {
                return Err(wrong_result("signing outcome"));
            };
            let signature_wire = match outcome { SigningOutcomePayload::Completed(completion) => completion.signature().to_wire(), _ => Vec::new() };
            let (info, signature, session_id, transport_request) = match outcome {
                SigningOutcomePayload::Completed(completion) => (
                    CitizenSdkSigningOutcomeInfo {
                        status: CitizenSdkSigningOutcomeStatus::Completed as u32,
                        transport: CitizenSdkExternalSignerTransport::None as u32,
                        account_id: account_id_to_abi(completion.account_id()),
                        payload_hash: completion.payload_hash().into_bytes(),
                        signature_len: signature_wire.len() as u64,
                        ..CitizenSdkSigningOutcomeInfo::default()
                    },
                    signature_wire.as_slice(),
                    &[][..],
                    &[][..],
                ),
                SigningOutcomePayload::ExternalPending(pending) => (
                    CitizenSdkSigningOutcomeInfo {
                        status: CitizenSdkSigningOutcomeStatus::ExternalPending as u32,
                        transport: CitizenSdkExternalSignerTransport::QrV1 as u32,
                        account_id: account_id_to_abi(pending.account_id),
                        payload_hash: pending.payload_hash.into_bytes(),
                        expires_at: pending.expires_at,
                        session_id_len: pending.session_id.len() as u64,
                        transport_request_len: pending.transport_request.len() as u64,
                        ..CitizenSdkSigningOutcomeInfo::default()
                    },
                    &[][..],
                    pending.session_id.as_bytes(),
                    pending.transport_request.as_bytes(),
                ),
            };
            copy_three(
                signature,
                signature_buffer,
                signature_capacity,
                out_signature_required,
                session_id,
                session_id_buffer,
                session_id_capacity,
                out_session_id_required,
                transport_request,
                transport_request_buffer,
                transport_request_capacity,
                out_transport_request_required,
            )?;
            ptr::write(out_info, info);
            Ok(())
        })
    }

    #[no_mangle]
    /// 复制 64 字节 sr25519 签名，不返回任何签名秘密。 / Copies a 64-byte sr25519 signature; no signing secret is returned.
    ///
    /// # 安全 `out_signature_64`必须精确写64字节。
    /// # Safety
    /// `out_signature_64` must be writable for exactly 64 bytes.
    pub unsafe extern "C" fn citizensdk_result_get_signature(
        result: CitizenSdkResultHandle,
        out_signature_64: *mut u8,
    ) -> i32 {
        ffi_status(|| {
            require_output(out_signature_64, "out_signature_64")?;
            let owned = ownership::get(result)?;
            let ResultPayload::Signature(signature) = owned.payload else {
                return Err(wrong_result("sr25519 signature"));
            };
            if signature.as_bytes().len() != 64 { return Err(FfiError::invalid("ML-DSA signature requires the bounded bytes getter")) }
            ptr::copy_nonoverlapping(signature.as_bytes().as_ptr(), out_signature_64, 64);
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn copy_three(
        first: &[u8],
        first_buffer: *mut u8,
        first_capacity: u64,
        first_required: *mut u64,
        second: &[u8],
        second_buffer: *mut u8,
        second_capacity: u64,
        second_required: *mut u64,
        third: &[u8],
        third_buffer: *mut u8,
        third_capacity: u64,
        third_required: *mut u64,
    ) -> FfiResult<()> {
        require_output(first_required, "first_required")?;
        require_output(second_required, "second_required")?;
        require_output(third_required, "third_required")?;
        ensure_copy_destination(first, first_buffer, first_capacity, "first")?;
        ensure_copy_destination(second, second_buffer, second_capacity, "second")?;
        ensure_copy_destination(third, third_buffer, third_capacity, "third")?;
        ptr::write(first_required, first.len() as u64);
        ptr::write(second_required, second.len() as u64);
        ptr::write(third_required, third.len() as u64);
        if !first.is_empty() && !first_buffer.is_null() {
            ptr::copy_nonoverlapping(first.as_ptr(), first_buffer, first.len());
        }
        if !second.is_empty() && !second_buffer.is_null() {
            ptr::copy_nonoverlapping(second.as_ptr(), second_buffer, second.len());
        }
        if !third.is_empty() && !third_buffer.is_null() {
            ptr::copy_nonoverlapping(third.as_ptr(), third_buffer, third.len());
        }
        Ok(())
    }

    #[no_mangle]
    /// 复制携带算法所需公钥的签名信封，输出缓冲区由调用方持有。 / Copy the signature envelope carrying the public key required by the algorithm, and the output buffer is held by the caller.
    /// # 安全要求 / # Safety requirements
    /// 输出缓冲区须在声明容量内可写，所需长度指针也须可写。 / The output buffer must be writeable within the declared capacity, and the required length pointer must also be writeable.
    pub unsafe extern "C" fn citizensdk_result_get_signature_bytes(result: CitizenSdkResultHandle, buffer: *mut u8, capacity: u64, required: *mut u64) -> i32 {
        ffi_status(|| {
            let owned = ownership::get(result)?;
            let ResultPayload::Signature(signature) = &owned.payload else { return Err(wrong_result("signature")) };
            copy_to_host(&signature.to_wire(), buffer, capacity, required)
        })
    }

    #[no_mangle]
    pub extern "C" fn citizensdk_default_account_algorithm() -> u32 { mldsa::AccountAlgorithm::default() as u32 }
}
