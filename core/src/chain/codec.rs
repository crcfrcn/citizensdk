//! 使用同一metadata执行SCALE、RuntimeCall和System事件编解码。 / Use the same metadata to perform SCALE, RuntimeCall and System event coding and decoding.

#![forbid(unsafe_code)]

// 依据真实metadata严格遍历System事件并解码交易执行结果。 / Strictly traverse System events and decode transaction execution results according to real metadata.

use subxt_core::config::SubstrateConfig;
use subxt_core::events::EventDetails;
use subxt_core::events::Events;
use subxt_core::events::Phase;
use subxt_core::ext::codec::Compact;
use subxt_core::ext::codec::Decode;
use subxt_core::ext::codec::Encode;
use subxt_core::ext::scale_value::Composite;
use subxt_core::ext::scale_value::Value;
use subxt_core::ext::scale_value::ValueDef;
use subxt_core::Metadata;

use crate::error::EngineError;

/// `twox128("System") ++ twox128("Events")`，链协议定义的存储键。 / `twox128("System") ++ twox128("Events")`, a chain protocol storage key.
pub(crate) const SYSTEM_EVENTS_STORAGE_KEY: [u8; 32] = [
    0x26, 0xaa, 0x39, 0x4e, 0xea, 0x56, 0x30, 0xe0, 0x7c, 0x48, 0xae, 0x0c, 0x95, 0x58, 0xce, 0xf7,
    0x80, 0xd4, 0x1e, 0x5e, 0x16, 0x05, 0x67, 0x65, 0xbc, 0x84, 0x61, 0x85, 0x10, 0x72, 0xc9, 0xd7,
];

/// 动态解码的`DispatchError`证据来自 `System.ExtrinsicFailed`。
/// Dynamically decoded `DispatchError` evidence from
/// `System.ExtrinsicFailed`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedDispatchFailure {
    /// SCALE变体索引直接从DispatchError字段字节读取。 / SCALE variant index read directly from the DispatchError field bytes.
    pub variant_index: u8,
    /// 运行时变体名称，如`BadOrigin`或`Module`。 / Runtime variant name such as `BadOrigin` or `Module`.
    pub variant: String,
    /// 运行时返回`DispatchError::Module`时的托盘索引。 / Pallet index when the runtime returned `DispatchError::Module`.
    pub module_index: Option<u8>,
    /// 当运行时返回`Module`时，第一个模块错误字节。 / First module error byte when the runtime returned `Module`.
    pub error_index: Option<u8>,
    /// 托盘名称从模块错误的确切块元数据中解析出来。 / Pallet name resolved from the exact block metadata for Module errors.
    pub pallet_name: Option<String>,
    /// 从确切的块元数据中解析的托盘错误名称。 / Pallet error name resolved from the exact block metadata.
    pub error_name: Option<String>,
    /// 动态解码错误值的无损诊断渲染。 / Lossless diagnostic rendering of the dynamically decoded error value.
    pub detail: String,
}

/// 一个精确的外在指数的显式系统结果。 / Explicit System outcome for one exact extrinsic index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecodedSystemOutcome {
    /// 运行时为目标索引发出的`System.ExtrinsicSuccess`。 / The runtime emitted `System.ExtrinsicSuccess` for the target index.
    Success,
    /// 运行时为目标索引发出的`System.ExtrinsicFailed`。 / The runtime emitted `System.ExtrinsicFailed` for the target index.
    Failed(DecodedDispatchFailure),
}

