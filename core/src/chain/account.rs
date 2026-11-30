//! 通过验证型链客户端读取余额、准确best的nonce及链上费用策略。 / Read the balance, accurate best nonce and on-chain cost strategy through the verification chain client.

use std::collections::BTreeMap;

use crate::chain::AccountId32;
use crate::chain::AccountNonce;
use crate::chain::AccountNonceSource;
use crate::chain::BlockFinality;
use crate::chain::ChainIdentity;
use crate::error::ContractErrorCode;
use crate::chain::FinalizedAccountBalance;
use crate::chain::FinalizedBlockRef;
use crate::chain::OnchainFeePolicy;
use crate::chain::RuntimeContext;
use crate::chain::VerifiedBlockRef;
use crate::chain::VerifiedChainClient;
use subxt_core::constants;
use subxt_core::dynamic::Value;
use subxt_core::ext::scale_value::Composite;
use subxt_core::ext::scale_value::ValueDef;
use subxt_core::storage;
use subxt_core::Metadata;

use crate::error::EngineError;
use crate::chain::codec::decode_metadata_strict;

/// 一份绑定准确 best 块的链上费用事实。 / An on-chain cost fact that binds the accurate best block.
///
/// `policy` 保存 Runtime 的 `OnchainFeeRate` 与 `OnchainMinFee`； / `policy` saves Runtime's `OnchainFeeRate` and `OnchainMinFee`;
/// ED 和共享 FLAT_FEE 取自同一份 Runtime metadata，金额单位均为分。 / ED and shared FLAT_FEE are taken from the same Runtime metadata, and the amount is in points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BestFeeSnapshot {
    policy: OnchainFeePolicy,
    existential_deposit_fen: u128,
    flat_fee: u128,
}

impl BestFeeSnapshot {
    pub const fn policy(self) -> OnchainFeePolicy {
        self.policy
    }

    pub const fn block(self) -> VerifiedBlockRef {
        self.policy.block()
    }

    pub const fn existential_deposit_fen(self) -> u128 {
        self.existential_deposit_fen
    }

    #[allow(non_snake_case)]
    pub const fn FLAT_FEE(self) -> u128 {
        self.flat_fee
    }

    pub fn estimate_fee_fen(self, amount_fen: u128) -> Result<u128, EngineError> {
        self.policy.estimate(amount_fen).map_err(EngineError::from)
    }

    pub fn minimum_self_pay_fen(self) -> Result<u128, EngineError> {
        self.policy
            .minimum_self_pay(self.existential_deposit_fen)
            .map_err(EngineError::from)
    }
}

/// Engine 内部的账户公开状态服务。 / Account disclosure status service inside Engine.
///
/// provider 均由宿主组合注入；本服务不会保存 RPC method 名称，也不会把 best 当成 / The provider is injected by the host combination; this service will not save the RPC method name, nor will it regard best as
/// finalized。`nonce_source` 可以缺席，使只读宿主仍可读取余额和费用，但 nonce 请求会以 / Finalized. `nonce_source` can be absent so that the read-only host can still read the balance and fee, but the nonce request will
/// `Unsupported` 明确失败。 / `Unsupported` clearly failed.
pub struct AccountStateService<'a> {
    identity: ChainIdentity,
    chain_client: &'a dyn VerifiedChainClient,
    nonce_source: Option<&'a dyn AccountNonceSource>,
}

impl<'a> AccountStateService<'a> {
    pub const fn new(
        identity: ChainIdentity,
        chain_client: &'a dyn VerifiedChainClient,
        nonce_source: Option<&'a dyn AccountNonceSource>,
    ) -> Self {
        Self {
            identity,
            chain_client,
            nonce_source,
        }
    }

