//! 以冻结向量核对BIP39密码、硬派生、公钥和CC58结果。 / Check the results of BIP39 password, hard derivative, public key and CC58 with frozen vector.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use crate::error::EngineError;
use crate::wallet::model::{citizen_cc58_address, cc58_address_with_prefix, parse_citizen_cc58_address};
use crate::error::ContractErrorCode;
use crate::wallet::vault::SecretBuffer;
use crate::wallet::model::MAX_WALLET_ACCOUNT_INDEX;
use crate::wallet::input::derive_wallet_accounts;
use crate::wallet::input::generate_mnemonic;
use crate::wallet::input::validate_wallet_password;
use crate::wallet::input::WalletEntropySource;
use crate::wallet::input::WalletWordCount;

use serde_json::Value;

const DERIVATION_GOLDEN: &str = include_str!("derivation.json");
const PASSWORD_GOLDEN: &str = include_str!("password.json");

#[derive(Debug)]
struct FixedEntropy(Vec<u8>);

impl WalletEntropySource for FixedEntropy {
    fn fill(&self, output: &mut [u8]) -> crate::error::ContractResult<()> {
        assert_eq!(output.len(), self.0.len(), "测试熵长度必须精确匹配");
        output.copy_from_slice(&self.0);
        Ok(())
    }
}

#[test]
fn frozen_json_derivation_vectors_match_every_secret_public_key_and_cc58() {
    let golden: Value = serde_json::from_str(DERIVATION_GOLDEN).expect("派生金标必须是有效 JSON");
    assert_eq!(golden["format_version"], 1);
    assert_eq!(golden["chain_id"], "test-chain");
    assert_eq!(golden["algorithm"], "sr25519");
    assert_eq!(golden["signing_context"], "substrate");
    assert_eq!(golden["cc58_prefix"], 42);

    let mnemonic = SecretBuffer::try_new(
        golden["mnemonic"]
            .as_str()
            .expect("金标 mnemonic")
            .as_bytes()
            .to_vec(),
    )
    .expect("金标助记词非空");

    for case in golden["cases"].as_array().expect("金标 cases") {
        let password = case["password"].as_str().expect("金标 password");
        let expected = case["accounts"].as_array().expect("金标 accounts");
        let indices: Vec<u32> = expected
            .iter()
            .map(|account| {
                u32::try_from(account["index"].as_u64().expect("金标 index"))
                    .expect("金标 index 位于 u32")
            })
            .collect();
        let derived =
            derive_wallet_accounts(&mnemonic, password, &indices).expect("冻结向量必须可派生");

        assert_eq!(derived.len(), expected.len());
        for (actual, expected) in derived.into_iter().zip(expected) {
            let expected_public =
                decode_fixed_hex::<32>(expected["account_id"].as_str().expect("金标 account_id"));
            let expected_secret = decode_fixed_hex::<32>(
                expected["child_mini_secret"]
                    .as_str()
                    .expect("金标 child_mini_secret"),
            );
            assert_eq!(actual.index(), expected["index"].as_u64().unwrap() as u32);
            assert_eq!(actual.public_key().as_bytes(), &expected_public);
            if let Some(cc58) = expected.get("cc58").and_then(Value::as_str) {
                assert_eq!(
                    cc58_address_with_prefix(crate::chain::AccountId32::from_bytes(expected_public), golden["cc58_prefix"].as_u64().unwrap() as u16),
                    cc58
                );
            }
            let account = crate::chain::AccountId32::from_bytes(expected_public);
            assert_eq!(parse_citizen_cc58_address(&citizen_cc58_address(account,crate::chain::assets::network("CN").unwrap().config.cc58_prefix()), crate::chain::assets::network("CN").unwrap().config.cc58_prefix()).unwrap(), account);
            let secret = actual.into_secret();
            secret.with_secret(|bytes| assert_eq!(bytes, expected_secret));
        }
    }
}