/// 解码所有事件并返回单个显式系统结果 `extrinsic_index`。
/// Decode all events and return the single explicit System outcome for
/// `extrinsic_index`.
///
/// 即使在候选结果之后，整个SCALE向量也会被消耗掉 发现。 畸形的尾随事件、尾随字节或矛盾秒 结果使证据无效，而不是允许早期成功。
/// The entire SCALE vector is consumed even after a candidate outcome is
/// found. A malformed trailing event, trailing byte, or contradictory second
/// outcome invalidates the evidence instead of allowing an early success.
pub fn decode_system_outcome(
    metadata_bytes: &[u8],
    events_bytes: &[u8],
    extrinsic_index: u32,
) -> Result<Option<DecodedSystemOutcome>, EngineError> {
    let metadata = decode_metadata_strict(metadata_bytes)?;
    let mut outcome = None;
    walk_system_events(&metadata, events_bytes, |event| {
        if event.phase() != Phase::ApplyExtrinsic(extrinsic_index)
            || event.pallet_name() != "System"
        {
            return Ok(());
        }

        let candidate = match event.variant_name() {
            "ExtrinsicSuccess" => Some(DecodedSystemOutcome::Success),
            "ExtrinsicFailed" => {
                let fields = event
                    .field_values()
                    .map_err(|error| EngineError::InvalidEvents(error.to_string()))?;
                Some(DecodedSystemOutcome::Failed(decode_dispatch_failure(
                    &fields,
                    event.field_bytes(),
                    &metadata,
                )?))
            }
            _ => None,
        };
        if let Some(candidate) = candidate {
            if outcome.is_some() {
                return Err(EngineError::InvalidEvents(format!(
                    "multiple System execution outcomes for extrinsic index {extrinsic_index}"
                )));
            }
            outcome = Some(candidate);
        }
        Ok(())
    })?;
    Ok(outcome)
}

/// 使用同一个严格遍历器投影同块事件。字段由原 metadata 解码，整数保留十进制精度。 / Use the same strict traverser to project the same block event. The field is decoded by the original metadata, and the integer retains the decimal accuracy.
pub fn decode_system_events(
    metadata_bytes: &[u8],
    events_bytes: &[u8],
) -> Result<Vec<u8>, EngineError> {
    let metadata = decode_metadata_strict(metadata_bytes)?;
    let mut decoded = Vec::new();
    let mut outcomes = std::collections::HashSet::new();
    walk_system_events(&metadata, events_bytes, |event| {
        let phase = event.phase();
        let index = match phase {
            Phase::ApplyExtrinsic(index) => Some(index),
            Phase::Initialization | Phase::Finalization => None,
        };
        if let Some(index) = index {
            if event.pallet_name() == "System"
                && matches!(event.variant_name(), "ExtrinsicSuccess" | "ExtrinsicFailed")
                && !outcomes.insert(index)
            {
                return Err(EngineError::InvalidEvents(format!(
                    "multiple System execution outcomes for extrinsic index {index}"
                )));
            }
        }
        let fields = event
            .field_values()
            .map_err(|error| EngineError::InvalidEvents(error.to_string()))?;
        decoded.push(serde_json::json!({
            "event_index": event.index(),
            "extrinsic_index": index,
            "pallet": event.pallet_name(),
            "name": event.variant_name(),
            "fields": crate::chain::codec::composite_json(fields),
        }));
        Ok(())
    })?;
    serde_json::to_vec(&decoded).map_err(|error| EngineError::InvalidEvents(error.to_string()))
}

fn walk_system_events(
    metadata: &Metadata,
    events_bytes: &[u8],
    mut visit: impl FnMut(EventDetails<SubstrateConfig>) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let mut prefix_cursor = events_bytes;
    let declared_count = Compact::<u32>::decode(&mut prefix_cursor)
        .map_err(|error| EngineError::InvalidEvents(error.to_string()))?
        .0;
    let prefix_length = events_bytes.len().saturating_sub(prefix_cursor.len());
    let canonical_prefix = Compact(declared_count).encode();
    if events_bytes.get(..prefix_length) != Some(canonical_prefix.as_slice()) {
        return Err(EngineError::InvalidEvents(
            "event vector uses a non-canonical Compact length".to_owned(),
        ));
    }
    let events = Events::<SubstrateConfig>::decode_from(events_bytes.to_vec(), metadata.clone());
    if events.len() != declared_count {
        return Err(EngineError::InvalidEvents(
            "event vector length prefix was not preserved".to_owned(),
        ));
    }

    let mut decoded_count = 0_u32;
    let mut consumed = prefix_length;
    for event in events.iter() {
        let event = event.map_err(|error| EngineError::InvalidEvents(error.to_string()))?;
        decoded_count = decoded_count.saturating_add(1);
        consumed = consumed.saturating_add(event.bytes().len());
        visit(event)?;
    }

    if decoded_count != declared_count || consumed != events_bytes.len() {
        return Err(EngineError::InvalidEvents(
            "event vector was not consumed exactly".to_owned(),
        ));
    }
    Ok(())
}