    /// 读取一个账户在准确 finalized 块上的 free、reserved 与 total。 / Read the free, reserved and total of an account on the exact finalized block.
    pub async fn finalized_account_balance(
        &self,
        account_id: AccountId32,
    ) -> Result<FinalizedAccountBalance, EngineError> {
        self.finalized_account_balances(vec![account_id])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| {
                EngineError::contract(ContractErrorCode::Integrity, "单账户批量余额缺失")
            })
    }

    /// 一次 batch 读取多个 finalized `System.Account`，返回顺序和重复项与输入完全一致。 / A batch reads multiple finalized `System.Account`, and the return order and duplicates are exactly the same as the input.
    ///
    /// 相同 AccountId 只生成一个 storage key 并只向 provider 请求一次；空输入不会触发 / The same AccountId only generates one storage key and only requests the provider once; empty input will not be triggered.
    /// 任何链访问。单次最多接受 1990 项，限制在去重前执行，避免大量重复项绕过 / Any chain access. Up to 1990 items can be accepted at a time, limited to execution before deduplication, and avoid a large number of duplicate items bypassing.
    /// 输入/输出内存上限；直接使用 Rust 服务也执行与跨端绑定相同的边界。 / Input/output memory limit; direct use of Rust service also executes the same boundary as cross-end binding.
    pub async fn finalized_account_balances(
        &self,
        account_ids: Vec<AccountId32>,
    ) -> Result<Vec<FinalizedAccountBalance>, EngineError> {
        if account_ids.len() > 1990 {
            return Err(EngineError::contract(
                ContractErrorCode::InvalidArgument,
                "finalized account balance batch 最多接受 1990 项",
            ));
        }
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }

        let identity = verified_identity_for(self.chain_client, &self.identity).await?;
        let block = self
            .chain_client
            .get_finalized_head()
            .await
            .map_err(EngineError::from)?;
        let context = verified_runtime_context(self.chain_client, block.into()).await?;
        let metadata = decode_metadata_strict(context.metadata())?;

        let mut unique_accounts = Vec::new();
        let mut unique_indices = BTreeMap::new();
        for account_id in &account_ids {
            if !unique_indices.contains_key(account_id) {
                unique_indices.insert(*account_id, unique_accounts.len());
                unique_accounts.push(*account_id);
            }
        }
        let keys = unique_accounts
            .iter()
            .copied()
            .map(|account_id| system_account_storage_key(&metadata, account_id))
            .collect::<Result<Vec<_>, _>>()?;
        let mut values = Vec::with_capacity(keys.len());
        for chunk in keys.chunks(crate::chain::MAX_STORAGE_BATCH_KEYS) {
            let chunk_values = self
                .chain_client
                .get_finalized_storage_batch_at(block, chunk.to_vec())
                .await
                .map_err(EngineError::from)?;
            if chunk_values.len() != chunk.len() {
                return Err(EngineError::contract(
                    ContractErrorCode::Integrity,
                    "finalized System.Account chunk 数量不一致",
                ));
            }
            values.extend(chunk_values);
        }
        if values.len() != unique_accounts.len() {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "finalized System.Account batch 返回数量与请求不一致",
            ));
        }

        let mut unique_balances = Vec::with_capacity(unique_accounts.len());
        for (account_id, raw) in unique_accounts.into_iter().zip(values) {
            unique_balances.push(decode_finalized_account_balance(
                &identity,
                block,
                account_id,
                raw.as_deref(),
            )?);
        }
        account_ids
            .into_iter()
            .map(|account_id| {
                let index = unique_indices.get(&account_id).copied().ok_or_else(|| {
                    EngineError::contract(ContractErrorCode::Internal, "账户 batch 去重索引丢失")
                })?;
                unique_balances.get(index).copied().ok_or_else(|| {
                    EngineError::contract(ContractErrorCode::Internal, "账户 batch 结果索引越界")
                })
            })
            .collect()
    }

    /// 取得同一次 Runtime 调用产生、并绑定准确 best 块的账户 nonce。 / Get the account nonce generated by the same Runtime call and bind the exact best block.
    pub async fn account_next_index(
        &self,
        account_id: AccountId32,
    ) -> Result<AccountNonce, EngineError> {
        let _identity = verified_identity_for(self.chain_client, &self.identity).await?;
        let best = self
            .chain_client
            .get_best_head()
            .await
            .map_err(EngineError::from)?;
        let source = self.nonce_source.ok_or_else(|| {
            EngineError::contract(
                ContractErrorCode::Unsupported,
                "宿主未注入准确 best Runtime AccountNonceSource",
            )
        })?;
        let nonce = source
            .account_next_index(account_id, best)
            .await
            .map_err(EngineError::from)?;
        if nonce.account_id() != account_id || nonce.best_block() != best {
            return Err(EngineError::contract(
                ContractErrorCode::Integrity,
                "AccountNonceSource 返回了不同账户或不同 best 块的 nonce",
            ));
        }
        Ok(nonce)
    }

    /// 从同一准确 best 块 metadata 解码费率、最低费与存在性存款。 / Decode the rate, minimum fee and existential deposit from the same accurate best block metadata.
    pub async fn best_fee_snapshot(&self) -> Result<BestFeeSnapshot, EngineError> {
        let identity = verified_identity_for(self.chain_client, &self.identity).await?;
        let best = self
            .chain_client
            .get_best_head()
            .await
            .map_err(EngineError::from)?;
        let context = verified_runtime_context(self.chain_client, best).await?;
        decode_best_fee_snapshot(&identity, &context)
    }
}

