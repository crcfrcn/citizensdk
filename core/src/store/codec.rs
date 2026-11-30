//! 编解码带版本和域隔离摘要的宿主持久记录，并校验载荷边界。 / Encode and decode the host persistent record with version and domain isolation summary, and check the load boundary.

use sha2::Digest;
use sha2::Sha256;

use crate::chain::AccountId32;
use crate::wallet::model::MAX_CLEANUP_QUEUE;
use crate::chain::BlockFinality;
use crate::store::contract::ChainDatabaseSnapshot;
use crate::chain::ChainIdentity;
use crate::error::ContractErrorCode;
use crate::transaction::DispatchFailure;
use crate::store::contract::EncryptedSecretBlobSnapshot;
use crate::store::contract::EncryptedSecretBlobState;
use crate::wallet::vault::EncryptedSecretEnvelope;
use crate::transaction::ExecutionConclusion;
use crate::chain::ExportedChainState;
use crate::chain::FinalizedBlockRef;
use crate::chain::Hash32;
use crate::wallet::vault::Hash32Bytes;
use crate::transaction::HistoryTransactionStatus;
use crate::transaction::ModuleDispatchFailure;
use crate::chain::RuntimeContext;
use crate::chain::RuntimeVersion;
use crate::wallet::vault::SecretKind;
use crate::wallet::vault::SecretOwner;
use crate::wallet::vault::SecretRef;
use crate::transaction::TransactionExecutionId;
use crate::transaction::TransactionExecutionRecord;
use crate::wallet::vault::VaultGeneration;
use crate::chain::VerifiedBlockRef;
use crate::wallet::model::WalletCleanupPlan;
use crate::wallet::model::WalletOrigin;
use crate::wallet::model::WalletProfile;
use crate::wallet::model::WalletProvisioningPlan;
use crate::wallet::model::WalletRecord;
use crate::wallet::model::WalletRecordAccount;
use crate::wallet::model::WalletState;
use crate::wallet::model::MAX_COLD_WALLET_ACCOUNTS;
use crate::store::contract::MAX_PERSISTED_RUNTIME_METADATA_BYTES;
use crate::wallet::model::MAX_WALLET_ACCOUNTS;

const HOST_RECORD_MAGIC: [u8; 4] = *b"CSHR";
pub const HOST_RECORD_FORMAT_VERSION: u16 = 1;
const HOST_RECORD_HEADER_LEN: usize = 56;
const HOST_RECORD_FLAGS_NONE: u32 = 0;
const HOST_RECORD_DIGEST_OFFSET: usize = 24;
const HOST_RECORD_DIGEST_LEN: usize = 32;
const HOST_RECORD_DIGEST_DOMAIN: &[u8] = b"CitizenSDK host record\0";
const TYPED_PAYLOAD_VERSION: u16 = 1;
/// 钱包名称和付款选择随目录原子保存；只读v3，拒绝旧格式而不迁移或当作空钱包。 / The wallet name and payment selection are saved with the directory atom; read-only v3, reject the old format without migration or as an empty wallet.
const WALLET_TYPED_PAYLOAD_VERSION: u16 = 3;
const MAX_CHAIN_ID_BYTES: usize = 128;
const RUNTIME_CONTEXT_FIXED_TYPED_BYTES: usize = 55;
const MAX_ORDERED_WALLET_ACCOUNTS: usize = MAX_WALLET_ACCOUNTS + MAX_COLD_WALLET_ACCOUNTS;
const MAX_NAME_STORED_BYTES: usize = 120;
const MAX_CC58_BYTES: usize = 128;
const MAX_POOL_REASON_BYTES: usize = 1024;
const MAX_PALLET_NAME_BYTES: usize = 128;
const MAX_ENCRYPTED_ENVELOPE_BYTES: usize = 64 * 1024;

/// The five storage contracts have deliberately separate public callbacks.
/// This discriminant protects their persisted representations; it is not a
/// license to expose a generic `(domain, key, bytes)` host API.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HostRecordDomain {
    ChainDatabase = 1,
    RuntimeCache = 2,
    WalletProfile = 3,
    TransactionHistory = 4,
    EncryptedSecretBlob = 5,
}

impl HostRecordDomain {
    /// 在任何拥有的结果之前接受的最大序列化类型有效载荷是 分配的。 限制是故意独立于每个合同的。
    /// Maximum serialized typed payload accepted before any owned result is
    /// allocated.  The limits are intentionally independent per contract.
    pub const fn max_payload_bytes(self) -> usize {
        match self {
            // Engine 当前将已验证轻客户端数据库限制为 256 KiB；外层信封允许有界的结构开销。
            // The verified light-client database is currently capped at 256
            // KiB by Engine.  The envelope allows bounded schema overhead.
            Self::ChainDatabase => 512 * 1024,
            // 四个平台的 SQLite store 都把完整 record 限制为 8 MiB；这里扣除 / The SQLite store of all four platforms limits the complete record to 8 MiB; deduct here
            // host envelope，让 codec 的 encoded 上限与真实持久化边界一致。 / Host envelope, so that the encoded upper limit of codec is consistent with the real persistence boundary.
            Self::RuntimeCache => {
                MAX_PERSISTED_RUNTIME_METADATA_BYTES + RUNTIME_CONTEXT_FIXED_TYPED_BYTES
            }
            // 热点和仅公开的冷帐户描述符以及生命周期 计划仍然不受历史增长的限制。
            // Hot and public-only cold account descriptors plus lifecycle
            // plans remain bounded independently of history growth.
            Self::WalletProfile => 1024 * 1024,
            // 历史是最持久的记录，并且仍然很难 敌对/腐败的主机响应的分配上限。
            // History is the largest durable record and still has a hard
            // allocation ceiling for hostile/corrupt host responses.
            Self::TransactionHistory => 32 * 1024 * 1024,
            // 只包含经过认证的加密信封与墓碑元数据，绝不包含秘密明文。
            // This contains only an authenticated encrypted envelope and
            // tombstone metadata, never plaintext secret material.
            Self::EncryptedSecretBlob => 64 * 1024,
        }
    }

    pub const fn max_encoded_record_bytes(self) -> usize {
        HOST_RECORD_HEADER_LEN + self.max_payload_bytes()
    }

    const fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::ChainDatabase),
            2 => Some(Self::RuntimeCache),
            3 => Some(Self::WalletProfile),
            4 => Some(Self::TransactionHistory),
            5 => Some(Self::EncryptedSecretBlob),
            _ => None,
        }
    }
}