pub(crate) fn decode_metadata_strict(bytes: &[u8]) -> Result<Metadata, EngineError> {
    let mut cursor = bytes;
    let metadata = Metadata::decode(&mut cursor)
        .map_err(|error| EngineError::InvalidMetadata(error.to_string()))?;
    if !cursor.is_empty() {
        return Err(EngineError::InvalidMetadata(
            "trailing bytes after RuntimeMetadataPrefixed".to_owned(),
        ));
    }
    Ok(metadata)
}

fn decode_dispatch_failure(
    fields: &Composite<u32>,
    field_bytes: &[u8],
    metadata: &Metadata,
) -> Result<DecodedDispatchFailure, EngineError> {
    let Some(variant_index) = field_bytes.first().copied() else {
        return Err(EngineError::InvalidEvents(
            "ExtrinsicFailed has no DispatchError bytes".to_owned(),
        ));
    };
    let Some(dispatch_error) = fields.values().next() else {
        return Err(EngineError::InvalidEvents(
            "ExtrinsicFailed has no DispatchError field".to_owned(),
        ));
    };
    let ValueDef::Variant(variant) = &dispatch_error.value else {
        return Err(EngineError::InvalidEvents(
            "ExtrinsicFailed first field is not DispatchError".to_owned(),
        ));
    };
    if known_dispatch_variant(&variant.name).is_some_and(|known| known != variant_index) {
        return Err(EngineError::InvalidEvents(
            "DispatchError bytes and metadata variant disagree".to_owned(),
        ));
    }
    let (module_index, error_index) = if variant.name == "Module" {
        decode_module_error(&variant.values)
    } else {
        (None, None)
    };
    let pallet = module_index.and_then(|index| metadata.pallet_by_index(index));
    let pallet_name = pallet.map(|pallet| pallet.name().to_owned());
    let error_name = pallet
        .and_then(|pallet| error_index.and_then(|index| pallet.error_variant_by_index(index)))
        .map(|error| error.name.clone());
    Ok(DecodedDispatchFailure {
        variant_index,
        variant: variant.name.clone(),
        module_index,
        error_index,
        pallet_name,
        error_name,
        detail: format!("{dispatch_error:?}"),
    })
}

fn known_dispatch_variant(name: &str) -> Option<u8> {
    match name {
        "Other" => Some(0),
        "CannotLookup" => Some(1),
        "BadOrigin" => Some(2),
        "Module" => Some(3),
        "ConsumerRemaining" => Some(4),
        "NoProviders" => Some(5),
        "TooManyConsumers" => Some(6),
        "Token" => Some(7),
        "Arithmetic" => Some(8),
        "Transactional" => Some(9),
        "Exhausted" => Some(10),
        "Corruption" => Some(11),
        "Unavailable" => Some(12),
        "RootNotAllowed" => Some(13),
        _ => None,
    }
}

fn decode_module_error(values: &Composite<u32>) -> (Option<u8>, Option<u8>) {
    match values {
        Composite::Named(fields) => {
            let module_index = fields
                .iter()
                .find(|(name, _)| name == "index")
                .and_then(|(_, value)| value.as_u128())
                .and_then(|value| u8::try_from(value).ok());
            let error_index = fields
                .iter()
                .find(|(name, _)| name == "error")
                .and_then(|(_, value)| first_byte(value));
            (module_index, error_index)
        }
        Composite::Unnamed(fields) => {
            if let [value] = fields.as_slice() {
                if let ValueDef::Composite(values) = &value.value {
                    return decode_module_error(values);
                }
            }
            let module_index = fields
                .first()
                .and_then(Value::as_u128)
                .and_then(|value| u8::try_from(value).ok());
            let error_index = fields.get(1).and_then(first_byte);
            (module_index, error_index)
        }
    }
}

fn first_byte(value: &Value<u32>) -> Option<u8> {
    if let Some(value) = value.as_u128() {
        return u8::try_from(value).ok();
    }
    match &value.value {
        ValueDef::Composite(values) => values
            .values()
            .next()
            .and_then(Value::as_u128)
            .and_then(|value| u8::try_from(value).ok()),
        ValueDef::Variant(variant) => variant.values.values().next().and_then(first_byte),
        ValueDef::BitSequence(_) | ValueDef::Primitive(_) => None,
    }
}