pub(crate) async fn verified_identity(chain_client:&dyn VerifiedChainClient)->Result<ChainIdentity,EngineError> {
    let identity=chain_client.identity().await?;
    crate::chain::assets::registered_identity(&identity)?;
    Ok(identity)
}

/// 获取并核对实例所属链身份。 / Obtain and check the current distribution package chain identity of SDK.
pub(crate) async fn verified_identity_for(
    chain_client: &dyn VerifiedChainClient,
    expected: &ChainIdentity,
) -> Result<ChainIdentity, EngineError> {
    let identity = chain_client.identity().await.map_err(EngineError::from)?;
    if &identity != expected {
        return Err(EngineError::contract(
            ContractErrorCode::Integrity,
            "provider 链身份与 CitizenSDK 发行包链资料不一致",
        ));
    }
    Ok(identity)
}

/// 获取并核对一个准确块的 runtime version + metadata 原子上下文。 / Get and check the runtime version + metadata atomic context of an accurate block.
pub(crate) async fn verified_runtime_context(
    chain_client: &dyn VerifiedChainClient,
    block: VerifiedBlockRef,
) -> Result<RuntimeContext, EngineError> {
    let context = chain_client
        .get_runtime_context_at(block)
        .await
        .map_err(EngineError::from)?;
    if context.block() != block {
        return Err(EngineError::BlockContextMismatch(
            "runtime context 与请求的准确块不一致".to_owned(),
        ));
    }
    Ok(context)
}

/// 按准确 metadata 生成 `System.Account` 的 `Blake2_128Concat(AccountId32)` storage key。 / Generate the `Blake2_128Concat(AccountId32)` storage key of `System.Account` according to accurate metadata.
///
/// pallet/entry 前缀、map hasher 和 key 类型全部由 metadata 验证，避免在 Runtime 改变时 / The pallet/entry prefix, map hasher and key types are all verified by metadata to avoid changing Runtime.
/// 继续静默使用一份本地猜测。 / Continue to use a local guess silently.
pub fn system_account_storage_key(
    metadata: &Metadata,
    account_id: AccountId32,
) -> Result<Vec<u8>, EngineError> {
    let address = storage::address::dynamic(
        "System",
        "Account",
        vec![Value::from_bytes(account_id.as_bytes())],
    );
    storage::get_address_bytes(&address, metadata)
        .map_err(|error| EngineError::InvalidMetadata(error.to_string()))
}