/// 验证不透明主机记录时使用的稳定失败类别。 / Stable failure categories used while validating an opaque host record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostCodecErrorKind {
    Malformed,
    UnsupportedVersion,
    UnknownDomain,
    DomainMismatch,
    PayloadTooLarge,
    LengthMismatch,
    IntegrityMismatch,
}

/// 错误不包含持久的字节，因此可以安全地传播。 / An error contains no persisted bytes and is therefore safe to propagate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostCodecError {
    kind: HostCodecErrorKind,
    message: &'static str,
}

impl HostCodecError {
    const fn new(kind: HostCodecErrorKind, message: &'static str) -> Self {
        Self { kind, message }
    }

    pub const fn kind(&self) -> HostCodecErrorKind {
        self.kind
    }

    pub const fn message(&self) -> &'static str {
        self.message
    }

    /// 将编解码器故障映射到已经冻结的公共错误词汇。 / Maps codec failures to the already frozen public error vocabulary.
    pub const fn contract_code(&self) -> ContractErrorCode {
        match self.kind {
            HostCodecErrorKind::IntegrityMismatch | HostCodecErrorKind::DomainMismatch => {
                ContractErrorCode::Integrity
            }
            HostCodecErrorKind::PayloadTooLarge => ContractErrorCode::InvalidArgument,
            HostCodecErrorKind::Malformed
            | HostCodecErrorKind::UnsupportedVersion
            | HostCodecErrorKind::UnknownDomain
            | HostCodecErrorKind::LengthMismatch => ContractErrorCode::Decode,
        }
    }
}

impl std::fmt::Display for HostCodecError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for HostCodecError {}

/// 成功解码的记录借用了呼叫者拥有的信封。 不是 在所有结构检查通过之前，会创建额外的有效负载缓冲区。
/// A successfully decoded record borrows the caller-owned envelope.  No
/// additional payload buffer is created before all structural checks pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodedHostRecord<'a> {
    domain: HostRecordDomain,
    payload: &'a [u8],
}

impl<'a> DecodedHostRecord<'a> {
    pub const fn domain(self) -> HostRecordDomain {
        self.domain
    }

    pub const fn payload(self) -> &'a [u8] {
        self.payload
    }
}

/// 为其专用存储编码一个已序列化的类型值。 / Encodes one already-serialized typed value for its dedicated store.
pub fn encode_host_record(
    domain: HostRecordDomain,
    payload: &[u8],
) -> Result<Vec<u8>, HostCodecError> {
    validate_payload_len(domain, payload.len())?;
    let encoded_len = HOST_RECORD_HEADER_LEN
        .checked_add(payload.len())
        .ok_or_else(|| {
            HostCodecError::new(
                HostCodecErrorKind::PayloadTooLarge,
                "host record encoded length overflowed",
            )
        })?;
    let payload_len = u64::try_from(payload.len()).map_err(|_| {
        HostCodecError::new(
            HostCodecErrorKind::PayloadTooLarge,
            "host record payload length cannot be represented",
        )
    })?;

    let mut encoded = Vec::with_capacity(encoded_len);
    encoded.extend_from_slice(&HOST_RECORD_MAGIC);
    encoded.extend_from_slice(&HOST_RECORD_FORMAT_VERSION.to_le_bytes());
    encoded.extend_from_slice(&(HOST_RECORD_HEADER_LEN as u16).to_le_bytes());
    encoded.extend_from_slice(&(domain as u32).to_le_bytes());
    encoded.extend_from_slice(&HOST_RECORD_FLAGS_NONE.to_le_bytes());
    encoded.extend_from_slice(&payload_len.to_le_bytes());
    let digest = record_digest(domain, payload_len, payload);
    encoded.extend_from_slice(&digest);
    encoded.extend_from_slice(payload);
    debug_assert_eq!(encoded.len(), encoded_len);
    Ok(encoded)
}

/// 仅当不透明记录属于确切键入的回调时，才对它进行解码 要求它。
/// Decodes an opaque record only when it belongs to the exact typed callback
/// that requested it.
pub fn decode_host_record<'a>(
    expected_domain: HostRecordDomain,
    encoded: &'a [u8],
) -> Result<DecodedHostRecord<'a>, HostCodecError> {
    if encoded.len() < HOST_RECORD_HEADER_LEN {
        return Err(HostCodecError::new(
            HostCodecErrorKind::Malformed,
            "host record is shorter than its fixed header",
        ));
    }
    if encoded[..4] != HOST_RECORD_MAGIC {
        return Err(HostCodecError::new(
            HostCodecErrorKind::Malformed,
            "host record magic is invalid",
        ));
    }

    let version = read_u16(encoded, 4);
    if version != HOST_RECORD_FORMAT_VERSION {
        return Err(HostCodecError::new(
            HostCodecErrorKind::UnsupportedVersion,
            "host record format version is unsupported",
        ));
    }
    if usize::from(read_u16(encoded, 6)) != HOST_RECORD_HEADER_LEN {
        return Err(HostCodecError::new(
            HostCodecErrorKind::Malformed,
            "host record header length is invalid",
        ));
    }

    let stored_domain = HostRecordDomain::from_u32(read_u32(encoded, 8)).ok_or_else(|| {
        HostCodecError::new(
            HostCodecErrorKind::UnknownDomain,
            "host record domain is unknown",
        )
    })?;
    if stored_domain != expected_domain {
        return Err(HostCodecError::new(
            HostCodecErrorKind::DomainMismatch,
            "host record belongs to a different typed store",
        ));
    }
    if read_u32(encoded, 12) != HOST_RECORD_FLAGS_NONE {
        return Err(HostCodecError::new(
            HostCodecErrorKind::Malformed,
            "host record reserved flags are nonzero",
        ));
    }

    let declared_len_u64 = read_u64(encoded, 16);
    let declared_len = usize::try_from(declared_len_u64).map_err(|_| {
        HostCodecError::new(
            HostCodecErrorKind::PayloadTooLarge,
            "host record payload length exceeds this platform",
        )
    })?;
    validate_payload_len(stored_domain, declared_len)?;
    let expected_len = HOST_RECORD_HEADER_LEN
        .checked_add(declared_len)
        .ok_or_else(|| {
            HostCodecError::new(
                HostCodecErrorKind::PayloadTooLarge,
                "host record encoded length overflowed",
            )
        })?;
    if encoded.len() != expected_len {
        return Err(HostCodecError::new(
            HostCodecErrorKind::LengthMismatch,
            "host record payload length does not match its envelope",
        ));
    }

    let payload = &encoded[HOST_RECORD_HEADER_LEN..];
    let expected_digest = record_digest(stored_domain, declared_len_u64, payload);
    let stored_digest =
        &encoded[HOST_RECORD_DIGEST_OFFSET..HOST_RECORD_DIGEST_OFFSET + HOST_RECORD_DIGEST_LEN];
    if stored_digest != &expected_digest[..] {
        return Err(HostCodecError::new(
            HostCodecErrorKind::IntegrityMismatch,
            "host record corruption digest does not match",
        ));
    }

    Ok(DecodedHostRecord {
        domain: stored_domain,
        payload,
    })
}

