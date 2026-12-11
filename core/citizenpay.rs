//! 类型化公民付调用及带最终区块锚点的付款查询。

use crate::chain::codec::{chain_codec, decode_metadata_strict};
use crate::chain::{blake2b, AccountId32, FinalizedBlockRef, Hash32, RuntimeContext};
use crate::engine::CitizenEngine;
use crate::error::{ContractErrorCode, EngineError};
use crate::transaction::PreparedTransactionSummary;
use serde::{Deserialize, Serialize};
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
        subject: Option<RecipientSubject>,
    },
    PrepareCitizenAppSubscription {
        signer: String,
        quote: MembershipQuote,
    },
    CitizenAppAgreement {
        agreement_id: String,
    },
    CitizenAppAuthorization {
        payer_cid: String,
        authorization_id: String,
    },
    CitizenAppPayment {
        agreement_id: String,
        period: u64,
    },
    ResolveRecipient {
        subject: RecipientSubject,
    },
    RecipientHistory {
        subject: Option<RecipientSubject>,
        account: Option<String>,
        records: HistoryKind,
        limit: u32,
        cursor: Option<String>,
        anchor: Option<Anchor>,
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
    pub recipient_subject: RecipientSubject,
    pub amount: String,
    pub authorization_id: String,
    pub valid_until_ms: u64,
    pub actor: Option<Actor>,
}

/// The App forwards its frozen server quote. Only payment facts enter the Runtime call.
#[derive(Debug, Deserialize)]
pub struct MembershipQuote {
    user: MembershipUser,
    action: MembershipAction,
    merchant: MembershipMerchant,
    authorization_id: String,
    quote_digest: String,
    amount_fen: u64,
    renewal_fen: u64,
    quoted_at: u64,
    expires_at: u64,
    quoted_paid_until: u64,
    previous_terms: Option<MembershipPrevious>,
}

#[derive(Debug, Deserialize)]
struct MembershipUser {
    cid_number: String,
    chain_id: String,
    genesis_hash: String,
}

#[derive(Debug, Deserialize)]
struct MembershipMerchant {
    recipient_cid: String,
    recipient_account: String,
}

#[derive(Debug, Deserialize)]
struct MembershipPrevious {
    agreement_id: String,
    terms_revision: u64,
    next_period: u64,
    next_due: u64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MembershipAction {
    Start,
    Change,
    Cancel,
}

impl MembershipAction {
    fn runtime_call(self) -> (&'static str, u8) {
        match self {
            Self::Start => ("citizen_app_subscribe", 3),
            Self::Change => ("citizen_app_change_subscription", 4),
            Self::Cancel => ("citizen_app_cancel_subscription", 5),
        }
    }
}

impl MembershipQuote {
    fn encode_call(&self, coordinates: [u8; 2]) -> Result<Vec<u8>, EngineError> {
        let person = RecipientSubject::Person(self.user.cid_number.clone());
        let institution = RecipientSubject::Institution(self.merchant.recipient_cid.clone());
        let (_, payer_cid) = person.parts()?;
        let (_, recipient_cid) = institution.parts()?;
        if self.renewal_fen == 0 || self.quoted_at >= self.expires_at {
            return Err(invalid("Invalid Citizen App membership quote terms"));
        }
        let mut bytes = coordinates.to_vec();
        (
            payer_cid,
            recipient_cid,
            hex32(&self.merchant.recipient_account)?,
            u128::from(self.amount_fen),
            u128::from(self.renewal_fen),
            hex32(&self.authorization_id)?,
            hex32(&self.quote_digest)?,
            self.quoted_at,
            self.expires_at,
        ).encode_to(&mut bytes);
        match (self.action, &self.previous_terms) {
            (MembershipAction::Start, None) if self.amount_fen > 0 => {}
            (MembershipAction::Change | MembershipAction::Cancel, Some(previous)) => {
                (hex32(&previous.agreement_id)?, previous.terms_revision, previous.next_period, previous.next_due)
                    .encode_to(&mut bytes);
                if matches!(self.action, MembershipAction::Change) {
                    if self.quoted_paid_until <= self.quoted_at {
                        return Err(invalid("Invalid Citizen App membership renewal boundary"));
                    }
                    self.quoted_paid_until.encode_to(&mut bytes);
                } else if self.amount_fen != 0 {
                    return Err(invalid("A Citizen App membership cancellation has no principal"));
                }
            }
            _ => return Err(invalid("Invalid Citizen App membership quote action")),
        }
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "cid", rename_all = "camelCase")]
pub enum RecipientSubject {
    Institution(String),
    Person(String),
}

impl RecipientSubject {
    fn parts(&self) -> Result<(u8, &[u8]), EngineError> {
        let (kind, cid) = match self {
            Self::Institution(cid) => (0, cid.as_str()),
            Self::Person(cid) => (1, cid.as_str()),
        };
        if cid.is_empty()
            || cid.len() > 32
            || !cid
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'-')
            || kind == 1
                && !cid.split('-').nth(1).is_some_and(|segment| {
                    segment.len() == 5 && matches!(&segment[..4], "CTZN" | "NATP")
                })
        {
            return Err(invalid("Invalid CitizenPay recipient CID"));
        }
        Ok((kind, cid.as_bytes()))
    }