// 公民链 metadata 驱动的存储、SCALE 与 RuntimeCall 编解码。 / CitizenChain metadata-driven storage, SCALE and RuntimeCall coding and decoding.

use std::panic::catch_unwind;
use std::panic::AssertUnwindSafe;

use crate::error::ContractErrorCode;
use crate::transaction::OpaqueTransactionCall;
use subxt_core::ext::scale_encode::EncodeAsType;
use subxt_core::ext::scale_value;

/// 通过EOF解码元数据外部RuntimeCall，并要求字节相同的重新编码。 / Decode the metadata outer RuntimeCall through EOF and require a byte-identical re-encoding.
pub(crate) fn validate_opaque_runtime_call(
    metadata: &Metadata,
    call: &OpaqueTransactionCall,
) -> Result<(), EngineError> {
    let bytes = call.as_bytes();
    if bytes.len() < 2 {
        return Err(invalid_call("callData 缺少 pallet/call index"));
    }
    let pallet = metadata
        .pallet_by_index(bytes[0])
        .ok_or_else(|| invalid_call("callData 的 pallet index 不存在"))?;
    if pallet.call_variant_by_index(bytes[1]).is_none() {
        return Err(invalid_call("callData 的 call index 不存在"));
    }

    let decoded = catch_unwind(AssertUnwindSafe(|| {
        let mut remaining = bytes;
        let value = scale_value::scale::decode_as_type(
            &mut remaining,
            metadata.outer_enums().call_enum_ty(),
            metadata.types(),
        )
        .map_err(|error| error.to_string())?;
        if !remaining.is_empty() {
            return Err("callData 包含 trailing bytes".to_owned());
        }
        let mut canonical = Vec::with_capacity(bytes.len());
        value
            .encode_as_type_to(
                metadata.outer_enums().call_enum_ty(),
                metadata.types(),
                &mut canonical,
            )
            .map_err(|error| error.to_string())?;
        if canonical != bytes {
            return Err("callData 不是当前 RuntimeCall 的 canonical SCALE 编码".to_owned());
        }
        Ok(())
    }))
    .map_err(|_| invalid_call("metadata 驱动的 RuntimeCall 校验发生 panic"))?;
    decoded.map_err(|message| {
        invalid_call(format!("callData 无法按当前 metadata 完整解码：{message}"))
    })
}

pub(crate) fn signed_extension_identifiers(metadata: &Metadata) -> Vec<String> {
    metadata
        .extrinsic()
        .transaction_extensions_to_use_for_encoding()
        .map(|extension| extension.identifier().to_owned())
        .collect()
}

fn invalid_call(message: impl Into<String>) -> EngineError {
    EngineError::contract(ContractErrorCode::InvalidArgument, message)
}

/// Host 仅传公开协议坐标和类型化值，所有字节格式仍由同一 SDK 决定。 / Host only transmits public protocol coordinates and typed values, and all byte formats are still determined by the same SDK.
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum CodecRequest {
    Twox128 {
        value: String,
    },
    Blake2b128 {
        value: Vec<u8>,
    },
    Blake2b256 {
        value: Vec<u8>,
    },
    Compact {
        value: String,
    },
    ReadCompact {
        value: Vec<u8>,
    },
    UnsignedConstant {
        pallet: String,
        name: String,
    },
    Storage {
        pallet: String,
        entry: String,
        keys: Vec<Field>,
    },
    DecodeStorage {
        pallet: String,
        entry: String,
        value: Vec<u8>,
    },
    Call {
        pallet: String,
        method: String,
        args: Field,
    },
    EvmKey {
        address: Vec<u8>,
    },
    EvmAddress {
        address: String,
    },
    AccountEvmAddress {
        account_id: Vec<u8>,
    },
}

#[derive(serde::Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Field {
    Bytes(Vec<u8>),
    Encoded(Vec<u8>),
    Integer(String),
    Bool(bool),
    Text(String),
    Sequence(Vec<Field>),
    Variant(String, Vec<Field>),
}

