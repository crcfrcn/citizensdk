//! 类型化公民付调用及带最终区块锚点的付款查询。

use crate::chain::codec::{chain_codec, decode_metadata_strict};
use crate::chain::{blake2b, AccountId32, FinalizedBlockRef, Hash32, RuntimeContext};
use crate::engine::CitizenEngine;
use crate::error::{ContractErrorCode, EngineError};
use crate::transaction::PreparedTransactionSummary;
use serde::Deserialize;
use serde_json::{json, Value};
use subxt_core::ext::codec::{DecodeAll, Encode};

const PALLET: &str = "CitizenPay";
const PAYEE_PALLETS: [&str; 2] = ["PublicEntity", "PrivateEntity"];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub genesis_hash: String,
    pub action: Action,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    PayOnce {
        signer: String,
        terms: Terms,
    },
    StartRecurring {
        signer: String,
        terms: Terms,
        interval: Interval,
    },
    Terminate {
        signer: String,
        agreement_id: String,
        payer: String,
        recipient: String,
        party: Party,
        actor: Option<Actor>,
    },
    Agreement {
        agreement_id: String,
    },
    Payment {
        agreement_id: String,
        period: u64,
    },
    Recipient {
        account: String,
    },
    Agreements {
        account: String,
        party: Party,
        limit: u32,
        cursor: Option<String>,
        anchor: Option<Anchor>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Terms {
    pub payer: String,
    pub recipient: String,
    pub amount: String,
    pub authorization_id: String,
    pub valid_until_ms: u64,
    pub actor: Option<Actor>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub cid: String,
    pub role: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interval {
    Monthly,
    Yearly,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Party {
    Payer,
    Recipient,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub hash: String,
    pub number: u64,
}

pub enum Response {
    Prepared(PreparedTransactionSummary),
    Finalized(Value),
}

fn invalid(message: &'static str) -> EngineError {
    EngineError::contract(ContractErrorCode::InvalidArgument, message)
}

fn unavailable() -> EngineError {
    EngineError::contract(
        ContractErrorCode::NotReady,
        "CitizenPay is unavailable on this finalized Runtime",
    )
}

fn hex32(value: &str) -> Result<[u8; 32], EngineError> {
    let mut bytes = [0; 32];
    let hex = value
        .strip_prefix("0x")
        .ok_or_else(|| invalid("Expected a 0x-prefixed 32-byte identifier"))?;
    hex::decode_to_slice(hex, &mut bytes).map_err(|_| invalid("Invalid 32-byte identifier"))?;
    Ok(bytes)
}

fn codec(context: &RuntimeContext, request: Value) -> Result<Vec<u8>, EngineError> {
    chain_codec(context.metadata(), &request.to_string().into_bytes())
}

fn key(
    context: &RuntimeContext,
    pallet: &str,
    entry: &str,
    keys: Vec<Value>,
) -> Result<Vec<u8>, EngineError> {
    codec(
        context,
        json!({"op":"storage","pallet":pallet,"entry":entry,"keys":keys}),
    )
}

fn encoded(bytes: &[u8]) -> Value {
    json!({"kind":"encoded","value":bytes})
}

fn storage_value(
    context: &RuntimeContext,
    pallet: &str,
    entry: &str,
    bytes: Vec<u8>,
) -> Result<Value, EngineError> {
    let malformed = || {
        EngineError::contract(
            ContractErrorCode::Integrity,
            "Malformed CitizenPay storage value",
        )
    };
    let mut value: Value = serde_json::from_slice(&codec(
        context,
        json!({"op":"decode_storage","pallet":pallet,"entry":entry,"value":bytes}),
    )?)
    .map_err(|_| malformed())?;
    for field in ["payer_account_id", "recipient_account_id"] {
        let mut encoded = &value[field];
        while let Some(items) = encoded
            .as_array()
            .filter(|items| items.len() == 1 && items[0].is_array())
        {
            encoded = &items[0];
        }
        let bytes = encoded
            .as_array()
            .filter(|items| items.len() == 32)
            .ok_or_else(malformed)?
            .iter()
            .map(|byte| {
                byte.as_str()
                    .and_then(|text| text.parse::<u8>().ok())
                    .ok_or_else(malformed)
            })
            .collect::<Result<Vec<_>, _>>()?;
        value[field] = Value::String(format!("0x{}", hex::encode(bytes)));
    }
    Ok(value)
}

fn encode_actor(actor: Option<Actor>) -> Result<Option<(Vec<u8>, Vec<u8>)>, EngineError> {
    actor
        .map(|actor| {
            if actor.cid.is_empty()
                || actor.cid.len() > 32
                || actor.role.is_empty()
                || actor.role.len() > 32
            {
                return Err(invalid("Invalid institution CID or role length"));
            }
            Ok((actor.cid.into_bytes(), actor.role.into_bytes()))
        })
        .transpose()
}

fn amount(value: &str) -> Result<u128, EngineError> {
    let value = value
        .parse::<u128>()
        .map_err(|_| invalid("Invalid CitizenPay amount"))?;
    if value == 0 {
        return Err(invalid("CitizenPay amount must be positive"));
    }
    Ok(value)
}

pub fn agreement_id(payer: &str, authorization_id: &str) -> Result<String, EngineError> {
    let bytes = (b"citizenpay/v1", hex32(payer)?, hex32(authorization_id)?).encode();
    Ok(format!("0x{}", hex::encode(blake2b::<32>(&bytes))))
}

fn coordinates(context: &RuntimeContext, name: &str, index: u8) -> Result<[u8; 2], EngineError> {
    let metadata = decode_metadata_strict(context.metadata())?;
    let pallet = metadata.pallet_by_name(PALLET).ok_or_else(unavailable)?;
    let call = pallet.call_variant_by_name(name).ok_or_else(unavailable)?;
    if pallet.index() != 23 || call.index != index {
        return Err(unavailable());
    }
    Ok([23, index])
}

async fn recipient_registered(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    account: [u8; 32],
    chain_prefix: u16,
) -> Result<bool, EngineError> {
    let reverse_keys = PAYEE_PALLETS
        .into_iter()
        .map(|pallet| {
            key(
                context,
                pallet,
                "AccountRegisteredCid",
                vec![encoded(&account)],
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rows = engine.storage_batch_at(block.into(), reverse_keys).await?;
    let [public, private] = rows.as_slice() else {
        return Err(EngineError::contract(
            ContractErrorCode::Integrity,
            "Incomplete institution proof",
        ));
    };
    let (pallet, row) = match (public, private) {
        (Some(row), None) => (PAYEE_PALLETS[0], row),
        (None, Some(row)) => (PAYEE_PALLETS[1], row),
        _ => return Ok(false),
    };
    let Ok((cid, name)) = <(Vec<u8>, Vec<u8>)>::decode_all(&mut row.as_slice()) else {
        return Ok(false);
    };
    if cid.is_empty() || cid.len() > 32 || name.is_empty() {
        return Ok(false);
    }
    let mut derivation = b"GMB\x02".to_vec();
    derivation.extend_from_slice(&chain_prefix.to_le_bytes());
    derivation.extend_from_slice(&cid);
    if blake2b::<32>(&derivation) != account {
        return Ok(false);
    }
    let forward = key(
        context,
        pallet,
        "InstitutionAccounts",
        vec![encoded(&cid.encode()), encoded(&name.encode())],
    )?;
    let institution = key(
        context,
        pallet,
        "Institutions",
        vec![encoded(&cid.encode())],
    )?;
    let rows = engine
        .storage_batch_at(block.into(), vec![forward, institution])
        .await?;
    Ok(
        matches!(rows.as_slice(), [Some(record),Some(_)] if record.get(..32) == Some(account.as_slice())),
    )
}

impl Request {
    pub(crate) async fn execute(
        self,
        engine: &CitizenEngine,
        prefix: u16,
    ) -> Result<Response, EngineError> {
        let genesis = engine.genesis_hash()?;
        if genesis.as_bytes() != &hex32(&self.genesis_hash)? {
            return Err(invalid(
                "CitizenPay request targets a different genesis hash",
            ));
        }
        let block = match &self.action {
            Action::Agreements {
                anchor: Some(anchor),
                ..
            } => {
                engine
                    .resolve_finalized_block(
                        Hash32::from_bytes(hex32(&anchor.hash)?),
                        anchor.number,
                    )
                    .await?
            }
            _ => engine.finalized_head().await?,
        };
        let context = engine.runtime_context_at(block.into()).await?;
        coordinates(&context, "pay_once", 0)?;
        let payload = |value: Value| {
            Response::Finalized(json!({
                "genesisHash": self.genesis_hash,
                "block": {"hash": format!("0x{}",hex::encode(block.hash().as_bytes())), "number":block.number()},
                "value":value,
            }))
        };
        match self.action {
            Action::PayOnce { signer, terms } => {
                Self::prepare(engine, &context, block, signer, terms, None, prefix).await
            }
            Action::StartRecurring {
                signer,
                terms,
                interval,
            } => {
                Self::prepare(
                    engine,
                    &context,
                    block,
                    signer,
                    terms,
                    Some(interval),
                    prefix,
                )
                .await
            }
            Action::Terminate {
                signer,
                agreement_id,
                payer,
                recipient,
                party,
                actor,
            } => {
                let payer = hex32(&payer)?;
                let recipient = hex32(&recipient)?;
                let signer = hex32(&signer)?;
                let account = match party {
                    Party::Payer => payer,
                    Party::Recipient => recipient,
                };
                if payer == recipient || (actor.is_none() && signer != account) {
                    return Err(invalid("Invalid CitizenPay termination signer or parties"));
                }
                let coordinates = coordinates(&context, "terminate", 2)?;
                let call = termination_call(
                    coordinates,
                    hex32(&agreement_id)?,
                    payer,
                    recipient,
                    party,
                    actor,
                )?;
                Ok(Response::Prepared(
                    engine
                        .prepare_transaction(AccountId32::from_bytes(signer), call)
                        .await?,
                ))
            }
            Action::Agreement { agreement_id } => {
                let key = key(
                    &context,
                    PALLET,
                    "Agreements",
                    vec![encoded(&hex32(&agreement_id)?)],
                )?;
                let value = engine
                    .storage_at(block.into(), key)
                    .await?
                    .map(|bytes| storage_value(&context, PALLET, "Agreements", bytes))
                    .transpose()?;
                Ok(payload(json!(value)))
            }
            Action::Payment {
                agreement_id,
                period,
            } => {
                let key = key(
                    &context,
                    PALLET,
                    "Payments",
                    vec![encoded(&hex32(&agreement_id)?), encoded(&period.encode())],
                )?;
                let value = engine
                    .storage_at(block.into(), key)
                    .await?
                    .map(|bytes| storage_value(&context, PALLET, "Payments", bytes))
                    .transpose()?;
                Ok(payload(json!(value)))
            }
            Action::Recipient { account } => Ok(payload(json!(
                recipient_registered(engine, &context, block, hex32(&account)?, prefix).await?
            ))),
            Action::Agreements {
                account,
                party,
                limit,
                cursor,
                anchor,
            } => {
                if !(1..=100).contains(&limit) || cursor.is_some() != anchor.is_some() {
                    return Err(invalid("CitizenPay page requires a bounded limit and an anchor for each continuation"));
                }
                let account = hex32(&account)?;
                let entry = match party {
                    Party::Payer => "AgreementsByPayer",
                    Party::Recipient => "AgreementsByRecipient",
                };
                let root = subxt_core::storage::get_address_root_bytes(
                    &subxt_core::dynamic::storage(PALLET, entry, ()),
                );
                let prefix: Vec<_> = root
                    .into_iter()
                    .chain(blake2b::<16>(&account))
                    .chain(account)
                    .collect();
                let cursor = cursor
                    .map(|cursor| {
                        let id = hex32(&cursor)?;
                        Ok::<_, EngineError>([prefix.as_slice(), id.as_slice()].concat())
                    })
                    .transpose()?;
                let keys = engine
                    .storage_keys_paged(block, prefix.clone(), cursor, limit)
                    .await?;
                let ids = keys
                    .iter()
                    .map(|key| {
                        let id: [u8; 32] = key
                            .strip_prefix(prefix.as_slice())
                            .and_then(|tail| tail.try_into().ok())
                            .ok_or_else(|| {
                                EngineError::contract(
                                    ContractErrorCode::Integrity,
                                    "Unexpected CitizenPay page key",
                                )
                            })?;
                        Ok::<_, EngineError>(id)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let keys = ids
                    .iter()
                    .map(|id| key(&context, PALLET, "Agreements", vec![encoded(id)]))
                    .collect::<Result<Vec<_>, _>>()?;
                let rows = if keys.is_empty() {
                    Vec::new()
                } else {
                    engine.storage_batch_at(block.into(), keys).await?
                };
                if rows.len() != ids.len() {
                    return Err(EngineError::contract(
                        ContractErrorCode::Integrity,
                        "Incomplete CitizenPay page proof",
                    ));
                }
                let items = ids.iter().zip(rows).map(|(id,row)| {
                    let row = row.ok_or_else(|| EngineError::contract(ContractErrorCode::Integrity,"Missing indexed CitizenPay agreement"))?;
                    Ok::<_,EngineError>(json!({"agreementId":format!("0x{}",hex::encode(id)),"agreement":storage_value(&context,PALLET,"Agreements",row)?}))
                }).collect::<Result<Vec<_>,_>>()?;
                let next = (ids.len() == limit as usize)
                    .then(|| ids.last())
                    .flatten()
                    .map(|id| format!("0x{}", hex::encode(id)));
                Ok(payload(json!({"items":items,"cursor":next})))
            }
        }
    }

    async fn prepare(
        engine: &CitizenEngine,
        context: &RuntimeContext,
        block: FinalizedBlockRef,
        signer: String,
        terms: Terms,
        interval: Option<Interval>,
        prefix: u16,
    ) -> Result<Response, EngineError> {
        let payer = hex32(&terms.payer)?;
        let signer = hex32(&signer)?;
        let recipient = hex32(&terms.recipient)?;
        let amount = amount(&terms.amount)?;
        if payer == recipient || (terms.actor.is_none() && payer != signer) {
            return Err(invalid("Invalid CitizenPay signer or payment accounts"));
        }
        if !recipient_registered(engine, context, block, recipient, prefix).await? {
            return Err(invalid(
                "Recipient is not a registered institution Citizen Pay account",
            ));
        }
        let (name, index) = if interval.is_some() {
            ("start_recurring", 1)
        } else {
            ("pay_once", 0)
        };
        let call = payment_call(
            coordinates(context, name, index)?,
            payer,
            recipient,
            amount,
            interval,
            terms,
        )?;
        Ok(Response::Prepared(
            engine
                .prepare_transaction(AccountId32::from_bytes(signer), call)
                .await?,
        ))
    }
}

fn termination_call(
    coordinates: [u8; 2],
    id: [u8; 32],
    payer: [u8; 32],
    recipient: [u8; 32],
    party: Party,
    actor: Option<Actor>,
) -> Result<Vec<u8>, EngineError> {
    let mut call = coordinates.to_vec();
    call.extend((id, payer, recipient, party as u8, encode_actor(actor)?).encode());
    Ok(call)
}

fn payment_call(
    coordinates: [u8; 2],
    payer: [u8; 32],
    recipient: [u8; 32],
    amount: u128,
    interval: Option<Interval>,
    terms: Terms,
) -> Result<Vec<u8>, EngineError> {
    let mut call = coordinates.to_vec();
    call.extend((payer, recipient, amount).encode());
    if let Some(interval) = interval {
        call.push(interval as u8);
    }
    call.extend(
        (
            hex32(&terms.authorization_id)?,
            terms.valid_until_ms,
            encode_actor(terms.actor)?,
        )
            .encode(),
    );
    Ok(call)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citizenpay_rejects_historical_runtime_without_the_pallet() {
        use crate::chain::{RuntimeVersion, VerifiedBlockRef};
        let metadata = hex::decode(
            crate::fixtures::FIXTURE_PERSONAL_HEX
                .trim()
                .trim_start_matches("0x"),
        )
        .unwrap();
        let context = RuntimeContext::try_new(
            VerifiedBlockRef::finalized(Hash32::from_bytes([9; 32]), 1668),
            RuntimeVersion::new(12, 11),
            metadata,
        )
        .unwrap();
        assert!(coordinates(&context, "pay_once", 0).is_err());
    }

    #[test]
    #[ignore = "requires CitizenPay candidate Runtime metadata"]
    fn citizenpay_candidate_metadata_proves_hook_receipt() {
        use crate::chain::{RuntimeVersion, VerifiedBlockRef};
        let path =
            std::env::var_os("CITIZENPAY_TEST_METADATA").expect("candidate V15 metadata path");
        let metadata = std::fs::read_to_string(path).unwrap();
        let context = RuntimeContext::try_new(
            VerifiedBlockRef::finalized(Hash32::from_bytes([9; 32]), 100),
            RuntimeVersion::new(13, 12),
            hex::decode(metadata.trim().trim_start_matches("0x")).unwrap(),
        )
        .unwrap();
        for (name, index) in [("pay_once", 0), ("start_recurring", 1), ("terminate", 2)] {
            assert_eq!(coordinates(&context, name, index).unwrap(), [23, index]);
        }
        // The module stores this same type for extrinsic and on_initialize payments.
        let payment = (
            [0x11u8; 32],
            [0x22u8; 32],
            10_000u128,
            0u8,
            10u128,
            2u8,
            100u64,
        )
            .encode();
        let decoded = storage_value(&context, PALLET, "Payments", payment).unwrap();
        assert_eq!(
            decoded["payer_account_id"],
            format!("0x{}", "11".repeat(32))
        );
        assert_eq!(
            decoded["recipient_account_id"],
            format!("0x{}", "22".repeat(32))
        );
        assert_eq!(decoded["amount"], "10000");
        assert_eq!(decoded["block_number"], "100");
        assert_eq!(decoded["status"]["variant"], "Paid");
        assert_eq!(decoded["status"]["fields"]["fee"], "10");
    }

    #[test]
    fn citizenpay_encoding_matches_runtime_and_wallet_golden() {
        let source = include_str!("../../citizenchain/runtime/primitives/tests/fixtures/call.json");
        let fixture: Value = serde_json::from_str(source).unwrap();
        let payer = format!("0x{}", "11".repeat(32));
        let recipient = format!("0x{}", "22".repeat(32));
        let authorization = format!("0x{}", "33".repeat(32));
        let id = hex32(&agreement_id(&payer, &authorization).unwrap()).unwrap();
        let actor = || {
            Some(Actor {
                cid: "LN001-NRC0G-944805165-2026".into(),
                role: "RCHAIR".into(),
            })
        };
        let terms = |actor| Terms {
            payer: payer.clone(),
            recipient: recipient.clone(),
            amount: "10000".into(),
            authorization_id: authorization.clone(),
            valid_until_ms: 1_800_000_000_000,
            actor,
        };
        let rows = fixture["citizenpay"].as_array().unwrap();
        let calls = [
            payment_call([23, 0], [0x11; 32], [0x22; 32], 10_000, None, terms(None)).unwrap(),
            payment_call(
                [23, 1],
                [0x11; 32],
                [0x22; 32],
                10_000,
                Some(Interval::Yearly),
                terms(actor()),
            )
            .unwrap(),
            termination_call(
                [23, 2],
                id,
                [0x11; 32],
                [0x22; 32],
                Party::Recipient,
                actor(),
            )
            .unwrap(),
        ];
        for (encoded, golden) in calls.into_iter().zip(rows) {
            assert_eq!(
                format!("0x{}", hex::encode(encoded)),
                golden["expected_call_data_hex"]
            );
        }
    }
}