/// 解码现有 Runtime `AccountInfo` 布局：16B 计数头、free u128、reserved u128。 / Decode the existing Runtime `AccountInfo` layout: 16B count header, free u128, reserved u128.
///
/// 与已验证 Dart 行为保持一致：账户不存在或字节短于 reserved 末尾时统一是零余额； / Consistent with the verified Dart behavior: when the account does not exist or the byte is shorter than the end of reserved, the balance is uniformly zero;
/// 长数据只读取当前稳定字段，不凭尾部字节猜测新含义。 / Long data only reads the current stable field and does not guess the new meaning by the tail byte.
pub fn decode_finalized_account_balance(
    identity: &ChainIdentity,
    block: FinalizedBlockRef,
    account_id: AccountId32,
    raw: Option<&[u8]>,
) -> Result<FinalizedAccountBalance, EngineError> {
    let (free_fen, reserved_fen) = match raw {
        Some(bytes) if bytes.len() >= 48 => (read_u128_le(bytes, 16), read_u128_le(bytes, 32)),
        Some(_) | None => (0, 0),
    };
    FinalizedAccountBalance::try_new(identity, block, account_id, free_fen, reserved_fen)
        .map_err(EngineError::from)
}

/// 解码准确 best Runtime 中的资金常量，不使用本地默认值。 / Decode the money constant in the accurate best Runtime and do not use the local default value.
pub fn decode_best_fee_snapshot(
    identity: &ChainIdentity,
    context: &RuntimeContext,
) -> Result<BestFeeSnapshot, EngineError> {
    if context.block().finality() != BlockFinality::Best {
        return Err(EngineError::contract(
            ContractErrorCode::InvalidArgument,
            "链上交易费策略必须绑定准确 best 块",
        ));
    }
    let metadata = decode_metadata_strict(context.metadata())?;
    let fee_rate = decode_integer_constant(&metadata, "Onchain", "OnchainFeeRate")?;
    let fee_rate = u32::try_from(fee_rate).map_err(|_| {
        EngineError::contract(ContractErrorCode::Decode, "Onchain.OnchainFeeRate 超出 u32")
    })?;
    let minimum_fee_fen = decode_integer_constant(&metadata, "Onchain", "OnchainMinFee")?;
    let existential_deposit_fen =
        decode_integer_constant(&metadata, "Balances", "ExistentialDeposit")?;
    let flat_fee = decode_integer_constant(&metadata, "Onchain", "FLAT_FEE")?;
    let policy = OnchainFeePolicy::try_new(identity, context.block(), fee_rate, minimum_fee_fen)
        .map_err(EngineError::from)?;
    Ok(BestFeeSnapshot {
        policy,
        existential_deposit_fen,
        flat_fee,
    })
}

pub(crate) fn decode_integer_constant(
    metadata: &Metadata,
    pallet: &str,
    name: &str,
) -> Result<u128, EngineError> {
    let address = constants::address::dynamic(pallet, name);
    let thunk = constants::get(&address, metadata)
        .map_err(|error| EngineError::InvalidMetadata(error.to_string()))?;
    let value = thunk
        .to_value()
        .map_err(|error| EngineError::InvalidMetadata(error.to_string()))?;
    transparent_u128(&value).ok_or_else(|| {
        EngineError::contract(
            ContractErrorCode::Decode,
            format!("链上常量 {pallet}.{name} 不是无符号整数"),
        )
    })
}

/// `Perbill` 等 Runtime newtype 在 metadata 中是单字段透明 composite；只逐层剥离 / Runtime newtype such as `Perbill` is a single-field transparent composite in metadata; only peeled layer by layer
/// 单字段包装，绝不从多字段结构中猜一个整数。 / Single-field packaging, never guess an integer from the multi-field structure.
fn transparent_u128(value: &subxt_core::ext::scale_value::Value<u32>) -> Option<u128> {
    if let Some(value) = value.as_u128() {
        return Some(value);
    }
    match &value.value {
        ValueDef::Composite(Composite::Named(fields)) if fields.len() == 1 => {
            transparent_u128(&fields[0].1)
        }
        ValueDef::Composite(Composite::Unnamed(fields)) if fields.len() == 1 => {
            transparent_u128(&fields[0])
        }
        ValueDef::BitSequence(_)
        | ValueDef::Composite(_)
        | ValueDef::Primitive(_)
        | ValueDef::Variant(_) => None,
    }
}

fn read_u128_le(bytes: &[u8], offset: usize) -> u128 {
    let mut raw = [0_u8; 16];
    raw.copy_from_slice(&bytes[offset..offset + 16]);
    u128::from_le_bytes(raw)
}