impl Field {
    fn into_value(self) -> Result<scale_value::Value, EngineError> {
        use scale_value::Value;
        Ok(match self {
            Self::Bytes(value) => Value::from_bytes(value),
            Self::Encoded(_) => return Err(invalid_call("缺少已编码 SCALE 的类型")),
            Self::Integer(value) if value.starts_with('-') => Value::i128(
                value
                    .parse()
                    .map_err(|_| invalid_call("SCALE 整数超出 i128"))?,
            ),
            Self::Integer(value) => Value::u128(
                value
                    .parse()
                    .map_err(|_| invalid_call("SCALE 整数超出 u128"))?,
            ),
            Self::Bool(value) => Value::bool(value),
            Self::Text(value) => Value::string(value),
            Self::Sequence(values) => Value::unnamed_composite(fields(values)?),
            Self::Variant(name, values) => Value::unnamed_variant(name, fields(values)?),
        })
    }
}

fn fields(values: Vec<Field>) -> Result<Vec<scale_value::Value>, EngineError> {
    values.into_iter().map(Field::into_value).collect()
}

fn decode_scale(
    bytes: &mut &[u8],
    metadata: &Metadata,
    type_id: u32,
) -> Result<scale_value::Value, EngineError> {
    scale_value::scale::decode_as_type(bytes, type_id, metadata.types())
        .map(|value| value.remove_context())
        .map_err(|error| invalid_call(error.to_string()))
}

fn field_value(
    field: Field,
    metadata: &Metadata,
    type_id: u32,
) -> Result<scale_value::Value, EngineError> {
    if let Field::Encoded(value) = field {
        let mut bytes = value.as_slice();
        let value = decode_scale(&mut bytes, metadata, type_id)?;
        if !bytes.is_empty() {
            return Err(invalid_call("SCALE 字段存在尾部字节"));
        }
        Ok(value)
    } else {
        let value = field.into_value()?;
        // 动态调用编码器假定字段符合 metadata；在进入其 expect 前返回类型或范围错误。 / The dynamic call encoder assumes that the field conforms to the metadata; returns a type or range error before entering its expect.
        value
            .encode_as_type_to(type_id, metadata.types(), &mut Vec::new())
            .map_err(|error| invalid_call(error.to_string()))?;
        Ok(value)
    }
}

fn storage_key(
    metadata: &Metadata,
    pallet: &str,
    entry: &str,
    keys: Vec<scale_value::Value>,
) -> Result<Vec<u8>, EngineError> {
    use subxt_core::storage::{self, address::Address};
    let storage = metadata
        .pallet_by_name(pallet)
        .and_then(|p| p.storage())
        .ok_or_else(|| invalid_call("metadata 没有指定存储模块"))?;
    if storage.entry_by_name(entry).is_none() {
        return Err(invalid_call("metadata 没有指定存储条目"));
    }
    let address = storage::address::dynamic(pallet, entry, keys);
    let prefix = storage::address::dynamic(storage.prefix(), entry, ());
    let mut key = storage::get_address_root_bytes(&prefix);
    address
        .append_entry_bytes(metadata, &mut key)
        .map_err(|error| invalid_call(error.to_string()))?;
    Ok(key)
}

pub(crate) fn composite_json<T>(value: scale_value::Composite<T>) -> serde_json::Value {
    use scale_value::Composite;
    match value {
        Composite::Named(fields) => serde_json::Value::Object(
            fields
                .into_iter()
                .map(|(name, value)| (name, value_json(value)))
                .collect(),
        ),
        Composite::Unnamed(fields) => {
            serde_json::Value::Array(fields.into_iter().map(value_json).collect())
        }
    }
}

fn value_json<T>(value: scale_value::Value<T>) -> serde_json::Value {
    use scale_value::{Primitive, ValueDef};
    match value.value {
        ValueDef::Composite(value) => composite_json(value),
        ValueDef::Variant(value) => {
            serde_json::json!({"variant": value.name, "fields": composite_json(value.values)})
        }
        ValueDef::Primitive(Primitive::Bool(value)) => serde_json::Value::Bool(value),
        ValueDef::Primitive(Primitive::String(value)) => serde_json::Value::String(value),
        ValueDef::Primitive(Primitive::Char(value)) => serde_json::Value::String(value.to_string()),
        ValueDef::Primitive(Primitive::U128(value)) => serde_json::Value::String(value.to_string()),
        ValueDef::Primitive(Primitive::I128(value)) => serde_json::Value::String(value.to_string()),
        ValueDef::Primitive(Primitive::U256(value) | Primitive::I256(value)) => {
            serde_json::Value::String(hex::encode(value))
        }
        ValueDef::BitSequence(value) => {
            serde_json::Value::Array(value.iter().map(serde_json::Value::Bool).collect())
        }
    }
}