#[test]
fn frozen_json_password_contract_matches_acceptance_and_nfkd() {
    let golden: Value =
        serde_json::from_str(PASSWORD_GOLDEN).expect("password 金标必须是有效 JSON");
    assert_eq!(golden["format_version"], 1);
    assert_eq!(golden["normalization"], "NFKD");
    assert_eq!(golden["minimum_graphemes"], 6);
    assert_eq!(golden["maximum_graphemes"], 30);

    for accepted in golden["accepted"].as_array().expect("accepted 数组") {
        let raw = accepted["raw"].as_str().expect("accepted.raw");
        let normalized = accepted["normalized"]
            .as_str()
            .expect("accepted.normalized");
        assert_eq!(
            validate_wallet_password(raw)
                .unwrap_or_else(|error| panic!("应接受 password {raw:?}: {error}"))
                .as_str(),
            normalized
        );
    }
    for rejected in golden["rejected"].as_array().expect("rejected 数组") {
        let raw = rejected.as_str().expect("rejected 字符串");
        assert_contract_code(
            validate_wallet_password(raw).expect_err("冻结拒绝向量不得被接受"),
            ContractErrorCode::InvalidArgument,
        );
    }
}

#[test]
fn mnemonic_generation_and_index_validation_keep_the_public_boundary_narrow() {
    let twelve = generate_mnemonic(&FixedEntropy(vec![0; 16]), WalletWordCount::Words12)
        .expect("16 字节熵应生成 12 词");
    twelve.with_secret(|bytes| {
        assert_eq!(
            std::str::from_utf8(bytes)
                .unwrap()
                .split_whitespace()
                .count(),
            12
        )
    });

    let eighteen = generate_mnemonic(&FixedEntropy(vec![0; 24]), WalletWordCount::Words18)
        .expect("24 字节熵应生成 18 词");
    eighteen.with_secret(|bytes| {
        assert_eq!(
            std::str::from_utf8(bytes)
                .unwrap()
                .split_whitespace()
                .count(),
            18
        )
    });
    let eighteen_accounts =
        derive_wallet_accounts(&eighteen, "", &[0, 1, 1989, 1990, MAX_WALLET_ACCOUNT_INDEX])
            .expect("18 词必须支持恢复和派生");
    assert_eq!(eighteen_accounts.len(), 5);
    let protected =
        derive_wallet_accounts(&eighteen, "abcdef", &[0]).expect("18 词支持非空派生密码");
    assert_ne!(eighteen_accounts[0].public_key(), protected[0].public_key());

    let twenty_four = generate_mnemonic(&FixedEntropy(vec![0; 32]), WalletWordCount::Words24)
        .expect("32 字节熵应生成 24 词");
    twenty_four.with_secret(|bytes| {
        assert_eq!(
            std::str::from_utf8(bytes)
                .unwrap()
                .split_whitespace()
                .count(),
            24
        )
    });

    assert_contract_code(
        derive_wallet_accounts(&twelve, "", &[]).expect_err("空 index 列表必须拒绝"),
        ContractErrorCode::InvalidArgument,
    );
    assert_contract_code(
        derive_wallet_accounts(&twelve, "", &[1, 1]).expect_err("重复 index 必须拒绝"),
        ContractErrorCode::InvalidArgument,
    );
    assert_contract_code(
        derive_wallet_accounts(&twelve, "", &[MAX_WALLET_ACCOUNT_INDEX + 1])
            .expect_err("越界 index 必须拒绝"),
        ContractErrorCode::InvalidArgument,
    );
}

fn assert_contract_code(error: EngineError, expected: ContractErrorCode) {
    match error {
        EngineError::Contract(contract) => assert_eq!(contract.code(), expected),
        other => panic!("期望 typed contract error，实际为 {other:?}"),
    }
}

fn decode_fixed_hex<const N: usize>(encoded: &str) -> [u8; N] {
    let encoded = encoded.strip_prefix("0x").unwrap_or(encoded);
    assert_eq!(encoded.len(), N * 2, "hex 固定长度不匹配");
    let mut output = [0_u8; N];
    for (index, byte) in output.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&encoded[index * 2..index * 2 + 2], 16)
            .expect("金标必须是小写或大写十六进制");
    }
    output
}