fn validate_payload_len(
    domain: HostRecordDomain,
    payload_len: usize,
) -> Result<(), HostCodecError> {
    if payload_len > domain.max_payload_bytes() {
        return Err(HostCodecError::new(
            HostCodecErrorKind::PayloadTooLarge,
            "host record exceeds the typed store payload limit",
        ));
    }
    Ok(())
}

fn record_digest(domain: HostRecordDomain, payload_len: u64, payload: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(HOST_RECORD_DIGEST_DOMAIN);
    hasher.update(HOST_RECORD_FORMAT_VERSION.to_le_bytes());
    hasher.update((domain as u32).to_le_bytes());
    hasher.update(payload_len.to_le_bytes());
    hasher.update(payload);
    hasher.finalize().into()
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

// ------------------------------------------------------------------------ 严格打字的有效负载编解码器。 这些功能是唯一的翻译 在主机拥有的不透明记录和合同层值对象之间。
// -------------------------------------------------------------------------
// Strict typed payload codecs.  These functions are the only translation
// between host-owned opaque records and contracts-layer value objects.

pub fn encode_chain_database_snapshot(
    snapshot: &ChainDatabaseSnapshot,
) -> Result<Vec<u8>, HostCodecError> {
    encode_typed(HostRecordDomain::ChainDatabase, |writer| {
        writer.u64(snapshot.revision());
        writer.bool(snapshot.state().is_some());
        if let Some(state) = snapshot.state() {
            writer.string(state.identity().chain_id(), MAX_CHAIN_ID_BYTES)?;
            writer.string(state.identity().protocol_id(), MAX_CHAIN_ID_BYTES)?;
            writer.fixed(state.identity().genesis_hash().as_bytes());
            writer.u32(state.format_version());
            encode_finalized_block(writer, state.finalized());
            writer.bytes(state.database(), 256 * 1024)?;
        }
        Ok(())
    })
}

pub fn decode_chain_database_snapshot(
    encoded: &[u8],
) -> Result<ChainDatabaseSnapshot, HostCodecError> {
    decode_typed(HostRecordDomain::ChainDatabase, encoded, |reader| {
        let revision = reader.u64()?;
        let state = if reader.bool()? {
            let identity = ChainIdentity::try_new(
                reader.string(MAX_CHAIN_ID_BYTES)?,
                reader.string(MAX_CHAIN_ID_BYTES)?,
                Hash32::from_bytes(reader.fixed()?),
            )
            .map_err(|_| model_integrity("persisted chain identity is invalid"))?;
            let format_version = reader.u32()?;
            let finalized = decode_finalized_block(reader)?;
            let database = reader.bytes(256 * 1024)?;
            Some(
                ExportedChainState::try_new(identity, format_version, finalized, database)
                    .map_err(|_| model_integrity("persisted chain state is invalid"))?,
            )
        } else {
            None
        };
        Ok(ChainDatabaseSnapshot::new(revision, state))
    })
}

pub fn encode_runtime_context(context: &RuntimeContext) -> Result<Vec<u8>, HostCodecError> {
    if context.metadata().len() > MAX_PERSISTED_RUNTIME_METADATA_BYTES {
        return Err(HostCodecError::new(
            HostCodecErrorKind::PayloadTooLarge,
            "runtime metadata exceeds the persistent cache capacity",
        ));
    }
    encode_typed(HostRecordDomain::RuntimeCache, |writer| {
        encode_block(writer, context.block());
        writer.u32(context.version().spec_version());
        writer.u32(context.version().transaction_version());
        writer.bytes(context.metadata(), MAX_PERSISTED_RUNTIME_METADATA_BYTES)
    })
}

pub fn decode_runtime_context(encoded: &[u8]) -> Result<RuntimeContext, HostCodecError> {
    decode_typed(HostRecordDomain::RuntimeCache, encoded, |reader| {
        let block = decode_block(reader)?;
        let version = RuntimeVersion::new(reader.u32()?, reader.u32()?);
        let metadata = reader.bytes(MAX_PERSISTED_RUNTIME_METADATA_BYTES)?;
        RuntimeContext::try_new(block, version, metadata)
            .map_err(|_| model_integrity("persisted runtime context is invalid"))
    })
}

pub fn encode_wallet_state(state: &WalletState) -> Result<Vec<u8>, HostCodecError> {
    encode_typed_version(
        HostRecordDomain::WalletProfile,
        WALLET_TYPED_PAYLOAD_VERSION,
        |writer| {
            writer.u64(state.revision());
            writer.bool(state.active_wallet_index().is_some());
            if let Some(wallet_index) = state.active_wallet_index() {
                writer.u32(wallet_index);
            }
            let profile = state.profile().map(WalletRecord::from_profile).or_else(|| {
                state
                    .diagnostics()
                    .iter()
                    .find(|record| matches!(record, WalletRecord::Profile { .. }))
                    .cloned()
            });
            encode_optional(writer, profile.as_ref(), encode_profile_record)?;
            let cold: Vec<_> = state
                .cold_accounts()
                .iter()
                .map(WalletRecord::from_cold_account)
                .chain(
                    state
                        .diagnostics()
                        .iter()
                        .filter(|record| matches!(record, WalletRecord::Account { .. }))
                        .cloned(),
                )
                .collect();
            writer.count(cold.len(), MAX_COLD_WALLET_ACCOUNTS)?;
            for record in &cold {
                encode_cold_record(writer, record)?;
            }
            writer.count(
                state.ordered_account_ids().len(),
                MAX_ORDERED_WALLET_ACCOUNTS,
            )?;
            for account_id in state.ordered_account_ids() {
                writer.fixed(account_id.as_bytes());
            }
            writer.u32(state.next_cold_wallet_index());
            encode_optional(writer, state.provisioning(), encode_provisioning_plan)?;
            encode_optional(writer, state.cleanup(), encode_cleanup_plan)?;
            writer.count(state.cleanup_queue().len(), MAX_CLEANUP_QUEUE)?;
            for cleanup in state.cleanup_queue() {
                encode_cleanup_plan(writer, cleanup)?;
            }
            Ok(())
        },
    )
}

pub fn decode_wallet_state(encoded: &[u8]) -> Result<WalletState, HostCodecError> {
    decode_typed_version(
        HostRecordDomain::WalletProfile,
        WALLET_TYPED_PAYLOAD_VERSION,
        encoded,
        |reader| {
            let revision = reader.u64()?;
            let active_wallet_index = if reader.bool()? {
                Some(reader.u32()?)
            } else {
                None
            };
            let mut diagnostics = Vec::new();
            let profile = match decode_optional(reader, decode_profile_record)? {
                Some(record) if record.diagnostic_reason().is_none() => Some(
                    record
                        .validate_profile_identity()
                        .map_err(|_| model_integrity("persisted wallet identity is invalid"))?,
                ),
                Some(record) => {
                    diagnostics.push(record);
                    None
                }
                None => None,
            };
            let cold_count = reader.count(MAX_COLD_WALLET_ACCOUNTS)?;
            let mut cold_accounts = Vec::with_capacity(cold_count);
            for _ in 0..cold_count {
                let record = decode_cold_record(reader)?;
                if record.diagnostic_reason().is_none() {
                    cold_accounts.push(
                        record
                            .validate_cold_identity()
                            .map_err(|_| model_integrity("persisted cold identity is invalid"))?,
                    );
                } else {
                    diagnostics.push(record);
                }
            }
            let ordered_count = reader.item_count(MAX_ORDERED_WALLET_ACCOUNTS, 32)?;
            let mut ordered_account_ids = Vec::with_capacity(ordered_count);
            for _ in 0..ordered_count {
                ordered_account_ids.push(AccountId32::from_bytes(reader.fixed()?));
            }
            // 沿原有效账户目录投影：只过滤已归属于异常记录的标识；未知或重复顺序仍失败。 / Projection along the original valid account directory: only filter the identification that has been attributed to the abnormal record; unknown or repeated order still fails.
            let unique: std::collections::BTreeSet<_> =
                ordered_account_ids.iter().copied().collect();
            if unique.len() != ordered_account_ids.len() {
                return Err(model_integrity("persisted wallet order is duplicated"));
            }
            let invalid: std::collections::BTreeSet<_> = diagnostics
                .iter()
                .flat_map(WalletRecord::account_ids)
                .collect();
            ordered_account_ids.retain(|account_id| !invalid.contains(account_id));
            let next_cold_wallet_index = reader.u32()?;
            let provisioning = decode_optional(reader, decode_provisioning_plan)?;
            let cleanup = decode_optional(reader, decode_cleanup_plan)?;
            let cleanup_count = reader.count(MAX_CLEANUP_QUEUE)?;
            let mut cleanup_queue = Vec::with_capacity(cleanup_count);
            for _ in 0..cleanup_count {
                cleanup_queue.push(decode_cleanup_plan(reader)?);
            }
            WalletState::try_from_catalog_parts(
                revision,
                profile,
                cold_accounts,
                ordered_account_ids,
                next_cold_wallet_index,
                provisioning,
                cleanup,
                cleanup_queue,
            )
            .and_then(|state| state.try_with_diagnostics(diagnostics))
            .and_then(|state| state.try_with_active_wallet(active_wallet_index))
            .map_err(|_| model_integrity("persisted wallet state is invalid"))
        },
    )
}

fn encode_cold_record(
    writer: &mut TypedWriter,
    record: &WalletRecord,
) -> Result<(), HostCodecError> {
    record
        .validate_shape()
        .map_err(|_| model_integrity("cold record shape is invalid"))?;
    let WalletRecord::Account {
        wallet_index,
        sign_mode,
        account_id,
        cc58_address,
        name,
        created_at_millis,
    } = record
    else {
        return Err(model_integrity("cold slot has another record kind"));
    };
    writer.u32(*wallet_index);
    writer.string(sign_mode, 32)?;
    writer.fixed(account_id.as_bytes());
    writer.string(cc58_address, MAX_CC58_BYTES)?;
    writer.string(name, MAX_NAME_STORED_BYTES)?;
    writer.u64(*created_at_millis);
    Ok(())
}

fn decode_cold_record(reader: &mut TypedReader<'_>) -> Result<WalletRecord, HostCodecError> {
    let record = WalletRecord::Account {
        wallet_index: reader.u32()?,
        sign_mode: reader.string(32)?,
        account_id: AccountId32::from_bytes(reader.fixed()?),
        cc58_address: reader.string(MAX_CC58_BYTES)?,
        name: reader.string(MAX_NAME_STORED_BYTES)?,
        created_at_millis: reader.u64()?,
    };
    record
        .validate_shape()
        .map_err(|_| model_integrity("cold record shape is invalid"))?;
    Ok(record)
}

fn encode_wallet_profile(
    writer: &mut TypedWriter,
    profile: &WalletProfile,
) -> Result<(), HostCodecError> {
    encode_profile_record(writer, &WalletRecord::from_profile(profile))
}
fn encode_profile_record(
    writer: &mut TypedWriter,
    record: &WalletRecord,
) -> Result<(), HostCodecError> {
    record
        .validate_shape()
        .map_err(|_| model_integrity("profile record shape is invalid"))?;
    let WalletRecord::Profile {
        wallet_index,
        wallet_name,
        sign_mode,
        generation,
        master_account_id,
        origin,
        created_at_millis,
        active_account_id,
        accounts,
    } = record
    else {
        return Err(model_integrity("profile slot has another record kind"));
    };
    writer.u32(*wallet_index);
    writer.string(wallet_name, MAX_NAME_STORED_BYTES)?;
    writer.string(sign_mode, 32)?;
    writer.fixed(generation.as_bytes());
    writer.fixed(master_account_id.as_bytes());
    writer.u8(match origin {
        WalletOrigin::Created => 1,
        WalletOrigin::Imported => 2,
    });
    writer.u64(*created_at_millis);
    writer.fixed(active_account_id.as_bytes());
    writer.count(accounts.len(), MAX_WALLET_ACCOUNTS)?;
    for account in accounts {
        writer.u32(account.index);
        writer.fixed(account.account_id.as_bytes());
        encode_secret_ref(writer, account.secret_ref);
        writer.string(&account.cc58_address, MAX_CC58_BYTES)?;
        writer.string(&account.name, MAX_NAME_STORED_BYTES)?;
        writer.u64(account.created_at_millis);
    }
    Ok(())
}

fn decode_profile_record(reader: &mut TypedReader<'_>) -> Result<WalletRecord, HostCodecError> {
    let wallet_index = reader.u32()?;
    let wallet_name = reader.string(MAX_NAME_STORED_BYTES)?;
    let sign_mode = reader.string(32)?;
    let generation = VaultGeneration::from_bytes(reader.fixed()?);
    let master_account_id = AccountId32::from_bytes(reader.fixed()?);
    let origin = match reader.u8()? {
        1 => WalletOrigin::Created,
        2 => WalletOrigin::Imported,
        _ => return Err(model_integrity("persisted wallet origin is unknown")),
    };
    let created_at_millis = reader.u64()?;
    let active_account_id = AccountId32::from_bytes(reader.fixed()?);
    let count = reader.item_count(MAX_WALLET_ACCOUNTS, 121)?;
    let mut accounts = Vec::with_capacity(count);
    for _ in 0..count {
        accounts.push(WalletRecordAccount {
            index: reader.u32()?,
            account_id: AccountId32::from_bytes(reader.fixed()?),
            secret_ref: decode_secret_ref(reader)?,
            cc58_address: reader.string(MAX_CC58_BYTES)?,
            name: reader.string(MAX_NAME_STORED_BYTES)?,
            created_at_millis: reader.u64()?,
        });
    }
    let record = WalletRecord::Profile {
        wallet_index,
        wallet_name,
        sign_mode,
        generation,
        master_account_id,
        origin,
        created_at_millis,
        active_account_id,
        accounts,
    };
    record
        .validate_shape()
        .map_err(|_| model_integrity("profile record shape is invalid"))?;
    Ok(record)
}

fn decode_wallet_profile(reader: &mut TypedReader<'_>) -> Result<WalletProfile, HostCodecError> {
    let record = decode_profile_record(reader)?;
    // 在途计划的前态不是可展示异常槽；它必须仍是完整可验证的原热钱包所有权。 / The forestate of the in-process plan is not a displayable abnormal slot; it must still be the ownership of the original hot wallet that can be verified.
    if record.sign_mode() != "hot" {
        return Err(model_integrity("provisioning profile mode is invalid"));
    }
    record
        .validate_profile_identity()
        .map_err(|_| model_integrity("persisted wallet profile is invalid"))
}

fn encode_provisioning_plan(
    writer: &mut TypedWriter,
    plan: &WalletProvisioningPlan,
) -> Result<(), HostCodecError> {
    writer.fixed(plan.operation_id());
    writer.u32(plan.wallet_index());
    writer.fixed(plan.generation().as_bytes());
    encode_optional(writer, plan.previous_profile(), encode_wallet_profile)?;
    writer.count(plan.secret_refs().len(), MAX_WALLET_ACCOUNTS)?;
    for secret_ref in plan.secret_refs() {
        encode_secret_ref(writer, *secret_ref);
    }
    writer.bool(plan.delete_wallet_key_on_rollback());
    Ok(())
}

fn decode_provisioning_plan(
    reader: &mut TypedReader<'_>,
) -> Result<WalletProvisioningPlan, HostCodecError> {
    let operation_id = reader.fixed()?;
    let wallet_index = reader.u32()?;
    let generation = VaultGeneration::from_bytes(reader.fixed()?);
    let previous_profile = decode_optional(reader, decode_wallet_profile)?;
    let count = reader.item_count(MAX_WALLET_ACCOUNTS, 69)?;
    let mut secret_refs = Vec::with_capacity(count);
    for _ in 0..count {
        secret_refs.push(decode_secret_ref(reader)?);
    }
    let delete_wallet_key_on_rollback = reader.bool()?;
    WalletProvisioningPlan::try_new(
        operation_id,
        wallet_index,
        generation,
        previous_profile,
        secret_refs,
        delete_wallet_key_on_rollback,
    )
    .map_err(|_| model_integrity("persisted provisioning plan is invalid"))
}

fn encode_cleanup_plan(
    writer: &mut TypedWriter,
    plan: &WalletCleanupPlan,
) -> Result<(), HostCodecError> {
    writer.fixed(plan.operation_id());
    writer.u32(plan.wallet_index());
    writer.fixed(plan.generation().as_bytes());
    writer.count(plan.secret_refs().len(), MAX_WALLET_ACCOUNTS)?;
    for secret_ref in plan.secret_refs() {
        encode_secret_ref(writer, *secret_ref);
    }
    writer.bool(plan.delete_wallet_key());
    Ok(())
}

fn decode_cleanup_plan(reader: &mut TypedReader<'_>) -> Result<WalletCleanupPlan, HostCodecError> {
    let operation_id = reader.fixed()?;
    let wallet_index = reader.u32()?;
    let generation = VaultGeneration::from_bytes(reader.fixed()?);
    let count = reader.item_count(MAX_WALLET_ACCOUNTS, 69)?;
    let mut secret_refs = Vec::with_capacity(count);
    for _ in 0..count {
        secret_refs.push(decode_secret_ref(reader)?);
    }
    let delete_wallet_key = reader.bool()?;
    WalletCleanupPlan::try_new(
        operation_id,
        wallet_index,
        generation,
        secret_refs,
        delete_wallet_key,
    )
    .map_err(|_| model_integrity("persisted cleanup plan is invalid"))
}

fn encode_secret_ref(writer: &mut TypedWriter, secret_ref: SecretRef) {
    writer.u32(secret_ref.wallet_index());
    writer.fixed(secret_ref.generation().as_bytes());
    writer.fixed(secret_ref.owner().as_bytes());
    writer.fixed(secret_ref.account_id().as_bytes());
    writer.u8(match secret_ref.kind() {
        SecretKind::AccountMiniSecret => 1,
    });
}

fn decode_secret_ref(reader: &mut TypedReader<'_>) -> Result<SecretRef, HostCodecError> {
    let wallet_index = reader.u32()?;
    let generation = VaultGeneration::from_bytes(reader.fixed()?);
    let owner = SecretOwner::from_bytes(reader.fixed()?);
    let account_id = AccountId32::from_bytes(reader.fixed()?);
    if reader.u8()? != 1 {
        return Err(model_integrity("persisted secret kind is unknown"));
    }
    Ok(SecretRef::account_mini_secret(
        wallet_index,
        generation,
        owner,
        account_id,
    ))
}

fn encode_block(writer: &mut TypedWriter, block: VerifiedBlockRef) {
    writer.u8(match block.finality() {
        BlockFinality::Best => 1,
        BlockFinality::Finalized => 2,
    });
    writer.fixed(block.hash().as_bytes());
    writer.u64(block.number());
}

fn decode_block(reader: &mut TypedReader<'_>) -> Result<VerifiedBlockRef, HostCodecError> {
    let finality = reader.u8()?;
    let hash = Hash32::from_bytes(reader.fixed()?);
    let number = reader.u64()?;
    match finality {
        1 => Ok(VerifiedBlockRef::best(hash, number)),
        2 => Ok(VerifiedBlockRef::finalized(hash, number)),
        _ => Err(model_integrity("persisted block finality is unknown")),
    }
}

fn encode_finalized_block(writer: &mut TypedWriter, block: FinalizedBlockRef) {
    encode_block(writer, block.verified());
}

fn decode_finalized_block(
    reader: &mut TypedReader<'_>,
) -> Result<FinalizedBlockRef, HostCodecError> {
    decode_block(reader)?
        .require_finalized()
        .map_err(|_| model_integrity("persisted block is not finalized"))
}

pub fn encode_transaction_execution_record(
    record: &TransactionExecutionRecord,
) -> Result<Vec<u8>, HostCodecError> {
    encode_typed(HostRecordDomain::TransactionHistory, |writer| {
        writer.fixed(b"TXR1");
        encode_transaction_execution_record_fields(writer, record)
    })
}

pub fn decode_transaction_execution_record(
    encoded: &[u8],
) -> Result<TransactionExecutionRecord, HostCodecError> {
    decode_typed(HostRecordDomain::TransactionHistory, encoded, |reader| {
        if reader.fixed::<4>()? != *b"TXR1" {
            return Err(model_integrity(
                "persisted transaction execution is not the per-record schema",
            ));
        }
        decode_transaction_execution_record_fields(reader)
    })
}

fn encode_transaction_execution_record_fields(
    writer: &mut TypedWriter,
    record: &TransactionExecutionRecord,
) -> Result<(), HostCodecError> {
    writer.fixed(record.execution_id().as_bytes());
    writer.fixed(record.account_id().as_bytes());
    writer.fixed(record.call_data_hash().as_bytes());
    writer.bytes(
        record.call_data(),
        crate::transaction::MAX_TRANSACTION_CALL_DATA_BYTES,
    )?;
    writer.fixed(record.transaction_hash().as_bytes());
    writer.bytes(
        record.signed_extrinsic().as_bytes(),
        crate::transaction::MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES,
    )?;
    encode_block(writer, record.block());
    writer.u32(record.runtime_version().spec_version());
    writer.u32(record.runtime_version().transaction_version());
    writer.fixed(record.genesis_hash().as_bytes());
    writer.u64(record.nonce());
    encode_history_status(writer, record.status())?;
    writer.u64(record.created_at_millis());
    writer.u64(record.updated_at_millis());
    Ok(())
}

fn decode_transaction_execution_record_fields(
    reader: &mut TypedReader<'_>,
) -> Result<TransactionExecutionRecord, HostCodecError> {
    let execution_id = TransactionExecutionId::try_new(reader.fixed()?)
        .map_err(|_| model_integrity("persisted execution id is invalid"))?;
    let account_id = AccountId32::from_bytes(reader.fixed()?);
    let call_data_hash = Hash32::from_bytes(reader.fixed()?);
    let call_data = reader.bytes(crate::transaction::MAX_TRANSACTION_CALL_DATA_BYTES)?;
    let transaction_hash = Hash32::from_bytes(reader.fixed()?);
    let signed_extrinsic = crate::transaction::SignedExtrinsic::try_new(
        reader.bytes(crate::transaction::MAX_TRANSACTION_SIGNED_EXTRINSIC_BYTES)?,
    )
    .map_err(|_| model_integrity("persisted generic signed extrinsic is invalid"))?;
    let block = decode_block(reader)?;
    let runtime_version = RuntimeVersion::new(reader.u32()?, reader.u32()?);
    let genesis_hash = Hash32::from_bytes(reader.fixed()?);
    let nonce = reader.u64()?;
    let status = decode_history_status(reader)?;
    let created = reader.u64()?;
    let updated = reader.u64()?;
    TransactionExecutionRecord::try_new(
        execution_id,
        account_id,
        call_data_hash,
        call_data,
        transaction_hash,
        signed_extrinsic,
        block,
        runtime_version,
        genesis_hash,
        nonce,
        status,
        created,
        updated,
    )
    .map_err(|_| model_integrity("persisted generic transaction execution is invalid"))
}

fn encode_history_status(
    writer: &mut TypedWriter,
    status: &HistoryTransactionStatus,
) -> Result<(), HostCodecError> {
    match status {
        HistoryTransactionStatus::Pending => writer.u8(1),
        HistoryTransactionStatus::InBlock { block } => {
            writer.u8(2);
            encode_block(writer, *block);
        }
        HistoryTransactionStatus::PoolRejected {
            reason,
            replacement_hash,
        } => {
            writer.u8(3);
            writer.string(reason, MAX_POOL_REASON_BYTES)?;
            writer.bool(replacement_hash.is_some());
            if let Some(hash) = replacement_hash {
                writer.fixed(hash.as_bytes());
            }
        }
        HistoryTransactionStatus::Execution(ExecutionConclusion::Success {
            block,
            extrinsic_index,
        }) => {
            writer.u8(4);
            encode_block(writer, *block);
            writer.u32(*extrinsic_index);
        }
        HistoryTransactionStatus::Execution(ExecutionConclusion::Failed {
            block,
            extrinsic_index,
            failure,
        }) => {
            writer.u8(5);
            encode_block(writer, *block);
            writer.u32(*extrinsic_index);
            encode_dispatch_failure(writer, failure)?;
        }
        HistoryTransactionStatus::Execution(ExecutionConclusion::Unverified { .. }) => {
            return Err(model_integrity(
                "unverified execution cannot be persisted in history",
            ));
        }
    }
    Ok(())
}

fn decode_history_status(
    reader: &mut TypedReader<'_>,
) -> Result<HistoryTransactionStatus, HostCodecError> {
    match reader.u8()? {
        1 => Ok(HistoryTransactionStatus::Pending),
        2 => Ok(HistoryTransactionStatus::InBlock {
            block: decode_block(reader)?,
        }),
        3 => {
            let reason = reader.string(MAX_POOL_REASON_BYTES)?;
            let replacement_hash = if reader.bool()? {
                Some(Hash32::from_bytes(reader.fixed()?))
            } else {
                None
            };
            HistoryTransactionStatus::try_pool_rejected_with_replacement(reason, replacement_hash)
                .map_err(|_| model_integrity("persisted pool rejection is invalid"))
        }
        4 => Ok(HistoryTransactionStatus::Execution(
            ExecutionConclusion::Success {
                block: decode_block(reader)?,
                extrinsic_index: reader.u32()?,
            },
        )),
        5 => Ok(HistoryTransactionStatus::Execution(
            ExecutionConclusion::Failed {
                block: decode_block(reader)?,
                extrinsic_index: reader.u32()?,
                failure: decode_dispatch_failure(reader)?,
            },
        )),
        _ => Err(model_integrity(
            "persisted transaction status is unknown or unverified",
        )),
    }
}

fn encode_dispatch_failure(
    writer: &mut TypedWriter,
    failure: &DispatchFailure,
) -> Result<(), HostCodecError> {
    writer.u8(failure.variant());
    writer.bool(failure.module().is_some());
    if let Some(module) = failure.module() {
        writer.u8(module.pallet_index());
        writer.u8(module.error_index());
        encode_optional_string(writer, module.pallet_name(), MAX_PALLET_NAME_BYTES)?;
        encode_optional_string(writer, module.error_name(), MAX_PALLET_NAME_BYTES)?;
    }
    Ok(())
}

fn decode_dispatch_failure(
    reader: &mut TypedReader<'_>,
) -> Result<DispatchFailure, HostCodecError> {
    let variant = reader.u8()?;
    let module = if reader.bool()? {
        Some(ModuleDispatchFailure::new(
            reader.u8()?,
            reader.u8()?,
            decode_optional_string(reader, MAX_PALLET_NAME_BYTES)?,
            decode_optional_string(reader, MAX_PALLET_NAME_BYTES)?,
        ))
    } else {
        None
    };
    Ok(DispatchFailure::new(variant, module))
}

pub fn encode_encrypted_secret_blob_snapshot(
    secret_ref: SecretRef,
    snapshot: &EncryptedSecretBlobSnapshot,
) -> Result<Vec<u8>, HostCodecError> {
    encode_typed(HostRecordDomain::EncryptedSecretBlob, |writer| {
        // 宿主回调以 SecretRef 为键，不透明值还会再次绑定该身份，防止宿主在不同槽位之间交换仍带合法信封的 sealed 或 tombstone 记录。
        // The host callback is keyed by SecretRef, but the opaque value binds
        // that identity again.  This prevents a host from crossing sealed or
        // tombstone records between slots while preserving a valid envelope.
        encode_secret_ref(writer, secret_ref);
        writer.u64(snapshot.revision());
        match snapshot.state() {
            EncryptedSecretBlobState::Vacant => writer.u8(1),
            EncryptedSecretBlobState::Sealed {
                provisioning_operation_id,
                envelope,
            } => {
                writer.u8(2);
                writer.fixed(provisioning_operation_id);
                writer.u32(envelope.format_version());
                writer.fixed(envelope.associated_data_digest().as_bytes());
                writer.bytes(envelope.ciphertext(), MAX_ENCRYPTED_ENVELOPE_BYTES)?;
            }
            EncryptedSecretBlobState::Tombstone {
                cleanup_operation_id,
            } => {
                writer.u8(3);
                writer.fixed(cleanup_operation_id);
            }
        }
        Ok(())
    })
}

pub fn decode_encrypted_secret_blob_snapshot(
    expected_secret_ref: SecretRef,
    encoded: &[u8],
) -> Result<EncryptedSecretBlobSnapshot, HostCodecError> {
    let (secret_ref, snapshot) = decode_encrypted_secret_blob(encoded)?;
    if secret_ref != expected_secret_ref {
        return Err(model_integrity(
            "persisted secret blob is bound to another SecretRef",
        ));
    }
    Ok(snapshot)
}

/// 平台存在性查询复用同一完整解码；不让各语言按偏移猜sealed/tombstone状态。 / The platform's existential query reuses the same complete decoding; do not allow each language to guess the sealed/tombstone status by offset.
pub fn encrypted_secret_record_has_secret(
    account_id: AccountId32,
    expected_revision: u64,
    encoded: &[u8],
) -> Result<bool, HostCodecError> {
    let (secret_ref, snapshot) = decode_encrypted_secret_blob(encoded)?;
    if snapshot.revision() != expected_revision {
        return Err(model_integrity(
            "encrypted record revision does not match storage",
        ));
    }
    Ok(secret_ref.account_id() == account_id && snapshot.envelope().is_some())
}

pub(crate) fn decode_encrypted_secret_blob(
    encoded: &[u8],
) -> Result<(SecretRef, EncryptedSecretBlobSnapshot), HostCodecError> {
    decode_typed(HostRecordDomain::EncryptedSecretBlob, encoded, |reader| {
        let persisted_secret_ref = decode_secret_ref(reader)?;
        let revision = reader.u64()?;
        let state = match reader.u8()? {
            1 => EncryptedSecretBlobState::Vacant,
            2 => EncryptedSecretBlobState::Sealed {
                provisioning_operation_id: reader.fixed()?,
                envelope: EncryptedSecretEnvelope::try_new(
                    reader.u32()?,
                    Hash32Bytes::from_bytes(reader.fixed()?),
                    reader.bytes(MAX_ENCRYPTED_ENVELOPE_BYTES)?,
                )
                .map_err(|_| model_integrity("persisted secret envelope is invalid"))?,
            },
            3 => EncryptedSecretBlobState::Tombstone {
                cleanup_operation_id: reader.fixed()?,
            },
            _ => return Err(model_integrity("persisted secret blob state is unknown")),
        };
        let snapshot = EncryptedSecretBlobSnapshot::try_from_persisted_parts(revision, state)
            .map_err(|_| model_integrity("persisted secret blob revision is unreachable"))?;
        Ok((persisted_secret_ref, snapshot))
    })
}

fn encode_typed(
    domain: HostRecordDomain,
    encode: impl FnOnce(&mut TypedWriter) -> Result<(), HostCodecError>,
) -> Result<Vec<u8>, HostCodecError> {
    encode_typed_version(domain, TYPED_PAYLOAD_VERSION, encode)
}

fn encode_typed_version(
    domain: HostRecordDomain,
    version: u16,
    encode: impl FnOnce(&mut TypedWriter) -> Result<(), HostCodecError>,
) -> Result<Vec<u8>, HostCodecError> {
    let mut writer = TypedWriter::new();
    writer.u16(version);
    encode(&mut writer)?;
    encode_host_record(domain, &writer.bytes)
}

fn decode_typed<T>(
    domain: HostRecordDomain,
    encoded: &[u8],
    decode: impl FnOnce(&mut TypedReader<'_>) -> Result<T, HostCodecError>,
) -> Result<T, HostCodecError> {
    decode_typed_version(domain, TYPED_PAYLOAD_VERSION, encoded, decode)
}

fn decode_typed_version<T>(
    domain: HostRecordDomain,
    version: u16,
    encoded: &[u8],
    decode: impl FnOnce(&mut TypedReader<'_>) -> Result<T, HostCodecError>,
) -> Result<T, HostCodecError> {
    let record = decode_host_record(domain, encoded)?;
    let mut reader = TypedReader::new(record.payload());
    if reader.u16()? != version {
        return Err(HostCodecError::new(
            HostCodecErrorKind::UnsupportedVersion,
            "typed host payload version is unsupported",
        ));
    }
    let value = decode(&mut reader)?;
    reader.finish()?;
    Ok(value)
}

fn encode_optional<T>(
    writer: &mut TypedWriter,
    value: Option<&T>,
    encode: impl FnOnce(&mut TypedWriter, &T) -> Result<(), HostCodecError>,
) -> Result<(), HostCodecError> {
    writer.bool(value.is_some());
    if let Some(value) = value {
        encode(writer, value)?;
    }
    Ok(())
}

fn decode_optional<T>(
    reader: &mut TypedReader<'_>,
    decode: impl FnOnce(&mut TypedReader<'_>) -> Result<T, HostCodecError>,
) -> Result<Option<T>, HostCodecError> {
    if reader.bool()? {
        decode(reader).map(Some)
    } else {
        Ok(None)
    }
}

fn encode_optional_string(
    writer: &mut TypedWriter,
    value: Option<&str>,
    max_len: usize,
) -> Result<(), HostCodecError> {
    writer.bool(value.is_some());
    if let Some(value) = value {
        writer.string(value, max_len)?;
    }
    Ok(())
}

fn decode_optional_string(
    reader: &mut TypedReader<'_>,
    max_len: usize,
) -> Result<Option<String>, HostCodecError> {
    if reader.bool()? {
        reader.string(max_len).map(Some)
    } else {
        Ok(None)
    }
}

fn model_integrity(message: &'static str) -> HostCodecError {
    HostCodecError::new(HostCodecErrorKind::IntegrityMismatch, message)
}

struct TypedWriter {
    bytes: Vec<u8>,
}

impl TypedWriter {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    fn fixed(&mut self, value: &[u8]) {
        self.bytes.extend_from_slice(value);
    }

    fn count(&mut self, value: usize, max: usize) -> Result<(), HostCodecError> {
        if value > max {
            return Err(model_integrity("typed host collection exceeds its limit"));
        }
        self.u32(u32::try_from(value).map_err(|_| {
            HostCodecError::new(
                HostCodecErrorKind::PayloadTooLarge,
                "typed host collection count cannot be represented",
            )
        })?);
        Ok(())
    }

    fn bytes(&mut self, value: &[u8], max: usize) -> Result<(), HostCodecError> {
        self.count(value.len(), max)?;
        self.fixed(value);
        Ok(())
    }

    fn string(&mut self, value: &str, max: usize) -> Result<(), HostCodecError> {
        self.bytes(value.as_bytes(), max)
    }
}

struct TypedReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> TypedReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], HostCodecError> {
        let end = self.offset.checked_add(len).ok_or_else(|| {
            HostCodecError::new(
                HostCodecErrorKind::LengthMismatch,
                "typed host payload offset overflowed",
            )
        })?;
        if end > self.bytes.len() {
            return Err(HostCodecError::new(
                HostCodecErrorKind::LengthMismatch,
                "typed host payload ended unexpectedly",
            ));
        }
        let value = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(value)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], HostCodecError> {
        self.take(N)?.try_into().map_err(|_| {
            HostCodecError::new(
                HostCodecErrorKind::LengthMismatch,
                "typed host fixed field has the wrong length",
            )
        })
    }

    fn u8(&mut self) -> Result<u8, HostCodecError> {
        Ok(self.fixed::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, HostCodecError> {
        Ok(u16::from_le_bytes(self.fixed()?))
    }

    fn u32(&mut self) -> Result<u32, HostCodecError> {
        Ok(u32::from_le_bytes(self.fixed()?))
    }

    fn u64(&mut self) -> Result<u64, HostCodecError> {
        Ok(u64::from_le_bytes(self.fixed()?))
    }

    fn bool(&mut self) -> Result<bool, HostCodecError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(model_integrity("typed host boolean is not canonical")),
        }
    }

    fn count(&mut self, max: usize) -> Result<usize, HostCodecError> {
        let value = usize::try_from(self.u32()?).map_err(|_| {
            HostCodecError::new(
                HostCodecErrorKind::PayloadTooLarge,
                "typed host collection count exceeds this platform",
            )
        })?;
        // 集合至少每项一字节；先拒绝不可能的计数，不能按声明的序号范围预分配。 / The collection has at least one byte per item; reject the impossible count first, and cannot be pre-allocated according to the declared serial number range.
        if value > max || value > self.bytes.len().saturating_sub(self.offset) {
            return Err(HostCodecError::new(
                HostCodecErrorKind::PayloadTooLarge,
                "typed host collection exceeds its limit",
            ));
        }
        Ok(value)
    }

    // 钱包账户/SecretRef/目录ID先按固定字段最小字节数核验，再按真实数量分配。 / The wallet account/SecretRef/directory ID is first verified by the minimum number of bytes in the fixed field, and then assigned according to the real number.
    fn item_count(&mut self, max: usize, minimum_bytes: usize) -> Result<usize, HostCodecError> {
        let count = self.count(max)?;
        if count > self.bytes.len().saturating_sub(self.offset) / minimum_bytes {
            return Err(model_integrity(
                "typed wallet count exceeds remaining record bytes",
            ));
        }
        Ok(count)
    }

    fn bytes(&mut self, max: usize) -> Result<Vec<u8>, HostCodecError> {
        let len = self.count(max)?;
        Ok(self.take(len)?.to_vec())
    }

    fn string(&mut self, max: usize) -> Result<String, HostCodecError> {
        String::from_utf8(self.bytes(max)?).map_err(|_| {
            HostCodecError::new(
                HostCodecErrorKind::Malformed,
                "typed host string is not valid UTF-8",
            )
        })
    }

    fn finish(self) -> Result<(), HostCodecError> {
        if self.offset != self.bytes.len() {
            return Err(HostCodecError::new(
                HostCodecErrorKind::LengthMismatch,
                "typed host payload contains trailing bytes",
            ));
        }
        Ok(())
    }
}