pub(crate) fn chain_codec(metadata: &[u8], request: &[u8]) -> Result<Vec<u8>, EngineError> {
    use crate::chain::blake2b;
    use subxt_core::{storage, tx::payload::Payload};
    let request: CodecRequest =
        serde_json::from_slice(request).map_err(|error| invalid_call(error.to_string()))?;
    let request = match request {
        CodecRequest::Twox128 { value } => {
            return Ok(
                storage::get_address_root_bytes(&storage::address::dynamic(value, "", ()))[..16]
                    .to_vec(),
            )
        }
        CodecRequest::Blake2b128 { value } => return Ok(blake2b::<16>(&value).to_vec()),
        CodecRequest::Blake2b256 { value } => return Ok(blake2b::<32>(&value).to_vec()),
        CodecRequest::Compact { value } => {
            use subxt_core::ext::codec::{Compact, Encode};
            let number = value
                .parse::<u128>()
                .map_err(|_| invalid_call("Compact 超出 u128"))?;
            return Ok(Compact(number).encode());
        }
        CodecRequest::ReadCompact { value } => {
            use subxt_core::ext::codec::{Compact, Decode, Encode};
            let mut bytes = value.as_slice();
            let number = Compact::<u128>::decode(&mut bytes)
                .map_err(|error| invalid_call(error.to_string()))?;
            let consumed = value.len() - bytes.len();
            if number.encode() != value[..consumed] {
                return Err(invalid_call("Compact 不是 canonical SCALE"));
            }
            return serde_json::to_vec(&(number.0.to_string(), consumed))
                .map_err(|error| invalid_call(error.to_string()));
        }

        CodecRequest::AccountEvmAddress { account_id } => {
            use sha3::{Digest, Keccak256};
            if account_id.len() != 32 {
                return Err(invalid_call("AccountId 必须为 32 字节"));
            }
            // 匹配固定的运行时AccountId32Mapper字节。 / Match the pinned Runtime AccountId32Mapper byte for byte.
            return Ok(if account_id[20..] == [0xee; 12] {
                account_id[..20].to_vec()
            } else {
                Keccak256::digest(&account_id)[12..].to_vec()
            });
        }
        CodecRequest::EvmAddress { address } => {
            use sha3::{Digest, Keccak256};
            let value = address
                .strip_prefix("0x")
                .ok_or_else(|| invalid_call("EVM 地址缺少 0x"))?;
            if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(invalid_call("EVM 地址必须是 20 字节十六进制"));
            }
            let lower = value.to_ascii_lowercase();
            if value.bytes().any(|b| b.is_ascii_lowercase())
                && value.bytes().any(|b| b.is_ascii_uppercase())
            {
                let hash = Keccak256::digest(lower.as_bytes());
                for (i, b) in value.bytes().enumerate() {
                    let nibble = if i % 2 == 0 {
                        hash[i / 2] >> 4
                    } else {
                        hash[i / 2] & 15
                    };
                    if b.is_ascii_alphabetic() && b.is_ascii_uppercase() != (nibble >= 8) {
                        return Err(invalid_call("EVM 地址大小写校验和无效"));
                    }
                }
            }
            return hex::decode(lower).map_err(|error| invalid_call(error.to_string()));
        }
        request => request,
    };
    let metadata = crate::chain::codec::decode_metadata_strict(metadata)?;
    match request {
        CodecRequest::UnsignedConstant { pallet, name } => {
            let value = crate::chain::account::decode_integer_constant(&metadata, &pallet, &name)?;
            Ok(value.to_string().into_bytes())
        }
        CodecRequest::Storage {
            pallet,
            entry,
            keys,
        } => {
            use subxt_core::storage::address::StorageHashers;
            let storage = metadata
                .pallet_by_name(&pallet)
                .and_then(|p| p.storage())
                .and_then(|s| s.entry_by_name(&entry))
                .ok_or_else(|| invalid_call("metadata 没有指定存储条目"))?;
            let types = StorageHashers::new(storage.entry_type(), metadata.types())
                .map_err(|error| invalid_call(error.to_string()))?;
            if keys.len() > types.iter().len() {
                return Err(invalid_call("存储键字段数量不匹配"));
            }
            let keys = keys
                .into_iter()
                .zip(types.iter())
                .map(|(field, (_, ty))| field_value(field, &metadata, ty))
                .collect::<Result<Vec<_>, _>>()?;
            storage_key(&metadata, &pallet, &entry, keys)
        }
        CodecRequest::DecodeStorage {
            pallet,
            entry,
            value,
        } => {
            let storage = metadata
                .pallet_by_name(&pallet)
                .and_then(|p| p.storage())
                .and_then(|s| s.entry_by_name(&entry))
                .ok_or_else(|| invalid_call("metadata 没有指定存储条目"))?;
            let mut bytes = value.as_slice();
            let decoded = decode_scale(&mut bytes, &metadata, storage.entry_type().value_ty())?;
            if !bytes.is_empty() {
                return Err(invalid_call("SCALE 存储值存在尾部字节"));
            }
            serde_json::to_vec(&value_json(decoded))
                .map_err(|error| invalid_call(error.to_string()))
        }
        CodecRequest::Call {
            pallet,
            method,
            args,
        } => {
            let call = metadata
                .pallet_by_name(&pallet)
                .and_then(|p| p.call_variant_by_name(&method))
                .ok_or_else(|| invalid_call("metadata 没有指定 RuntimeCall"))?;
            let args = match args {
                Field::Sequence(fields) if fields.len() == call.fields.len() => fields
                    .into_iter()
                    .zip(&call.fields)
                    .map(|(field, meta)| field_value(field, &metadata, meta.ty.id))
                    .collect::<Result<Vec<_>, _>>()?,
                Field::Encoded(bytes) => {
                    let mut input = bytes.as_slice();
                    let fields = call
                        .fields
                        .iter()
                        .map(|meta| decode_scale(&mut input, &metadata, meta.ty.id))
                        .collect::<Result<Vec<_>, _>>()?;
                    if !input.is_empty() {
                        return Err(invalid_call("RuntimeCall 参数存在尾部字节"));
                    }
                    fields
                }
                _ => return Err(invalid_call("RuntimeCall 参数不符合 metadata")),
            };
            let payload = subxt_core::tx::payload::dynamic(pallet, method, args);
            payload
                .encode_call_data(&metadata)
                .map_err(|error| invalid_call(error.to_string()))
        }
        CodecRequest::EvmKey { address } => {
            use subxt_core::storage::address::StorageHashers;
            if address.len() != 20 {
                return Err(invalid_call("EVM 地址长度无效"));
            }
            let entry = metadata
                .pallet_by_name("Revive")
                .and_then(|p| p.storage())
                .and_then(|s| s.entry_by_name("OriginalAccount"))
                .ok_or_else(|| invalid_call("metadata 没有 Revive.OriginalAccount"))?;
            let hashers = StorageHashers::new(entry.entry_type(), metadata.types())
                .map_err(|error| invalid_call(error.to_string()))?;
            let hashes = hashers
                .iter()
                .map(|(hash, _)| format!("{hash:?}"))
                .collect::<Vec<_>>();
            if hashes != ["Identity"] || format!("{:?}", entry.modifier()) != "Optional" {
                return Err(invalid_call("Revive.OriginalAccount 存储格式无效"));
            }
            storage_key(
                &metadata,
                "Revive",
                "OriginalAccount",
                vec![scale_value::Value::from_bytes(address)],
            )
        }
        _ => unreachable!("已处理纯协议操作"),
    }
}

