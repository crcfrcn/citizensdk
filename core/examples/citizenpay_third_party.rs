//! 独立第三方云备份商户的宿主侧接入示例。
//! 调用者提供已经启动的付款 SDK 及连接独立节点的只读 SDK。

use citizensdk::{
    citizenpay::{agreement_id, Action, Interval, Request, Response, Terms},
    engine::{CitizenEngine, TransactionExecutionStart},
    error::{ContractErrorCode, EngineError},
};
use serde_json::Value;

pub async fn subscribe(
    payer_sdk: &CitizenEngine,
    genesis_hash: String,
    wallet: String,
    terms: Terms,
) -> Result<(String, TransactionExecutionStart), EngineError> {
    let id = agreement_id(&terms.payer, &terms.authorization_id)?;
    let request = Request {
        genesis_hash,
        action: Action::StartRecurring {
            signer: wallet,
            terms,
            interval: Interval::Monthly,
        },
    };
    let Response::Prepared(prepared) = payer_sdk.citizenpay(request).await? else {
        return Err(EngineError::contract(
            ContractErrorCode::Integrity,
            "Missing preparation",
        ));
    };
    let execution = payer_sdk
        .execute_prepared_transaction(prepared.preparation_id())
        .await?;
    Ok((id, execution))
}

pub async fn verify_payment(
    observer_sdk: &CitizenEngine,
    genesis_hash: String,
    agreement_id: String,
    period: u64,
    expected_payer: &str,
    expected_recipient: &str,
    expected_amount: &str,
) -> Result<Value, EngineError> {
    let request = Request {
        genesis_hash,
        action: Action::Payment {
            agreement_id,
            period,
        },
    };
    let Response::Finalized(result) = observer_sdk.citizenpay(request).await? else {
        return Err(EngineError::contract(
            ContractErrorCode::Integrity,
            "Missing finalized receipt",
        ));
    };
    let payment = &result["value"];
    if payment["status"]["variant"] != "Paid"
        || payment["payer_account_id"] != expected_payer
        || payment["recipient_account_id"] != expected_recipient
        || payment["amount"].as_str() != Some(expected_amount)
    {
        return Err(EngineError::contract(
            ContractErrorCode::Conflict,
            "Finalized payment facts do not match",
        ));
    }
    Ok(result)
}

fn main() {
    println!("Provide a payer SDK and an independently connected observer SDK to subscribe and verify_payment.");
}