    fn encode_scale(&self) -> Result<Vec<u8>, EngineError> {
        let (kind, cid) = self.parts()?;
        Ok((kind, cid).encode())
    }

    fn address(&self, prefix: u16) -> Result<[u8; 32], EngineError> {
        let (kind, cid) = self.parts()?;
        let mut preimage = b"GMB".to_vec();
        preimage.push(if kind == 1 { 0x09 } else { 0x02 });
        preimage.extend_from_slice(&prefix.to_le_bytes());
        preimage.extend_from_slice(cid);
        Ok(blake2b::<32>(&preimage))
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryKind {
    Agreements,
    Payments,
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

fn projected_bytes(value: &Value) -> Option<Vec<u8>> {
    let mut value = value;
    while let Some(items) = value
        .as_array()
        .filter(|items| items.len() == 1 && items[0].is_array())
    {
        value = &items[0];
    }
    value
        .as_array()?
        .iter()
        .map(|byte| byte.as_str()?.parse::<u8>().ok())
        .collect()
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
    let mut value = storage_value_raw(context, pallet, entry, bytes)?;
    for field in ["payer_account_id", "recipient_account_id"] {
        let bytes = projected_bytes(&value[field])
            .filter(|bytes| bytes.len() == 32)
            .ok_or_else(malformed)?;
        value[field] = Value::String(format!("0x{}", hex::encode(bytes)));
    }
    if let Some(subject) = value.get("recipient_subject") {
        let kind = match subject["variant"].as_str() {
            Some("Institution") => "institution",
            Some("Person") => "person",
            _ => return Err(malformed()),
        };
        let cid = projected_bytes(&subject["fields"])
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(malformed)?;
        value["recipient_subject"] = json!({"kind":kind,"cid":cid});
    }
    if let Some(credited) = value.get("credited_account_id") {
        value["credited_account_id"] = match credited["variant"].as_str() {
            Some("None") => Value::Null,
            Some("Some") => {
                let bytes = projected_bytes(&credited["fields"])
                    .filter(|bytes| bytes.len() == 32)
                    .ok_or_else(malformed)?;
                Value::String(format!("0x{}", hex::encode(bytes)))
            }
            _ => return Err(malformed()),
        };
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
    let required_field = match index {
        0 | 1 => Some("recipient_subject"),
        3..=5 => Some("order"),
        _ => None,
    };
    if required_field.is_some_and(|required| !call.fields.iter().any(|field| field.name.as_deref() == Some(required))) {
        return Err(unavailable());
    }
    Ok([23, index])
}

async fn personal_subject_for_account(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    account: [u8; 32],
) -> Result<Option<RecipientSubject>, EngineError> {
    let reverse = key(
        context,
        PALLET,
        "PersonalRecipientsByAccount",
        vec![encoded(&account)],
    )?;
    let Some(raw) = engine.storage_at(block.into(), reverse).await? else {
        return Ok(None);
    };
    let decoded = Vec::<u8>::decode_all(&mut raw.as_slice())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(RecipientSubject::Person)
        .ok_or_else(|| {
            EngineError::contract(
                ContractErrorCode::Integrity,
                "Malformed CitizenPay account index",
            )
        })?;
    decoded.parts()?;
    Ok(Some(decoded))
}

async fn recipient_registered(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    account: [u8; 32],
    chain_prefix: u16,
    expected: Option<&RecipientSubject>,
) -> Result<bool, EngineError> {
    if let Some(subject) = expected {
        if subject.address(chain_prefix)? != account {
            return Ok(false);
        }
        if let RecipientSubject::Person(_) = subject {
            return person_registered(engine, context, block, subject, account).await;
        }
    }
    if expected.is_none() {
        if let Some(subject) = personal_subject_for_account(engine, context, block, account).await?
        {
            if subject.address(chain_prefix)? != account {
                return Ok(false);
            }
            return person_registered(engine, context, block, &subject, account).await;
        }
    }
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
    if cid.is_empty()
        || cid.len() > 32
        || name.is_empty()
        || expected.is_some_and(|subject| {
            subject
                .parts()
                .is_ok_and(|(_, pinned)| pinned != cid.as_slice())
        })
    {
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

async fn person_registered(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    subject: &RecipientSubject,
    derived: [u8; 32],
) -> Result<bool, EngineError> {
    let (_, cid) = subject.parts()?;
    let cid_key = encoded(&cid.encode());
    let keys = vec![
        key(context, "Identity", "AccountIdByCid", vec![cid_key.clone()])?,
        key(context, "Identity", "CidRegistry", vec![cid_key])?,
        key(
            context,
            "Identity",
            "CidByAccountId",
            vec![encoded(&derived)],
        )?,
        key(
            context,
            "PublicEntity",
            "AccountRegisteredCid",
            vec![encoded(&derived)],
        )?,
        key(
            context,
            "PrivateEntity",
            "AccountRegisteredCid",
            vec![encoded(&derived)],
        )?,
    ];
    let rows = engine.storage_batch_at(block.into(), keys).await?;
    let [Some(wallet), Some(record), None, None, None] = rows.as_slice() else {
        return Ok(false);
    };
    if wallet.len() != 32 {
        return Ok(false);
    }
    let registry = storage_value_raw(context, "Identity", "CidRegistry", record.clone())?;
    if registry["status"]["variant"] != "Active" || registry["revoked_at"]["variant"] != "None" {
        return Ok(false);
    }
    let reverse = key(context, "Identity", "CidByAccountId", vec![encoded(wallet)])?;
    Ok(engine
        .storage_at(block.into(), reverse)
        .await?
        .and_then(|raw| Vec::<u8>::decode_all(&mut raw.as_slice()).ok())
        .as_deref()
        == Some(cid))
}

fn storage_value_raw(
    context: &RuntimeContext,
    pallet: &str,
    entry: &str,
    bytes: Vec<u8>,
) -> Result<Value, EngineError> {
    serde_json::from_slice(&codec(
        context,
        json!({"op":"decode_storage","pallet":pallet,"entry":entry,"value":bytes}),
    )?)
    .map_err(|_| EngineError::contract(ContractErrorCode::Integrity, "Malformed state proof"))
}

fn subject_history_prefix(subject: &RecipientSubject, index: &str) -> Result<Vec<u8>, EngineError> {
    let encoded_subject = subject.encode_scale()?;
    let root = subxt_core::storage::get_address_root_bytes(&subxt_core::dynamic::storage(
        PALLET,
        index,
        (),
    ));
    Ok(root
        .into_iter()
        .chain(blake2b::<16>(&encoded_subject))
        .chain(encoded_subject)
        .collect())
}

async fn subject_history(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    subject: RecipientSubject,
    records: HistoryKind,
    limit: u32,
    cursor: Option<String>,
) -> Result<Value, EngineError> {
    if !(1..=100).contains(&limit) {
        return Err(invalid("Invalid CitizenPay history limit"));
    }
    let (index, entry, suffix_len) = match records {
        HistoryKind::Agreements => ("AgreementsByRecipientSubject", "Agreements", 32),
        HistoryKind::Payments => ("PaymentsByRecipientSubject", "Payments", 40),
    };
    let prefix = subject_history_prefix(&subject, index)?;
    let start = cursor
        .map(|token| {
            let raw = hex::decode(
                token
                    .strip_prefix("0x")
                    .ok_or_else(|| invalid("Invalid history cursor"))?,
            )
            .map_err(|_| invalid("Invalid history cursor"))?;
            let block_hash = block.hash();
            let key = raw
                .strip_prefix(block_hash.as_bytes().as_slice())
                .filter(|key| {
                    key.strip_prefix(prefix.as_slice())
                        .is_some_and(|suffix| suffix.len() == suffix_len)
                })
                .ok_or_else(|| {
                    invalid("History cursor does not match the finalized block or subject")
                })?;
            Ok::<_, EngineError>(key.to_vec())
        })
        .transpose()?;
    let rows = engine
        .storage_keys_paged(block, prefix.clone(), start, limit)
        .await?;
    let mut keys = Vec::with_capacity(rows.len());
    let mut positions = Vec::with_capacity(rows.len());
    for index_key in &rows {
        let suffix = index_key
            .strip_prefix(prefix.as_slice())
            .filter(|tail| tail.len() == suffix_len)
            .ok_or_else(|| {
                EngineError::contract(
                    ContractErrorCode::Integrity,
                    "Unexpected CitizenPay history key",
                )
            })?;
        let id = &suffix[..32];
        let mut arguments = vec![encoded(id)];
        let period = if suffix_len == 40 {
            arguments.push(encoded(&suffix[32..]));
            Some(u64::from_le_bytes(
                suffix[32..].try_into().expect("checked length"),
            ))
        } else {
            None
        };
        keys.push(key(context, PALLET, entry, arguments)?);
        positions.push((format!("0x{}", hex::encode(id)), period));
    }
    let values = if keys.is_empty() {
        Vec::new()
    } else {
        engine.storage_batch_at(block.into(), keys).await?
    };
    if values.len() != positions.len() {
        return Err(EngineError::contract(
            ContractErrorCode::Integrity,
            "Incomplete CitizenPay history page",
        ));
    }
    let items = values.into_iter().zip(positions).map(|(value,(id,period))| {
        let raw = value.ok_or_else(|| EngineError::contract(ContractErrorCode::Integrity,"Missing indexed CitizenPay history"))?;
        Ok::<_,EngineError>(json!({"agreementId":id,"period":period,"record":storage_value(context,PALLET,entry,raw)?}))
    }).collect::<Result<Vec<_>,_>>()?;
    let next = if rows.len() == limit as usize {
        rows.last().map(|key| {
            format!(
                "0x{}{}",
                hex::encode(block.hash().as_bytes()),
                hex::encode(key)
            )
        })
    } else {
        None
    };
    Ok(json!({"items":items,"cursor":next}))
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
            }
            | Action::RecipientHistory {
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
        let chain_id = engine.network_identity()?.chain_id().to_owned();
        let payload = |value: Value| {
            Response::Finalized(json!({
                "genesisHash": self.genesis_hash,
                "chainId": chain_id,
                "block": {"hash": format!("0x{}",hex::encode(block.hash().as_bytes())), "number":block.number()},
                "value":value,
            }))
        };
        match self.action {
            Action::PrepareCitizenAppSubscription { signer, quote } => {
                prepare_membership(engine, &context, block, prefix, &chain_id, &self.genesis_hash, signer, quote).await
            }
            Action::CitizenAppAgreement { agreement_id } => {
                let key = encoded(&hex32(&agreement_id)?);
                Ok(payload(membership_record(engine, &context, block, "CidAgreements", vec![key]).await?))
            }
            Action::CitizenAppAuthorization { payer_cid, authorization_id } => {
                let subject = RecipientSubject::Person(payer_cid);
                let (_, cid) = subject.parts()?;
                let arguments = vec![encoded(&cid.encode()), encoded(&hex32(&authorization_id)?)];
                Ok(payload(membership_record(engine, &context, block, "CidAuthorizationResults", arguments).await?))
            }
            Action::CitizenAppPayment { agreement_id, period } => {
                let arguments = vec![encoded(&hex32(&agreement_id)?), encoded(&period.encode())];
                Ok(payload(membership_record(engine, &context, block, "CidPayments", arguments).await?))
            }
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
            Action::Recipient { account, subject } => Ok(payload(json!(
                recipient_registered(
                    engine,
                    &context,
                    block,
                    hex32(&account)?,
                    prefix,
                    subject.as_ref()
                )
                .await?
            ))),
            Action::ResolveRecipient { subject } => {
                let address = subject.address(prefix)?;
                let eligible =
                    recipient_registered(engine, &context, block, address, prefix, Some(&subject))
                        .await?;
                Ok(payload(
                    json!({"subject":subject,"accountId":format!("0x{}",hex::encode(address)),"eligible":eligible}),
                ))
            }
            Action::RecipientHistory {
                subject,
                account,
                records,
                limit,
                cursor,
                anchor,
            } => {
                if cursor.is_some() != anchor.is_some() {
                    return Err(invalid(
                        "CitizenPay history continuation requires the original final anchor",
                    ));
                }
                let subject = match (subject, account) {
                    (Some(subject), None) => subject,
                    (None, Some(account)) => {
                        let account = hex32(&account)?;
                        let subject =
                            personal_subject_for_account(engine, &context, block, account)
                                .await?
                                .ok_or_else(|| invalid("Unknown personal CitizenPay address"))?;
                        if subject.address(prefix)? != account {
                            return Err(EngineError::contract(
                                ContractErrorCode::Integrity,
                                "CitizenPay address index mismatch",
                            ));
                        }
                        subject
                    }
                    _ => {
                        return Err(invalid(
                            "Provide exactly one recipient subject or personal CitizenPay address",
                        ))
                    }
                };
                Ok(payload(
                    subject_history(engine, &context, block, subject, records, limit, cursor)
                        .await?,
                ))
            }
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
        if !recipient_registered(
            engine,
            context,
            block,
            recipient,
            prefix,
            Some(&terms.recipient_subject),
        )
        .await?
        {
            return Err(invalid(
                "CitizenPay recipient CID and account are not eligible",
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

async fn membership_record(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    entry: &str,
    arguments: Vec<Value>,
) -> Result<Value, EngineError> {
    coordinates(context, "citizen_app_subscribe", 3)?;
    let key = key(context, PALLET, entry, arguments)?;
    match engine.storage_at(block.into(), key).await? {
        Some(raw) => membership_value(context, entry, raw),
        None => Ok(Value::Null),
    }
}

fn membership_value(context: &RuntimeContext, entry: &str, raw: Vec<u8>) -> Result<Value, EngineError> {
    let malformed = || EngineError::contract(ContractErrorCode::Integrity, "Malformed Citizen App membership state");
    let account = |value: &Value| {
        let bytes = projected_bytes(value).filter(|bytes| bytes.len() == 32).ok_or_else(malformed)?;
        Ok::<_, EngineError>(Value::String(format!("0x{}", hex::encode(bytes))))
    };
    let mut value = storage_value_raw(context, PALLET, entry, raw)?;
    for field in ["payer_cid", "recipient_cid"] {
        let cid = projected_bytes(&value[field]).and_then(|bytes| String::from_utf8(bytes).ok()).ok_or_else(malformed)?;
        value[field] = Value::String(cid);
    }
    value["recipient_account_id"] = account(&value["recipient_account_id"])?;
    if entry == "CidAgreements" {
        value.as_object_mut().ok_or_else(malformed)?.remove("active_key");
        return Ok(value);
    }
    value["agreement_id"] = account(&value["agreement_id"])?;
    for field in ["authorization_id", "quote_digest", "charged_account_id", "credited_account_id"] {
        value[field] = match value[field]["variant"].as_str() {
            Some("None") => Value::Null,
            Some("Some") => account(&value[field]["fields"])?,
            _ => return Err(malformed()),
        };
    }
    value["period"] = match value["period"]["variant"].as_str() {
        Some("None") => Value::Null,
        Some("Some") => value["period"]["fields"].as_array()
            .and_then(|fields| fields.first()).filter(|period| period.as_str().is_some())
            .cloned().ok_or_else(malformed)?,
        _ => return Err(malformed()),
    };
    Ok(value)
}

async fn prepare_membership(
    engine: &CitizenEngine,
    context: &RuntimeContext,
    block: FinalizedBlockRef,
    prefix: u16,
    chain_id: &str,
    genesis_hash: &str,
    signer: String,
    quote: MembershipQuote,
) -> Result<Response, EngineError> {
    if quote.user.chain_id != chain_id || hex32(&quote.user.genesis_hash)? != hex32(genesis_hash)? {
        return Err(invalid("Citizen App membership quote targets a different chain"));
    }
    let (name, index) = quote.action.runtime_call();
    let call = quote.encode_call(coordinates(context, name, index)?)?;
    let signer = hex32(&signer)?;
    let account = AccountId32::from_bytes(signer);
    let payer = RecipientSubject::Person(quote.user.cid_number.clone());
    let (_, cid) = payer.parts()?;
    let cid_key = encoded(&cid.encode());
    let account_key = encoded(&signer);
    let keys = vec![
        key(context, "System", "Account", vec![account_key.clone()])?,
        key(context, "Identity", "CidByAccountId", vec![account_key])?,
        key(context, "Identity", "AccountIdByCid", vec![cid_key.clone()])?,
        key(context, "Identity", "BackupAccountsByCid", vec![cid_key.clone()])?,
        key(context, "Identity", "CidRegistry", vec![cid_key])?,
    ];
    let rows = engine.storage_batch_at(block.into(), keys).await?;
    let [balance, Some(reverse), Some(main), backups, Some(record)] = rows.as_slice() else {
        return Err(invalid("Citizen App membership signer is not bound to the payer CID"));
    };
    let balance = crate::chain::account::decode_finalized_account_balance(
        &engine.network_identity()?, block, account, balance.as_deref(),
    )?;
    if balance.free_fen() == 0 {
        return Err(invalid("Top up the selected wallet before signing Citizen App membership"));
    }
    let main = <[u8; 32]>::decode_all(&mut main.as_slice()).map_err(|_| invalid("Invalid payer main wallet"))?;
    let bound = main == signer || backups.as_ref().is_some_and(|raw| {
        <[[u8; 32]; 2]>::decode_all(&mut raw.as_slice()).is_ok_and(|wallets|
            wallets[0] != wallets[1] && !wallets.contains(&main) && wallets.contains(&signer))
    });
    let record = storage_value_raw(context, "Identity", "CidRegistry", record.clone())?;
    if !bound || Vec::<u8>::decode_all(&mut reverse.as_slice()).ok().as_deref() != Some(cid)
        || record["status"]["variant"] != "Active" || record["revoked_at"]["variant"] != "None"
    {
        return Err(invalid("Citizen App membership signer is not bound to the payer CID"));
    }
    let main_reverse = key(context, "Identity", "CidByAccountId", vec![encoded(&main)])?;
    if engine.storage_at(block.into(), main_reverse).await?
        .and_then(|raw| Vec::<u8>::decode_all(&mut raw.as_slice()).ok()).as_deref() != Some(cid)
    {
        return Err(invalid("Citizen App membership payer main wallet is not registered"));
    }
    let recipient = hex32(&quote.merchant.recipient_account)?;
    let subject = RecipientSubject::Institution(quote.merchant.recipient_cid);
    if main == recipient || !recipient_registered(engine, context, block, recipient, prefix, Some(&subject)).await? {
        return Err(invalid("Citizen App membership recipient is not a registered institution payment account"));
    }
    Ok(Response::Prepared(engine.prepare_transaction(account, call).await?))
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
    call.extend((payer, recipient).encode());
    call.extend(terms.recipient_subject.encode_scale()?);
    call.extend(amount.encode());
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
    #[ignore = "requires candidate Runtime metadata and isolated Wasm receipt"]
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
        let cid = "CN220-CTZN2-198805200-2026";
        let address = RecipientSubject::Person(cid.into()).address(2027).unwrap();
        let receipt =
            std::env::var_os("CITIZENPAY_TEST_RECEIPT").expect("actual isolated Wasm receipt path");
        let payment = std::fs::read(receipt).unwrap();
        let decoded = storage_value(&context, PALLET, "Payments", payment).unwrap();
        assert_eq!(
            decoded["payer_account_id"],
            format!("0x{}", "51".repeat(32))
        );
        assert_eq!(
            decoded["recipient_account_id"],
            format!("0x{}", hex::encode(address))
        );
        assert_eq!(
            decoded["recipient_subject"],
            json!({"kind":"person","cid":"CN220-CTZN2-198805200-2026"})
        );
        assert_eq!(
            decoded["credited_account_id"],
            decoded["recipient_account_id"]
        );
        assert_eq!(decoded["amount"], "100000");
        assert_eq!(decoded["block_number"], "2");
        assert_eq!(decoded["status"]["variant"], "Paid");
        assert_eq!(decoded["status"]["fields"]["fee"], "100");
        let subject = RecipientSubject::Person(cid.into());
        let position = ([7u8; 32], 1u64).encode();
        let index = "PaymentsByRecipientSubject";
        let indexed_key = key(
            &context,
            PALLET,
            index,
            vec![
                encoded(&subject.encode_scale().unwrap()),
                encoded(&position),
            ],
        )
        .unwrap();
        assert_eq!(
            indexed_key.strip_prefix(subject_history_prefix(&subject, index).unwrap().as_slice()),
            Some(position.as_slice()),
        );
    }

    #[test]
    fn citizenpay_encoding_matches_runtime_and_wallet_golden() {
        let source = include_str!("../../citizenchain/runtime/primitives/tests/fixtures/call.json");
        let fixture: Value = serde_json::from_str(source).unwrap();
        let payer = format!("0x{}", "11".repeat(32));
        let authorization = format!("0x{}", "33".repeat(32));
        let agreement = hex32(&agreement_id(&payer, &authorization).unwrap()).unwrap();
        let actor = || {
            Some(Actor {
                cid: "LN001-NRC0G-944805165-2026".into(),
                role: "RCHAIR".into(),
            })
        };
        let rows = fixture["citizenpay"].as_array().unwrap();
        assert_eq!(rows.len(), 5);
        for row in rows {
            let cid = row["recipient_cid"].as_str().unwrap().to_owned();
            let institution = row["recipient_kind"] == "institution";
            let subject = if institution {
                RecipientSubject::Institution(cid)
            } else {
                RecipientSubject::Person(cid)
            };
            let recipient = subject.address(2027).unwrap();
            assert_eq!(
                format!("0x{}", hex::encode(recipient)),
                row["recipient_account_id"]
            );
            let index = row["call_index"].as_u64().unwrap() as u8;
            let encoded = if index == 2 {
                termination_call(
                    [23, index],
                    agreement,
                    [0x11; 32],
                    recipient,
                    Party::Recipient,
                    actor(),
                )
                .unwrap()
            } else {
                let terms = Terms {
                    payer: payer.clone(),
                    recipient: format!("0x{}", hex::encode(recipient)),
                    recipient_subject: subject,
                    amount: "10000".into(),
                    authorization_id: authorization.clone(),
                    valid_until_ms: 1_800_000_000_000,
                    actor: if index == 1 && institution {
                        actor()
                    } else {
                        None
                    },
                };
                payment_call(
                    [23, index],
                    [0x11; 32],
                    recipient,
                    10_000,
                    (index == 1).then_some(Interval::Yearly),
                    terms,
                )
                .unwrap()
            };
            assert_eq!(
                format!("0x{}", hex::encode(encoded)),
                row["expected_call_data_hex"]
            );
        }
    }
}

#[cfg(test)]
mod membership_tests {
    use super::*;

    #[test]
    #[ignore = "requires candidate Runtime metadata and isolated membership receipts"]
    fn citizenpay_app_candidate_wasm_receipts_decode_at_their_keys() {
        let dir = std::path::PathBuf::from(std::env::var_os("CITIZENPAY_MEMBERSHIP_PROOF_DIR").unwrap());
        let metadata = std::fs::read_to_string(dir.join("metadata.hex")).unwrap();
        let meta = hex::decode(metadata.trim().strip_prefix("0x").unwrap()).unwrap();
        use crate::chain::{RuntimeVersion, VerifiedBlockRef};
        let context = RuntimeContext::try_new(
            VerifiedBlockRef::finalized(Hash32::from_bytes([5; 32]), 2),
            RuntimeVersion::new(13, 12),
            meta,
        ).unwrap();
        assert_eq!(coordinates(&context, "citizen_app_subscribe", 3).unwrap(), [23, 3]);
        let first = membership_value(&context, "CidAuthorizationResults", std::fs::read(dir.join("authorization.scale")).unwrap()).unwrap();
        let renewed = membership_value(&context, "CidPayments", std::fs::read(dir.join("renewal.scale")).unwrap()).unwrap();
        assert_eq!(first["agreement_id"], renewed["agreement_id"]);
        assert_eq!(first["payer_cid"], "CN220-CTZN2-198805200-2026");
        assert_eq!(first["quote_digest"], format!("0x{}", "68".repeat(32)));
        assert_eq!(first["period"], "0");
        assert_eq!(first["charged_account_id"], format!("0x{}", "71".repeat(32)));
        assert_eq!(renewed["period"], "1");
        assert_eq!(renewed["charged_account_id"], format!("0x{}", "72".repeat(32)));
        assert_eq!(renewed["credited_account_id"], first["credited_account_id"]);
        assert_eq!(renewed["status"]["variant"], "Paid");
        assert_eq!(renewed["amount"], "110000");
        assert_eq!(renewed["fee"], "110");
        assert_eq!(renewed["next_period"], "2");
        let cid = first["payer_cid"].as_str().unwrap().as_bytes().encode();
        let authorization = vec![encoded(&cid), encoded(&[0x67; 32])];
        assert!(!key(&context, PALLET, "CidAuthorizationResults", authorization).unwrap().is_empty());
        let period = vec![encoded(&hex32(first["agreement_id"].as_str().unwrap()).unwrap()), encoded(&1u64.encode())];
        assert!(!key(&context, PALLET, "CidPayments", period).unwrap().is_empty());
    }

    #[test]
    fn citizenpay_app_quotes_encode_the_runtime_and_wallet_vectors() {
        let source = include_str!("../../citizenchain/runtime/primitives/tests/fixtures/call.json");
        let fixture: Value = serde_json::from_str(source).unwrap();
        let rows = fixture["citizen_app_membership"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for row in rows {
            let index = row["call_index"].as_u64().unwrap() as u8;
            let (action, previous) = match index {
                3 => ("start", Value::Null),
                4 | 5 => (if index == 4 { "change" } else { "cancel" }, json!({
                    "agreement_id": format!("0x{}", "55".repeat(32)),
                    "terms_revision": 2, "next_period": 3, "next_due": 1_709_247_600_000u64,
                })),
                _ => panic!("Unexpected membership fixture"),
            };
            let quote: MembershipQuote = serde_json::from_value(json!({
                "user": {"cid_number":row["payer_cid"],"chain_id":"fixture","genesis_hash":"fixture"},
                "action": action,
                "merchant": {"recipient_cid":row["recipient_cid"],"recipient_account":row["recipient_account_id"]},
                "authorization_id": format!("0x{}", hex::encode([0x33 + index; 32])),
                "quote_digest": format!("0x{}", "44".repeat(32)),
                "amount_fen": row["amount_fen"], "renewal_fen": row["renewal_fen"],
                "quoted_at": 1_706_659_200_000u64, "expires_at": 1_706_659_500_000u64,
                "quoted_paid_until": 1_711_926_000_000u64, "previous_terms": previous,
            })).unwrap();
            let call = quote.encode_call([23, index]).unwrap();
            assert_eq!(format!("0x{}", hex::encode(call)), row["expected_call_data_hex"]);
        }
    }
}