#[cfg(test)]
#[path = "../../tests/metadata.rs"]
mod metadata_tests;

/// 从真实metadata借用扩展坐标，不复制或改写注册表。 / Borrow extended coordinates from real metadata without copying or rewriting the registry.
pub(crate) struct NativeExtension<'a> {
    identifier: &'a str,
    extra: u32,
    implicit: u32,
}
impl<'a> NativeExtension<'a> {
    pub(crate) fn identifier(&self) -> &'a str {
        self.identifier
    }
    pub(crate) fn extra_ty(&self) -> u32 {
        self.extra
    }
    pub(crate) fn additional_ty(&self) -> u32 {
        self.implicit
    }
}

/// 唯一原生交易合同：V5、认证管线1、账户认证位于全部业务检查之前。 / The only native transaction contract: V5, authentication pipeline 1. Account authentication is located before all business inspection.
pub(crate) fn native_extensions(
    metadata: &Metadata,
) -> Result<Vec<NativeExtension<'_>>, EngineError> {
    let ext = metadata.extrinsic();
    if !ext.supported_versions().contains(&5) {
        return Err(invalid_call("Runtime 未声明统一 V5 认证合同"));
    }
    let all = ext
        .transaction_extensions_by_version(1)
        .ok_or_else(|| invalid_call("缺少认证管线1"))?
        .map(|item| NativeExtension {
            identifier: item.identifier(),
            extra: item.extra_ty(),
            implicit: item.additional_ty(),
        })
        .collect::<Vec<_>>();
    if ext.transaction_extension_version_to_use_for_encoding() != 1
        || all.first().map(|item| item.identifier()) != Some("AccountAuth")
    {
        return Err(invalid_call("V5 账户认证扩展缺失或次序错误"));
    }
    let mut seen = std::collections::BTreeSet::new();
    if all.iter().any(|item| !seen.insert(item.identifier())) {
        return Err(invalid_call("重复的 V5 交易扩展"));
    }
    Ok(all.into_iter().skip(1).collect())
}

/// 按真实 metadata 核对各检查项的规范字节，不改写 metadata 或构造其他格式模板。 / Check the standard bytes of each check item according to the real metadata, and do not rewrite metadata or construct other format templates.
pub(crate) fn native_extension_bytes(
    metadata: &Metadata,
    genesis: [u8; 32],
    spec: u32,
    transaction: u32,
    nonce: u64,
) -> Result<(Vec<u8>, Vec<u8>), EngineError> {
    use subxt_core::ext::codec::{Compact, Encode};
    let mut explicit = Vec::new();
    let mut implicit = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for ext in native_extensions(metadata)? {
        seen.insert(ext.identifier());
        let (value, additional) = match ext.identifier() {
            "CheckSpecVersion" => (vec![], spec.encode()),
            "CheckTxVersion" => (vec![], transaction.encode()),
            "CheckGenesis" => (vec![], genesis.to_vec()),
            "CheckMortality" => (vec![0], genesis.to_vec()),
            "CheckNonce" => (Compact(nonce).encode(), vec![]),
            "ChargeTransactionPayment" => (Compact(0u128).encode(), vec![]),
            "CheckMetadataHash" => (vec![0], vec![0]),
            "AuthorizeCall"
            | "CheckNonZeroSender"
            | "CheckNonStakeSender"
            | "CheckWeight"
            | "EthSetOrigin"
            | "WeightReclaim" => (vec![], vec![]),
            _ => return Err(invalid_call("尚未核验的 V5 交易扩展")),
        };
        for (bytes, ty) in [(&value, ext.extra_ty()), (&additional, ext.additional_ty())] {
            let mut remaining = bytes.as_slice();
            let decoded = scale_value::scale::decode_as_type(&mut remaining, ty, metadata.types())
                .map_err(|e| invalid_call(e.to_string()))?;
            let mut canonical = Vec::new();
            decoded
                .encode_as_type_to(ty, metadata.types(), &mut canonical)
                .map_err(|e| invalid_call(e.to_string()))?;
            if !remaining.is_empty() || canonical != *bytes {
                return Err(invalid_call("V5 扩展字节与真实 metadata 不一致"));
            }
        }
        explicit.extend(value);
        implicit.extend(additional);
    }
    for required in [
        "AuthorizeCall",
        "CheckNonZeroSender",
        "CheckNonStakeSender",
        "CheckSpecVersion",
        "CheckTxVersion",
        "CheckGenesis",
        "CheckMortality",
        "CheckNonce",
        "CheckWeight",
        "ChargeTransactionPayment",
        "CheckMetadataHash",
        "EthSetOrigin",
        "WeightReclaim",
    ] {
        if !seen.contains(required) {
            return Err(invalid_call("V5 必需业务检查缺失"));
        }
    }
    Ok((explicit, implicit))
}
