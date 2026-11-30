//! 定义钱包公开状态及其校验、地址编解码和状态变换。 / Define the public status of the wallet and its verification, address codec and state transformation.

#![forbid(unsafe_code)]

// 不含助记词、母种子、mini-secret 或私钥的钱包公开状态模型。 / The wallet public status model does not include mnemonic phrase, parent seed, mini-secret or private key.

use std::collections::BTreeSet;
use std::collections::HashSet;

use blake2::Blake2b512;
use blake2::Digest;

use crate::chain::AccountId32;
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::error::ContractResult;
use crate::wallet::vault::SecretRef;
use crate::wallet::vault::VaultGeneration;

/// 与当前已验证热钱包一致的最大硬派生账户 index。 / The largest hard derivative account index consistent with the currently verified hot wallet.
pub const MAX_WALLET_ACCOUNT_INDEX: u32 = 19_890_604;
/// 含创建锚点0的热账户结构边界；只按实际账户数分配，不预生成整个序号范围。 / Including the hot account structure boundary of creating anchor point 0; only distributed according to the actual number of accounts, and the entire serial number range is not pre-generated.
pub const MAX_WALLET_ACCOUNTS: usize = MAX_WALLET_ACCOUNT_INDEX as usize + 1;
/// 当前已验证公民链热钱包只有一只无根钱包，固定使用 wallet index 0。 / At present, it has been verified that there is only one rootless wallet in the CitizenChain hot wallet, and the wallet index 0 is fixed.
pub const CITIZEN_WALLET_INDEX: u32 = 0;
/// CitizenChain Runtime 使用的 CC58 前缀，经公开 ABI 交付给调用方。 / The CC58 prefix used by CitizenChain Runtime is delivered to the caller by public ABI.
/// 本机钱包及账户名称最多包含 10 个 Unicode scalar，与现有 Dart `runes.length` 一致。 / The local wallet and account name contain up to 10 Unicode scalars, which is consistent with the existing Dart `runes.length`.
pub const MAX_WALLET_ACCOUNT_NAME_SCALARS: usize = 10;
/// 冷账户是独立导入的公开身份；容量独立约束宿主持久化分配，wallet index 不受热派生序号上限限制。 / The cold account is an independently imported public identity; the capacity is independently constrained by the persistent allocation of the host, and the wallet index is not limited by the upper limit of the hot derived serial number.
pub const MAX_COLD_WALLET_ACCOUNTS: usize = 1990;
/// `0` 永久保留给唯一热钱包；冷账户使用单调且不复用的本机 wallet index。 / `0` is permanently reserved for the only hot wallet; the cold account uses the monotonous and non-reused local wallet index.
pub const FIRST_COLD_WALLET_INDEX: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalletOrigin {
    Created,
    Imported,
}

/// 一个账户由本机秘密直接签名，或由独立公民钱包通过二维码完成离线签名。 / An account is signed directly by local secret, or offline signature by independent CitizenWallet through QR code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalletSignMode {
    Hot,
    Cold,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletAccount {
    index: u32,
    account_id: AccountId32,
    secret_ref: SecretRef,
    cc58_address: String,
    name: String,
    created_at_millis: u64,
}

impl WalletAccount {
    pub fn try_new(
        index: u32,
        account_id: AccountId32,
        secret_ref: SecretRef,
        cc58_address: impl Into<String>,
        name: impl Into<String>,
        created_at_millis: u64,
    ) -> ContractResult<Self> {
        let cc58_address = cc58_address.into();
        let name = normalize_wallet_account_name(name.into())?;
        if secret_ref.account_id() != account_id || !canonical_cc58(&cc58_address,account_id)
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "钱包账户、秘密引用和 CC58 展示地址不一致",
            ));
        }
        Ok(Self {
            index,
            account_id,
            secret_ref,
            cc58_address,
            name,
            created_at_millis,
        })
    }

    pub const fn index(&self) -> u32 {
        self.index
    }

    pub const fn account_id(&self) -> AccountId32 {
        self.account_id
    }

    pub const fn secret_ref(&self) -> SecretRef {
        self.secret_ref
    }

    pub fn cc58_address(&self) -> &str {
        &self.cc58_address
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn created_at_millis(&self) -> u64 {
        self.created_at_millis
    }

    /// 重建只改变本机展示名称的账户事实；账户、秘密引用和创建时间保持逐字节不变。 / Rebuilding only changes the account facts of the local display name; the account, secret reference and creation time remain unchanged by byte.
    pub fn try_with_name(&self, name: impl Into<String>) -> ContractResult<Self> {
        Self::try_new(
            self.index,
            self.account_id,
            self.secret_ref,
            self.cc58_address.clone(),
            name,
            self.created_at_millis,
        )
    }
}

/// 仅公钥冷账户。它没有派生账户、`SecretRef`、generation 或任何设备秘密生命周期。 / Only public key cold account. It does not have a derived account, `SecretRef`, generation or any device secret lifecycle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColdWalletAccount {
    wallet_index: u32,
    account_id: AccountId32,
    cc58_address: String,
    name: String,
    created_at_millis: u64,
}

impl ColdWalletAccount {
    pub fn try_new(
        wallet_index: u32,
        account_id: AccountId32,
        cc58_address: impl Into<String>,
        name: impl Into<String>,
        created_at_millis: u64,
    ) -> ContractResult<Self> {
        let cc58_address = cc58_address.into();
        if wallet_index < FIRST_COLD_WALLET_INDEX
            || !canonical_cc58(&cc58_address,account_id)
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "冷账户必须使用非零 wallet index 且 AccountId 与规范 CC58 地址一致",
            ));
        }
        Ok(Self {
            wallet_index,
            account_id,
            cc58_address,
            name: normalize_wallet_account_name(name.into())?,
            created_at_millis,
        })
    }

    pub const fn wallet_index(&self) -> u32 {
        self.wallet_index
    }

    pub const fn account_id(&self) -> AccountId32 {
        self.account_id
    }

    pub fn cc58_address(&self) -> &str {
        &self.cc58_address
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn created_at_millis(&self) -> u64 {
        self.created_at_millis
    }

    pub fn try_with_name(&self, name: impl Into<String>) -> ContractResult<Self> {
        Self::try_new(
            self.wallet_index,
            self.account_id,
            self.cc58_address.clone(),
            name,
            self.created_at_millis,
        )
    }
}

/// 由 AccountId32 生成唯一规范的 CitizenChain CC58 展示地址。 / The unique and standardized CitizenChain CC58 display address is generated by AccountId32.
pub fn citizen_cc58_address(account_id: AccountId32, prefix:u16) -> String {
    cc58_address_with_prefix(account_id, prefix)
}

pub(crate) fn cc58_address_with_prefix(account_id: AccountId32, prefix: u16) -> String {
    let mut payload = Vec::with_capacity(36);
    payload.extend_from_slice(&cc58_prefix_bytes(prefix));
    payload.extend_from_slice(account_id.as_bytes());

    let mut hasher = Blake2b512::new();
    hasher.update(&[0x53, 0x53, 0x35, 0x38, 0x50, 0x52, 0x45]);
    hasher.update(&payload);
    let checksum = hasher.finalize();
    payload.extend_from_slice(&checksum[..2]);
    bs58::encode(payload).into_string()
}

/// 严格解析 CitizenChain AccountId32 地址，并拒绝其它网络、坏校验和及非规范 Base58。 / Strictly parse the CitizenChain AccountId32 address, and reject other networks, bad checksums and non-standard Base58.
pub fn parse_citizen_cc58_address(address: &str, prefix:u16) -> ContractResult<AccountId32> {
    parse_cc58_with_prefix(address, prefix)
}

fn parse_cc58_with_prefix(address: &str, prefix: u16) -> ContractResult<AccountId32> {
    // 单字节与双字节前缀共用相同的AccountId32及校验和合同。 / Single-byte and double-byte prefixes share the same AccountId32 and checksum contract.
    if address.is_empty() || address.len() > 64 {
        return Err(invalid_cc58());
    }
    let decoded = bs58::decode(address)
        .into_vec()
        .map_err(|_| invalid_cc58())?;
    let prefix_len = cc58_prefix_bytes(prefix).len();
    if decoded.len() != prefix_len + 34 {
        return Err(invalid_cc58());
    }
    let mut account_id = [0_u8; 32];
    account_id.copy_from_slice(&decoded[prefix_len..prefix_len + 32]);
    let account_id = AccountId32::from_bytes(account_id);
    // 同一编码器复核网络前缀、校验和及 Base58 表达。 / The same encoder reviews the network prefix, checksum and Base58 expression.
    if cc58_address_with_prefix(account_id, prefix) != address {
        return Err(invalid_cc58());
    }
    Ok(account_id)
}

pub(crate) fn cc58_network(address:&str)->ContractResult<(AccountId32,u16)> {
    let data=bs58::decode(address).into_vec().map_err(|_|invalid_cc58())?;
    let first=*data.first().ok_or_else(invalid_cc58)?;
    let prefix=if first<64 {u16::from(first)} else if first<128 && data.len()>1 {
        ((u16::from(first)&63)<<2) | (u16::from(data[1])>>6) | ((u16::from(data[1])&63)<<8)
    } else {return Err(invalid_cc58());};
    Ok((parse_cc58_with_prefix(address,prefix)?,prefix))
}
fn parse_registered_cc58(address:&str)->ContractResult<AccountId32> {
    let (id,prefix)=cc58_network(address)?;
    if !crate::chain::assets::registered_prefix(prefix) {return Err(invalid_cc58());}
    Ok(id)
}
fn canonical_cc58(address:&str,id:AccountId32)->bool {parse_registered_cc58(address).is_ok_and(|actual|actual==id)}

fn cc58_prefix_bytes(prefix: u16) -> Vec<u8> {
    if prefix < 64 {
        return vec![prefix as u8];
    }
    vec![
        ((prefix & 0b0000_0000_1111_1100) as u8) >> 2 | 0b0100_0000,
        ((prefix >> 8) as u8) | ((prefix & 0b11) as u8) << 6,
    ]
}

fn invalid_cc58() -> ContractError {
    ContractError::new(
        ContractErrorCode::InvalidArgument,
        "必须提供校验和正确的规范 CitizenChain CC58 地址",
    )
}

fn normalize_wallet_account_name(name: String) -> ContractResult<String> {
    let normalized = name.trim();
    if normalized.is_empty()
        || normalized.chars().count() > MAX_WALLET_ACCOUNT_NAME_SCALARS
        || normalized.chars().any(|character| {
            character <= '\u{001f}' || ('\u{007f}'..='\u{009f}').contains(&character)
        })
    {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            format!("账户名称修剪后必须包含 1..{MAX_WALLET_ACCOUNT_NAME_SCALARS} 个 Unicode scalar 且不得含控制字符"),
        ));
    }
    Ok(normalized.to_owned())
}

/// 单只无根热钱包的公开资料。 / The public information of a single rootless hot wallet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletProfile {
    wallet_index: u32,
    wallet_name: String,
    generation: VaultGeneration,
    master_account_id: AccountId32,
    origin: WalletOrigin,
    created_at_millis: u64,
    active_account_id: AccountId32,
    accounts: Vec<WalletAccount>,
}

impl WalletProfile {
    #[allow(clippy::too_many_arguments)]
    pub fn try_new(
        wallet_index: u32,
        generation: VaultGeneration,
        master_account_id: AccountId32,
        origin: WalletOrigin,
        created_at_millis: u64,
        active_account_id: AccountId32,
        accounts: Vec<WalletAccount>,
    ) -> ContractResult<Self> {
        if wallet_index != CITIZEN_WALLET_INDEX || accounts.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "公民链热钱包必须使用 wallet index 0 且至少包含一个账户",
            ));
        }
        let mut indices = std::collections::BTreeMap::new();
        for account in &accounts {
            *indices.entry(account.index()).or_insert(0_usize) += 1;
        }
        let account_ids: BTreeSet<_> = accounts.iter().map(WalletAccount::account_id).collect();
        if indices.values().any(|count| *count > 2) || account_ids.len() != accounts.len() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "钱包 AccountId 必须唯一，每个序号最多包含经典、量子两个账户",
            ));
        }
        let account_zero_matches_master = accounts
            .iter()
            .any(|account| account.index() == 0 && account.account_id() == master_account_id);
        if !account_zero_matches_master
            || accounts
                .iter()
                .any(|account| account.index() > MAX_WALLET_ACCOUNT_INDEX)
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "账户0必须是 masterAccountId，且账户 index 不得超过 19890604",
            ));
        }
        if !account_ids.contains(&active_account_id)
            || accounts.iter().any(|account| {
                account.secret_ref().wallet_index() != wallet_index
                    || account.secret_ref().generation() != generation
            })
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "active account 或秘密引用不属于当前钱包生命周期",
            ));
        }
        let secret_owners: HashSet<_> = accounts
            .iter()
            .map(|account| account.secret_ref().owner())
            .collect();
        if secret_owners.len() != accounts.len()
            || accounts
                .iter()
                .any(|account| account.secret_ref().owner().as_bytes() == generation.as_bytes())
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "账户秘密 owner 必须唯一且不得复用钱包 generation",
            ));
        }
        Ok(Self {
            wallet_index,
            wallet_name: format!("钱包{wallet_index}"),
            generation,
            master_account_id,
            origin,
            created_at_millis,
            active_account_id,
            accounts,
        })
    }

    pub const fn wallet_index(&self) -> u32 {
        self.wallet_index
    }

    /// 钱包级本机名称独立于每个账户的name，不影响任何链上身份。 / The wallet-level local name is independent of the name of each account and does not affect any on-chain identity.
    pub fn wallet_name(&self) -> &str {
        &self.wallet_name
    }

    pub fn try_with_wallet_name(&self, wallet_name: impl Into<String>) -> ContractResult<Self> {
        let mut next = self.clone();
        next.wallet_name = normalize_wallet_account_name(wallet_name.into())?;
        Ok(next)
    }

    pub const fn generation(&self) -> VaultGeneration {
        self.generation
    }

    pub const fn master_account_id(&self) -> AccountId32 {
        self.master_account_id
    }

    pub const fn origin(&self) -> WalletOrigin {
        self.origin
    }

    pub const fn created_at_millis(&self) -> u64 {
        self.created_at_millis
    }

    pub const fn active_account_id(&self) -> AccountId32 {
        self.active_account_id
    }

    pub fn accounts(&self) -> &[WalletAccount] {
        &self.accounts
    }

    pub fn account_by_id(&self, account_id: AccountId32) -> Option<&WalletAccount> {
        self.accounts
            .iter()
            .find(|account| account.account_id() == account_id)
    }

    /// 同序号并存时返回保存顺序中的首个账户；精确定位使用账户标识。 / When the serial number coexists, return to the first account in the saving order; accurately locate and use the account identification.
    pub fn account_by_index(&self, index: u32) -> Option<&WalletAccount> {
        self.accounts
            .iter()
            .find(|account| account.index() == index)
    }

    /// 只切换当前账户；其它 profile 字段和账户顺序保持不变。 / Only switch the current account; other profile fields and account order remain unchanged.
    pub fn try_with_active_account(&self, active_account_id: AccountId32) -> ContractResult<Self> {
        Self::try_new(
            self.wallet_index,
            self.generation,
            self.master_account_id,
            self.origin,
            self.created_at_millis,
            active_account_id,
            self.accounts.clone(),
        )?
        .try_with_wallet_name(self.wallet_name.clone())
    }

    /// 只重命名一个已存在账户，不触碰任何秘密或链上身份。 / Only rename an existing account and do not touch any secrets or on-chain identities.
    pub fn try_with_account_name(
        &self,
        account_id: AccountId32,
        name: impl Into<String>,
    ) -> ContractResult<Self> {
        let Some(position) = self
            .accounts
            .iter()
            .position(|account| account.account_id() == account_id)
        else {
            return Err(ContractError::new(
                ContractErrorCode::NotFound,
                "未找到待重命名的钱包账户",
            ));
        };
        let mut accounts = self.accounts.clone();
        accounts[position] = accounts[position].try_with_name(name)?;
        Self::try_new(
            self.wallet_index,
            self.generation,
            self.master_account_id,
            self.origin,
            self.created_at_millis,
            self.active_account_id,
            accounts,
        )?
        .try_with_wallet_name(self.wallet_name.clone())
    }

    /// 生成删除一个非锚点账户后的公开 profile，并返回被移除账户供 Engine 建立 exact cleanup。 / Generate a public profile after deleting a non-anchor account, and return the removed account for Engine to establish exact cleanup.
    ///
    /// 账户0只能通过整钱包删除路径移除；若删除当前账户，active 自动回到账户0锚点。 / Account 0 can only be removed through the whole wallet deletion path; if the current account is deleted, active will automatically return to the account 0 anchor point.
    pub fn try_without_child_account(
        &self,
        account_id: AccountId32,
    ) -> ContractResult<(Self, WalletAccount)> {
        let Some(position) = self
            .accounts
            .iter()
            .position(|account| account.account_id() == account_id)
        else {
            return Err(ContractError::new(
                ContractErrorCode::NotFound,
                "未找到待删除的钱包账户",
            ));
        };
        if self.accounts[position].index() == 0 {
            return Err(ContractError::new(
                ContractErrorCode::InvalidState,
                "账户0是钱包锚点，只能通过整钱包删除路径移除",
            ));
        }
        let mut accounts = self.accounts.clone();
        let removed = accounts.remove(position);
        let active_account_id = if self.active_account_id == account_id {
            self.master_account_id
        } else {
            self.active_account_id
        };
        let next = Self::try_new(
            self.wallet_index,
            self.generation,
            self.master_account_id,
            self.origin,
            self.created_at_millis,
            active_account_id,
            accounts,
        )?
        .try_with_wallet_name(self.wallet_name.clone())?;
        Ok((next, removed))
    }
}

/// 秘密写入前必须先以 CAS 持久化的操作所有权。 / Before writing secretly, the operation ownership must be persisted with CAS.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletProvisioningPlan {
    operation_id: [u8; 16],
    wallet_index: u32,
    generation: VaultGeneration,
    previous_profile: Option<WalletProfile>,
    secret_refs: Vec<SecretRef>,
    delete_wallet_key_on_rollback: bool,
}

impl WalletProvisioningPlan {
    pub fn try_new(
        operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
        previous_profile: Option<WalletProfile>,
        secret_refs: Vec<SecretRef>,
        delete_wallet_key_on_rollback: bool,
    ) -> ContractResult<Self> {
        let unique_refs: HashSet<_> = secret_refs.iter().copied().collect();
        if wallet_index != CITIZEN_WALLET_INDEX
            || secret_refs.is_empty()
            || unique_refs.len() != secret_refs.len()
            || secret_refs.iter().any(|secret_ref| {
                secret_ref.wallet_index() != wallet_index || secret_ref.generation() != generation
            })
        {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "provisioning 计划必须精确拥有当前钱包生命周期的秘密集合",
            ));
        }
        Ok(Self {
            operation_id,
            wallet_index,
            generation,
            previous_profile,
            secret_refs,
            delete_wallet_key_on_rollback,
        })
    }

    pub const fn operation_id(&self) -> &[u8; 16] {
        &self.operation_id
    }

    pub const fn wallet_index(&self) -> u32 {
        self.wallet_index
    }

    pub const fn generation(&self) -> VaultGeneration {
        self.generation
    }

    pub fn previous_profile(&self) -> Option<&WalletProfile> {
        self.previous_profile.as_ref()
    }

    pub fn secret_refs(&self) -> &[SecretRef] {
        &self.secret_refs
    }

    pub const fn delete_wallet_key_on_rollback(&self) -> bool {
        self.delete_wallet_key_on_rollback
    }
}

/// 已提交公开事实后仍需幂等完成的精确补偿计划。 / An exact compensation plan that must still complete idempotently after public facts have committed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletCleanupPlan {
    operation_id: [u8; 16],
    wallet_index: u32,
    generation: VaultGeneration,
    secret_refs: Vec<SecretRef>,
    delete_wallet_key: bool,
}

/// 实际cleanup计划和只读目标投影共用这一条精确引用边界；不构造假operation_id。 / The actual cleanup plan and the read-only target projection share this precise reference boundary; do not construct false operation_id.
fn validate_cleanup_refs(
    wallet_index: u32,
    generation: VaultGeneration,
    secret_refs: &[SecretRef],
) -> ContractResult<()> {
    let unique_refs: HashSet<_> = secret_refs.iter().copied().collect();
    if wallet_index != CITIZEN_WALLET_INDEX
        || secret_refs.is_empty()
        || unique_refs.len() != secret_refs.len()
        || secret_refs.iter().any(|secret_ref| {
            secret_ref.wallet_index() != wallet_index || secret_ref.generation() != generation
        })
    {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "cleanup 计划不得命中其它钱包生命周期",
        ));
    }
    Ok(())
}

impl WalletCleanupPlan {
    pub fn try_new(
        operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
        secret_refs: Vec<SecretRef>,
        delete_wallet_key: bool,
    ) -> ContractResult<Self> {
        validate_cleanup_refs(wallet_index, generation, &secret_refs)?;
        Ok(Self {
            operation_id,
            wallet_index,
            generation,
            secret_refs,
            delete_wallet_key,
        })
    }

    pub const fn operation_id(&self) -> &[u8; 16] {
        &self.operation_id
    }

    pub const fn wallet_index(&self) -> u32 {
        self.wallet_index
    }

    pub const fn generation(&self) -> VaultGeneration {
        self.generation
    }

    pub fn secret_refs(&self) -> &[SecretRef] {
        &self.secret_refs
    }

    pub const fn delete_wallet_key(&self) -> bool {
        self.delete_wallet_key
    }
}

/// 诊断只描述不合法事实，不新增第三种可签名模式。 / The diagnosis only describes illegal facts, and does not add a third signatureable mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum WalletDiagnosticReason {
    InvalidSignMode = 1,
    InvalidIdentity = 2,
    InvalidStructure = 3,
}

/// 持久槽中的原始公开账户。不能直接用于签名；有效性仍由WalletAccount唯一校验器裁决。 / The original public account in the persistent slot. It cannot be used directly for signatures; the validity is still judged by the unique checker of WalletAccount.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletRecordAccount {
    pub index: u32,
    pub account_id: AccountId32,
    pub secret_ref: SecretRef,
    pub cc58_address: String,
    pub name: String,
    pub created_at_millis: u64,
}
impl WalletRecordAccount {
    fn validate_shape(&self) -> ContractResult<()> {
        if self.cc58_address.len() > 128
            || self.name.len() > 120
            || normalize_wallet_account_name(self.name.clone())? != self.name
        {
            return Err(invalid_wallet_record());
        }
        Ok(())
    }
    fn validated(&self) -> ContractResult<WalletAccount> {
        self.validate_shape()?;
        WalletAccount::try_new(
            self.index,
            self.account_id,
            self.secret_ref,
            self.cc58_address.clone(),
            self.name.clone(),
            self.created_at_millis,
        )
    }
    fn from_account(value: &WalletAccount) -> Self {
        Self {
            index: value.index(),
            account_id: value.account_id(),
            secret_ref: value.secret_ref(),
            cc58_address: value.cc58_address().to_owned(),
            name: value.name().to_owned(),
            created_at_millis: value.created_at_millis(),
        }
    }
}

/// Profile/Account只表示唯一v3的原持久槽形状，绝不依据形状猜测hot/cold授权。 / Profile/Account only represents the original persistent slot shape of the unique v3, and never guesses hot/cold authorization based on the shape.
/// 异常原文只保存在原槽，正常投影仍使用既有严格模型，不建立另一份持久目录。 / The abnormal original text is only saved in the original slot, and the normal projection still uses the existing strict model and does not establish another persistent catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WalletRecord {
    Profile {
        wallet_index: u32,
        wallet_name: String,
        sign_mode: String,
        generation: VaultGeneration,
        master_account_id: AccountId32,
        origin: WalletOrigin,
        created_at_millis: u64,
        active_account_id: AccountId32,
        accounts: Vec<WalletRecordAccount>,
    },
    Account {
        wallet_index: u32,
        sign_mode: String,
        account_id: AccountId32,
        cc58_address: String,
        name: String,
        created_at_millis: u64,
    },
}
impl WalletRecord {
    pub fn from_profile(value: &WalletProfile) -> Self {
        Self::Profile {
            wallet_index: value.wallet_index(),
            wallet_name: value.wallet_name().to_owned(),
            sign_mode: "hot".to_owned(),
            generation: value.generation(),
            master_account_id: value.master_account_id(),
            origin: value.origin(),
            created_at_millis: value.created_at_millis(),
            active_account_id: value.active_account_id(),
            accounts: value
                .accounts()
                .iter()
                .map(WalletRecordAccount::from_account)
                .collect(),
        }
    }
    pub fn from_cold_account(value: &ColdWalletAccount) -> Self {
        Self::Account {
            wallet_index: value.wallet_index(),
            sign_mode: "cold".to_owned(),
            account_id: value.account_id(),
            cc58_address: value.cc58_address().to_owned(),
            name: value.name().to_owned(),
            created_at_millis: value.created_at_millis(),
        }
    }
    pub fn validate_shape(&self) -> ContractResult<()> {
        if self.sign_mode().len() > 32
            || self.wallet_name().len() > 120
            || normalize_wallet_account_name(self.wallet_name().to_owned())? != self.wallet_name()
        {
            return Err(invalid_wallet_record());
        }
        match self {
            Self::Profile {
                wallet_index,
                accounts,
                ..
            } => {
                if *wallet_index != CITIZEN_WALLET_INDEX || accounts.len() > MAX_WALLET_ACCOUNTS {
                    return Err(invalid_wallet_record());
                }
                for account in accounts {
                    account.validate_shape()?;
                }
            }
            Self::Account {
                wallet_index,
                cc58_address,
                ..
            } => {
                if *wallet_index < FIRST_COLD_WALLET_INDEX || cc58_address.len() > 128 {
                    return Err(invalid_wallet_record());
                }
            }
        }
        Ok(())
    }
    pub fn wallet_index(&self) -> u32 {
        match self {
            Self::Profile { wallet_index, .. } | Self::Account { wallet_index, .. } => {
                *wallet_index
            }
        }
    }
    pub fn wallet_name(&self) -> &str {
        match self {
            Self::Profile { wallet_name, .. } => wallet_name,
            Self::Account { name, .. } => name,
        }
    }
    pub fn account_id(&self) -> AccountId32 {
        match self {
            Self::Profile {
                master_account_id, ..
            } => *master_account_id,
            Self::Account { account_id, .. } => *account_id,
        }
    }
    pub fn sign_mode(&self) -> &str {
        match self {
            Self::Profile { sign_mode, .. } | Self::Account { sign_mode, .. } => sign_mode,
        }
    }
    pub fn mode_is_invalid(&self) -> bool {
        !matches!(self.sign_mode(), "hot" | "cold")
    }
    /// 仅投影原文的已知模式供宿主展示；异常记录仍不进入普通签名目录。 / Only the known mode of the original text is projected for display by the host; abnormal records are still not included in the ordinary signature directory.
    pub fn known_sign_mode(&self) -> Option<WalletSignMode> {
        match self.sign_mode() {
            "hot" => Some(WalletSignMode::Hot),
            "cold" => Some(WalletSignMode::Cold),
            _ => None,
        }
    }
    /// 公开关联清理只投影精确拥有的账户，不携带秘密引用或把CC58别名扩大成目标。 / Public association cleanup only projects exactly owned accounts, and does not carry secret references or expand the CC58 alias into the target.
    pub fn cleanup_targets(&self) -> ContractResult<(Vec<AccountId32>, bool)> {
        self.validate_shape()?;
        match self {
            Self::Profile { .. } => {
                let refs = self.cleanup_refs()?;
                let ids: BTreeSet<_> = refs.iter().copied().map(SecretRef::account_id).collect();
                Ok((ids.into_iter().collect(), true))
            }
            Self::Account { account_id, .. } => Ok((vec![*account_id], false)),
        }
    }
    pub fn generation(&self) -> Option<VaultGeneration> {
        match self {
            Self::Profile { generation, .. } => Some(*generation),
            Self::Account { .. } => None,
        }
    }
    pub fn cc58_address(&self) -> Option<&str> {
        match self {
            Self::Account { cc58_address, .. } => Some(cc58_address),
            Self::Profile { accounts, .. } => {
                accounts.iter().find(|account| account.account_id == self.account_id())
                    .map(|account| account.cc58_address.as_str())
            }
        }
    }

    /// 修复和普通解码共用原严格身份校验；本函数本身不授予合法模式或设备控制权。 / Repair and ordinary decoding share the original strict identity verification; this function itself does not grant legal mode or device control.
    pub fn validate_profile_identity(&self) -> ContractResult<WalletProfile> {
        self.validate_shape()?;
        let Self::Profile {
            wallet_index,
            wallet_name,
            generation,
            master_account_id,
            origin,
            created_at_millis,
            active_account_id,
            accounts,
            ..
        } = self
        else {
            return Err(invalid_wallet_record());
        };
        let accounts = accounts
            .iter()
            .map(WalletRecordAccount::validated)
            .collect::<ContractResult<Vec<_>>>()?;
        WalletProfile::try_new(
            *wallet_index,
            *generation,
            *master_account_id,
            *origin,
            *created_at_millis,
            *active_account_id,
            accounts,
        )?
        .try_with_wallet_name(wallet_name.clone())
    }
    pub fn validate_cold_identity(&self) -> ContractResult<ColdWalletAccount> {
        self.validate_shape()?;
        let Self::Account {
            wallet_index,
            account_id,
            cc58_address,
            name,
            created_at_millis,
            ..
        } = self
        else {
            return Err(invalid_wallet_record());
        };
        ColdWalletAccount::try_new(
            *wallet_index,
            *account_id,
            cc58_address.clone(),
            name.clone(),
            *created_at_millis,
        )
    }
    pub fn diagnostic_reason(&self) -> Option<WalletDiagnosticReason> {
        if self.validate_shape().is_err() {
            return Some(WalletDiagnosticReason::InvalidStructure);
        }
        if self.mode_is_invalid() {
            return Some(WalletDiagnosticReason::InvalidSignMode);
        }
        if self
            .cc58_address()
            .is_some_and(|address| !canonical_cc58(address,self.account_id()))
        {
            return Some(WalletDiagnosticReason::InvalidIdentity);
        }
        if let Self::Profile { accounts, .. } = self {
            if accounts.iter().any(|account| {
                account.account_id != account.secret_ref.account_id()
                    || !canonical_cc58(&account.cc58_address,account.account_id)
            }) {
                return Some(WalletDiagnosticReason::InvalidIdentity);
            }
        }
        let valid = match self {
            Self::Profile { sign_mode, .. } => {
                sign_mode == "hot" && self.validate_profile_identity().is_ok()
            }
            Self::Account { sign_mode, .. } => {
                sign_mode == "cold" && self.validate_cold_identity().is_ok()
            }
        };
        (!valid).then_some(WalletDiagnosticReason::InvalidStructure)
    }
    pub fn try_with_wallet_name(&self, value: &str) -> ContractResult<Self> {
        let value = normalize_wallet_account_name(value.to_owned())?;
        let mut next = self.clone();
        match &mut next {
            Self::Profile { wallet_name, .. } => *wallet_name = value,
            Self::Account { name, .. } => *name = value,
        }
        Ok(next)
    }

    /// 清理只接受同一完整wallet/generation的精确引用；展示地址损坏不允许改指其它秘密。 / Cleanup only accepts precise references to the same complete wallet/generation; display address damage is not allowed to refer to other secrets.
    pub fn cleanup_refs(&self) -> ContractResult<Vec<SecretRef>> {
        self.validate_shape()?;
        let Self::Profile {
            wallet_index,
            generation,
            accounts,
            ..
        } = self
        else {
            return Err(invalid_wallet_record());
        };
        let refs: Vec<_> = accounts.iter().map(|account| account.secret_ref).collect();
        validate_cleanup_refs(*wallet_index, *generation, &refs)?;
        if accounts.iter().any(|account| {
            account.secret_ref.wallet_index() != *wallet_index
                || account.secret_ref.generation() != *generation
                || account.secret_ref.account_id() != account.account_id
        }) {
            return Err(invalid_wallet_record());
        }
        Ok(refs)
    }
    pub fn account_ids(&self) -> BTreeSet<AccountId32> {
        let mut ids = BTreeSet::from([self.account_id()]);
        if let Some(address) = self.cc58_address() {
            if let Ok(account_id) = parse_registered_cc58(address) {
                ids.insert(account_id);
            }
        }
        if let Self::Profile { accounts, .. } = self {
            for account in accounts {
                ids.insert(account.account_id);
                ids.insert(account.secret_ref.account_id());
                if let Ok(account_id) = parse_registered_cc58(&account.cc58_address) {
                    ids.insert(account_id);
                }
            }
        }
        ids
    }
    pub fn contains_account(&self, account_id: AccountId32) -> bool {
        self.account_ids().contains(&account_id)
    }
}

fn invalid_wallet_record() -> ContractError {
    ContractError::new(
        ContractErrorCode::InvalidArgument,
        "钱包记录边界或身份归属无效",
    )
}

/// 钱包公开事实、在途所有权和补偿队列的一次原子快照。 / An atomic snapshot of the wallet's public facts, in- transit ownership and compensation queue.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletState {
    revision: u64,
    active_wallet_index: Option<u32>,
    profile: Option<WalletProfile>,
    cold_accounts: Vec<ColdWalletAccount>,
    diagnostics: Vec<WalletRecord>,
    ordered_account_ids: Vec<AccountId32>,
    next_cold_wallet_index: u32,
    provisioning: Option<WalletProvisioningPlan>,
    cleanup: Option<WalletCleanupPlan>,
    cleanup_queue: Vec<WalletCleanupPlan>,
}

impl WalletState {
    /// 目录可以展示损坏槽；结构合法的外网地址不能进入当前实例。 / The catalog may display corrupted slots; even a structurally valid foreign-network address must not enter the current instance.
    pub(crate) fn require_network(&self,prefix:u16)->ContractResult<()> {
        let check=|address:&str| {
            if cc58_network(address).is_ok_and(|(_,p)|p!=prefix) {
                Err(ContractError::new(ContractErrorCode::Integrity,"钱包记录属于其他网络"))
            } else {Ok(())}
        };
        if let Some(p)=&self.profile {for a in p.accounts(){check(a.cc58_address())?;}}
        for a in &self.cold_accounts {check(a.cc58_address())?;}
        for r in &self.diagnostics {
            if let Some(a)=r.cc58_address(){check(a)?;}
            if let WalletRecord::Profile{accounts,..}=r {for a in accounts {check(&a.cc58_address)?;}}
        }
        if let Some(p)=self.provisioning.as_ref().and_then(|p|p.previous_profile()) {for a in p.accounts(){check(a.cc58_address())?;}}
        Ok(())
    }
    pub const fn empty() -> Self {
        Self {
            revision: 0,
            active_wallet_index: None,
            profile: None,
            cold_accounts: Vec::new(),
            diagnostics: Vec::new(),
            ordered_account_ids: Vec::new(),
            next_cold_wallet_index: FIRST_COLD_WALLET_INDEX,
            provisioning: None,
            cleanup: None,
            cleanup_queue: Vec::new(),
        }
    }

    pub fn try_from_parts(
        revision: u64,
        profile: Option<WalletProfile>,
        provisioning: Option<WalletProvisioningPlan>,
        cleanup: Option<WalletCleanupPlan>,
        cleanup_queue: Vec<WalletCleanupPlan>,
    ) -> ContractResult<Self> {
        let ordered_account_ids = profile
            .as_ref()
            .map(|profile| {
                profile
                    .accounts()
                    .iter()
                    .map(WalletAccount::account_id)
                    .collect()
            })
            .unwrap_or_default();
        Self::try_from_catalog_parts(
            revision,
            profile,
            Vec::new(),
            ordered_account_ids,
            FIRST_COLD_WALLET_INDEX,
            provisioning,
            cleanup,
            cleanup_queue,
        )
    }

    /// 重建完整钱包事实。该入口是宿主持久化解码和 Engine CAS 的唯一完整状态构造器。 / Rebuild the facts of the complete wallet. This entrance is the only complete state constructor for host persistent decoding and Engine CAS.
    #[allow(clippy::too_many_arguments)]
    pub fn try_from_catalog_parts(
        revision: u64,
        profile: Option<WalletProfile>,
        cold_accounts: Vec<ColdWalletAccount>,
        ordered_account_ids: Vec<AccountId32>,
        next_cold_wallet_index: u32,
        provisioning: Option<WalletProvisioningPlan>,
        cleanup: Option<WalletCleanupPlan>,
        cleanup_queue: Vec<WalletCleanupPlan>,
    ) -> ContractResult<Self> {
        validate_account_catalog(
            profile.as_ref(),
            &cold_accounts,
            &ordered_account_ids,
            next_cold_wallet_index,
        )?;
        if cleanup_queue.len() > 64 {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "cleanup queue 不得超过 64 项",
            ));
        }
        if provisioning.is_some() && cleanup.is_some() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "provisioning 与 cleanup 不能同时取得钱包操作所有权",
            ));
        }

        let mut wallet_indices = BTreeSet::new();
        if let Some(profile) = profile.as_ref() {
            wallet_indices.insert(profile.wallet_index());
        }
        if let Some(plan) = provisioning.as_ref() {
            wallet_indices.insert(plan.wallet_index());
            let Some(target) = profile.as_ref() else {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "provisioning 必须携带本次操作的目标公开事实",
                ));
            };
            if plan.wallet_index() != target.wallet_index()
                || plan.generation() != target.generation()
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "provisioning 必须属于目标钱包生命周期",
                ));
            }
            match plan.previous_profile() {
                None => {
                    let target_refs: HashSet<_> = target
                        .accounts()
                        .iter()
                        .map(WalletAccount::secret_ref)
                        .collect();
                    let planned_refs: HashSet<_> = plan.secret_refs().iter().copied().collect();
                    if !plan.delete_wallet_key_on_rollback() || planned_refs != target_refs {
                        return Err(ContractError::new(
                            ContractErrorCode::InvalidArgument,
                            "新钱包 provisioning 必须拥有全部目标秘密并在回滚时删除钱包密钥",
                        ));
                    }
                }
                Some(previous) => {
                    if plan.delete_wallet_key_on_rollback()
                        || !profile_is_exact_subset(previous, target)
                    {
                        return Err(ContractError::new(
                            ContractErrorCode::InvalidArgument,
                            "追加账户 provisioning 的前态必须是目标 profile 的严格前缀",
                        ));
                    }
                    let previous_owners: HashSet<_> = previous
                        .accounts()
                        .iter()
                        .map(|account| account.secret_ref().owner())
                        .collect();
                    let added_refs: HashSet<_> = target
                        .accounts()
                        .iter()
                        .filter(|account| !previous_owners.contains(&account.secret_ref().owner()))
                        .map(WalletAccount::secret_ref)
                        .collect();
                    let planned_refs: HashSet<_> = plan.secret_refs().iter().copied().collect();
                    if planned_refs != added_refs {
                        return Err(ContractError::new(
                            ContractErrorCode::InvalidArgument,
                            "追加账户 provisioning 必须精确拥有新增账户秘密",
                        ));
                    }
                }
            }
        }
        if let Some(plan) = cleanup.as_ref() {
            wallet_indices.insert(plan.wallet_index());
            if profile.is_none() && !plan.delete_wallet_key() {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "整钱包删除计划必须清理钱包硬件密钥",
                ));
            }
            if profile
                .as_ref()
                .is_some_and(|profile| !cleanup_can_coexist_with_profile(plan, profile))
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "活动 cleanup 不得指向现存公开账户或钱包密钥",
                ));
            }
        }
        for plan in &cleanup_queue {
            wallet_indices.insert(plan.wallet_index());
        }
        if wallet_indices.len() > 1 {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "一个 WalletState 不得混合不同 wallet index",
            ));
        }

        let mut operation_ids = HashSet::new();
        let mut accepted_cleanup = Vec::new();
        if let Some(plan) = provisioning.as_ref() {
            operation_ids.insert(*plan.operation_id());
        }
        if let Some(plan) = cleanup.as_ref() {
            if !operation_ids.insert(*plan.operation_id()) {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "钱包操作所有权标识不得重复",
                ));
            }
            accepted_cleanup.push(plan);
        }
        for plan in &cleanup_queue {
            if !operation_ids.insert(*plan.operation_id()) {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "钱包在途操作与补偿队列的 operation id 必须唯一",
                ));
            }
            if profile
                .as_ref()
                .is_some_and(|profile| !cleanup_can_coexist_with_profile(plan, profile))
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "cleanup queue 不得指向现存公开账户或钱包密钥",
                ));
            }
            if accepted_cleanup
                .iter()
                .any(|accepted| cleanup_plans_overlap(accepted, plan))
            {
                return Err(ContractError::new(
                    ContractErrorCode::InvalidArgument,
                    "cleanup 计划不得重复拥有相同物理清理目标",
                ));
            }
            accepted_cleanup.push(plan);
        }

        Ok(Self {
            revision,
            active_wallet_index: None,
            profile,
            cold_accounts,
            diagnostics: Vec::new(),
            ordered_account_ids,
            next_cold_wallet_index,
            provisioning,
            cleanup,
            cleanup_queue,
        })
    }

    /// 将原槽中的异常记录附着到同一快照；禁止把合法记录复制成第二目录。 / Attach the abnormal records in the original slot to the same snapshot; it is forbidden to copy legal records into the second directory.
    pub fn try_with_diagnostics(&self, mut diagnostics: Vec<WalletRecord>) -> ContractResult<Self> {
        if diagnostics.len() > MAX_COLD_WALLET_ACCOUNTS + 1 {
            return Err(invalid_wallet_record());
        }
        let cold_count = self.cold_accounts.len()
            + diagnostics
                .iter()
                .filter(|record| matches!(record, WalletRecord::Account { .. }))
                .count();
        if cold_count > MAX_COLD_WALLET_ACCOUNTS || diagnostics.len() > MAX_COLD_WALLET_ACCOUNTS + 1
        {
            return Err(invalid_wallet_record());
        }
        let mut indices: BTreeSet<_> = self
            .profile
            .iter()
            .map(WalletProfile::wallet_index)
            .chain(
                self.cold_accounts
                    .iter()
                    .map(ColdWalletAccount::wallet_index),
            )
            .collect();
        let mut accounts: BTreeSet<_> = self
            .profile
            .iter()
            .flat_map(WalletProfile::accounts)
            .map(WalletAccount::account_id)
            .chain(self.cold_accounts.iter().map(ColdWalletAccount::account_id))
            .collect();
        for record in &diagnostics {
            record.validate_shape()?;
            if record.diagnostic_reason().is_none()
                || !indices.insert(record.wallet_index())
                || (matches!(record, WalletRecord::Account { .. })
                    && record.wallet_index() >= self.next_cold_wallet_index)
            {
                return Err(invalid_wallet_record());
            }
            let record_accounts = record.account_ids();
            if record_accounts
                .iter()
                .any(|account| accounts.contains(account))
            {
                return Err(invalid_wallet_record());
            }
            accounts.extend(record_accounts);
            if let Some(generation) = record.generation() {
                // 异常热槽也不能与在途写入/清理争夺同一生命周期；这种状态无法局部修复。 / The abnormal hot slot cannot compete for the same lifecycle as the in-way write/cleanup; this state cannot be partially repaired.
                if self.provisioning.is_some()
                    || self
                        .cleanup
                        .iter()
                        .chain(self.cleanup_queue.iter())
                        .any(|plan| plan.generation() == generation)
                {
                    return Err(invalid_wallet_record());
                }
            }
        }
        diagnostics.sort_by_key(WalletRecord::wallet_index);
        let mut next = self.clone();
        next.diagnostics = diagnostics;
        if next
            .active_wallet_index
            .is_some_and(|index| !next.contains_wallet(index))
        {
            return Err(ContractError::new(
                ContractErrorCode::NotFound,
                "付款钱包不存在",
            ));
        }
        Ok(next)
    }
    pub fn diagnostics(&self) -> &[WalletRecord] {
        &self.diagnostics
    }
    pub fn diagnostic(&self, wallet_index: u32) -> Option<&WalletRecord> {
        self.diagnostics
            .iter()
            .find(|record| record.wallet_index() == wallet_index)
    }
    pub fn diagnostic_for_account(&self, account_id: AccountId32) -> Option<&WalletRecord> {
        self.diagnostics
            .iter()
            .find(|record| record.contains_account(account_id))
    }
    pub fn has_hot_wallet_record(&self) -> bool {
        self.profile.is_some()
            || self
                .diagnostics
                .iter()
                .any(|record| matches!(record, WalletRecord::Profile { .. }))
    }

    /// 付款钱包选择与全局默认账户、热钱包内部当前账户完全独立。 / The payment wallet selection is completely independent of the global default account and the internal current account of the hot wallet.
    pub const fn active_wallet_index(&self) -> Option<u32> {
        self.active_wallet_index
    }

    /// 从完整目录恢复/改变已选钱包，只接受当前存在的索引，不修改修订或账户顺序。 / Restore/change the selected wallet from the complete directory, only accept the current index, and do not modify the revision or account order.
    pub fn try_with_active_wallet(&self, wallet_index: Option<u32>) -> ContractResult<Self> {
        if wallet_index.is_some_and(|index| !self.contains_wallet(index)) {
            return Err(ContractError::new(
                ContractErrorCode::NotFound,
                "付款钱包不存在",
            ));
        }
        let mut next = self.clone();
        next.active_wallet_index = wallet_index;
        Ok(next)
    }

    pub fn contains_wallet(&self, wallet_index: u32) -> bool {
        self.profile
            .as_ref()
            .is_some_and(|profile| profile.wallet_index() == wallet_index)
            || self.cold_account_by_index(wallet_index).is_some()
            || self.diagnostic(wallet_index).is_some()
    }

    /// 原删除交互选择剩余最后一个钱包，不按账户排序或冷热优先级重新定义。 / The original deletion interaction selects the remaining last wallet, which is not sorted by account or redefined by hot and cold priority.
    pub fn last_wallet_index(&self) -> Option<u32> {
        self.profile
            .iter()
            .map(WalletProfile::wallet_index)
            .chain(
                self.cold_accounts
                    .iter()
                    .map(ColdWalletAccount::wallet_index),
            )
            .chain(self.diagnostics.iter().map(WalletRecord::wallet_index))
            .max()
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn profile(&self) -> Option<&WalletProfile> {
        self.profile.as_ref()
    }

    pub fn cold_accounts(&self) -> &[ColdWalletAccount] {
        &self.cold_accounts
    }

    /// 热、冷账户共享的稳定顺序；第一项是全局默认账户。 / The stable order of hot and cold account sharing; the first is the global default account.
    pub fn ordered_account_ids(&self) -> &[AccountId32] {
        &self.ordered_account_ids
    }

    pub const fn next_cold_wallet_index(&self) -> u32 {
        self.next_cold_wallet_index
    }

    pub fn default_account_id(&self) -> Option<AccountId32> {
        self.ordered_account_ids.first().copied()
    }

    pub fn cold_account_by_id(&self, account_id: AccountId32) -> Option<&ColdWalletAccount> {
        self.cold_accounts
            .iter()
            .find(|account| account.account_id() == account_id)
    }

    pub fn cold_account_by_index(&self, wallet_index: u32) -> Option<&ColdWalletAccount> {
        self.cold_accounts
            .iter()
            .find(|account| account.wallet_index() == wallet_index)
    }

    pub fn account_sign_mode(&self, account_id: AccountId32) -> Option<WalletSignMode> {
        if self
            .profile
            .as_ref()
            .is_some_and(|profile| profile.account_by_id(account_id).is_some())
        {
            Some(WalletSignMode::Hot)
        } else if self.cold_account_by_id(account_id).is_some() {
            Some(WalletSignMode::Cold)
        } else {
            None
        }
    }

    pub fn provisioning(&self) -> Option<&WalletProvisioningPlan> {
        self.provisioning.as_ref()
    }

    pub fn cleanup(&self) -> Option<&WalletCleanupPlan> {
        self.cleanup.as_ref()
    }

    pub fn cleanup_queue(&self) -> &[WalletCleanupPlan] {
        &self.cleanup_queue
    }
}

fn validate_account_catalog(
    profile: Option<&WalletProfile>,
    cold_accounts: &[ColdWalletAccount],
    ordered_account_ids: &[AccountId32],
    next_cold_wallet_index: u32,
) -> ContractResult<()> {
    if cold_accounts.len() > MAX_COLD_WALLET_ACCOUNTS
        || next_cold_wallet_index < FIRST_COLD_WALLET_INDEX
    {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "冷账户数量或下一个 wallet index 超出合同边界",
        ));
    }

    let cold_indices: BTreeSet<_> = cold_accounts
        .iter()
        .map(ColdWalletAccount::wallet_index)
        .collect();
    let cold_ids: BTreeSet<_> = cold_accounts
        .iter()
        .map(ColdWalletAccount::account_id)
        .collect();
    if cold_indices.len() != cold_accounts.len()
        || cold_ids.len() != cold_accounts.len()
        || cold_accounts.iter().any(|account| {
            account.wallet_index() < FIRST_COLD_WALLET_INDEX
                || account.wallet_index() >= next_cold_wallet_index
        })
    {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "冷账户 wallet index 与 AccountId 必须唯一，且已分配 index 必须小于单调计数器",
        ));
    }

    let mut all_ids: BTreeSet<AccountId32> = profile
        .into_iter()
        .flat_map(WalletProfile::accounts)
        .map(WalletAccount::account_id)
        .collect();
    let hot_count = all_ids.len();
    all_ids.extend(cold_ids);
    if all_ids.len() != hot_count + cold_accounts.len() {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "同一 AccountId 不得同时或重复存在于热钱包与冷账户",
        ));
    }

    let ordered_set: BTreeSet<_> = ordered_account_ids.iter().copied().collect();
    if ordered_set.len() != ordered_account_ids.len()
        || ordered_account_ids.len() != all_ids.len()
        || ordered_set != all_ids
    {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "orderedAccountIds 必须是全部热、冷账户 AccountId 的无重复精确排列",
        ));
    }
    Ok(())
}

/// 与已验证 Dart 钱包一致：追加账户只能在列表尾部扩展，既有 profile 字段与账户逐项不变。 / Consistent with the verified Dart wallet: additional accounts can only be expanded at the end of the list, and the existing profile fields and accounts remain unchanged one by one.
fn profile_is_exact_subset(previous: &WalletProfile, target: &WalletProfile) -> bool {
    previous.wallet_index() == target.wallet_index()
        && previous.wallet_name() == target.wallet_name()
        && previous.generation() == target.generation()
        && previous.master_account_id() == target.master_account_id()
        && previous.origin() == target.origin()
        && previous.created_at_millis() == target.created_at_millis()
        && previous.active_account_id() == target.active_account_id()
        && previous.accounts().len() < target.accounts().len()
        && previous
            .accounts()
            .iter()
            .zip(target.accounts())
            .all(|(left, right)| left == right)
}

fn cleanup_can_coexist_with_profile(cleanup: &WalletCleanupPlan, profile: &WalletProfile) -> bool {
    if cleanup.delete_wallet_key() && cleanup.generation() == profile.generation() {
        return false;
    }
    cleanup.secret_refs().iter().all(|secret_ref| {
        !profile.accounts().iter().any(|account| {
            secret_ref.generation() == profile.generation()
                && secret_ref.owner() == account.secret_ref().owner()
                && secret_ref.account_id() == account.account_id()
        })
    })
}

fn cleanup_plans_overlap(left: &WalletCleanupPlan, right: &WalletCleanupPlan) -> bool {
    if left == right || left.operation_id() == right.operation_id() {
        return true;
    }
    if left.delete_wallet_key()
        && right.delete_wallet_key()
        && left.generation() == right.generation()
    {
        return true;
    }
    let left_refs: HashSet<_> = left.secret_refs().iter().copied().collect();
    right
        .secret_refs()
        .iter()
        .any(|secret_ref| left_refs.contains(secret_ref))
}

/// Provisioning 期间只允许读取操作开始前已经提交的公开 profile。创建钱包的 / During the Provisioning period, only the public profile submitted before the start of the operation is allowed to be read. Create a wallet
/// `previous_profile` 明确为 `None`；不能再回退到尚未完成密文写入与复核的目标 profile。 / `previous_profile` is clearly `None`; it can no longer be reverted to the target profile that has not completed the ciric writing and review.
pub(crate) fn stable_profile(state: &WalletState) -> Option<WalletProfile> {
    match state.provisioning() {
        Some(plan) => plan.previous_profile().cloned(),
        None => state.profile().cloned(),
    }
}

// 钱包清理队列的业务容量同时约束持久编码与操作接纳。 / The business capacity of the wallet cleaning queue constrains persistent coding and operation acceptance at the same time.
pub(crate) const MAX_CLEANUP_QUEUE: usize = 64;

#[cfg(test)]
mod tests {
    //! 验证公开账户、钱包目录、准确nonce及费用策略的强类型合同。 / Verify the strong type of contracts for public accounts, wallet catalogs, accurate nonce and cost strategies.

    use crate::wallet::model::citizen_cc58_address;
    use crate::chain::AccountId32;

    use crate::error::ContractResult;

    use crate::wallet::vault::SecretOwner;
    use crate::wallet::vault::SecretRef;
    use crate::wallet::vault::VaultGeneration;
    
    use crate::wallet::model::WalletAccount;
    use crate::wallet::model::WalletOrigin;
    use crate::wallet::model::WalletProfile;

    fn value_or_panic<T>(result: ContractResult<T>) -> T {
        match result {
            Ok(value) => value,
            Err(error) => panic!("合同调用失败: {error}"),
        }
    }

    fn wallet_account(index: u32, account_byte: u8, owner_byte: u8) -> WalletAccount {
        let account_id = AccountId32::from_bytes([account_byte; 32]);
        value_or_panic(WalletAccount::try_new(
            index,
            account_id,
            SecretRef::account_mini_secret(
                0,
                VaultGeneration::from_bytes([1; 16]),
                SecretOwner::from_bytes([owner_byte; 16]),
                account_id,
            ),
            citizen_cc58_address(account_id, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()),
            format!("账户 {index}"),
            100 + u64::from(index),
        ))
    }

    #[test]
    fn wallet_profile_rebuild_helpers_preserve_identity_and_delete_only_children() {
        let master = AccountId32::from_bytes([1; 32]);
        let child = AccountId32::from_bytes([2; 32]);
        let profile = value_or_panic(WalletProfile::try_new(
            0,
            VaultGeneration::from_bytes([1; 16]),
            master,
            WalletOrigin::Created,
            100,
            master,
            vec![wallet_account(0, 1, 3), wallet_account(2, 2, 4)],
        ));
        assert_eq!(
            profile.account_by_index(2).map(WalletAccount::account_id),
            Some(child)
        );

        let active = value_or_panic(profile.try_with_active_account(child));
        assert_eq!(active.active_account_id(), child);
        let renamed = value_or_panic(active.try_with_account_name(child, "  一二三四五六七八九十  "));
        assert_eq!(
            renamed.account_by_id(child).map(WalletAccount::name),
            Some("一二三四五六七八九十")
        );

        let (remaining, removed) = value_or_panic(renamed.try_without_child_account(child));
        assert_eq!(removed.account_id(), child);
        assert_eq!(remaining.active_account_id(), master);
        assert_eq!(remaining.accounts().len(), 1);
        assert!(remaining.try_without_child_account(master).is_err());
        assert!(remaining.try_with_account_name(master, " ").is_err());
        assert!(remaining
            .try_with_account_name(master, "中".repeat(11))
            .is_err());
        for control in ['\u{001c}', '\u{001f}', '\u{007f}', '\u{009f}'] {
            assert!(remaining
                .try_with_account_name(master, format!("账户{control}"))
                .is_err());
        }
    }

    #[test]
    fn wallet_profile_allows_two_algorithms_at_one_index_but_keeps_account_ids_unique() {
        let master = AccountId32::from_bytes([1; 32]);
        let build = |accounts| {
            WalletProfile::try_new(
                0,
                VaultGeneration::from_bytes([1; 16]),
                master,
                WalletOrigin::Created,
                100,
                master,
                accounts,
            )
        };
        let accounts = vec![wallet_account(0, 1, 3), wallet_account(0, 2, 4)];
        assert!(build(accounts.clone()).is_ok());
        let mut three = accounts.clone();
        three.push(wallet_account(0, 5, 6));
        assert!(build(three).is_err());
        let duplicate = vec![accounts[0].clone(), accounts[0].clone()];
        assert!(build(duplicate).is_err());
    }
}

pub(crate) async fn current_account(
    prefix:u16,
    profiles: &dyn crate::store::contract::WalletProfileStore,
    account_id: AccountId32,
    expected: Option<(VaultGeneration, crate::wallet::vault::SecretOwner)>,
) -> Result<(WalletProfile, WalletAccount), crate::error::EngineError> {
    let state = profiles.load().await?;
    state.require_network(prefix)?;
    let profile =
        stable_profile(&state).ok_or_else(|| crate::error::EngineError::contract(ContractErrorCode::NotFound, "钱包不存在"))?;
    let account = profile
        .account_by_id(account_id)
        .cloned()
        .ok_or_else(|| crate::error::EngineError::contract(ContractErrorCode::NotFound, "账户不存在"))?;
    if let Some((generation, owner)) = expected {
        if profile.generation() != generation || account.secret_ref().owner() != owner {
            return Err(crate::error::EngineError::contract(ContractErrorCode::Conflict,"签名账户 generation/owner 已改变"));
        }
    }
    Ok((profile, account))
}


#[cfg(test)]
mod chain_prefix_tests {
    use super::*;

    #[test]
    fn bundled_country_address_uses_the_packaged_prefix() {
        let account = AccountId32::from_bytes([7; 32]);
        let prefix = crate::chain::assets::network("CN").unwrap().config.cc58_prefix;
        let address = citizen_cc58_address(account, crate::chain::assets::network("CN").unwrap().config.cc58_prefix());
        assert_eq!(address, cc58_address_with_prefix(account, prefix));
        assert_eq!(parse_citizen_cc58_address(&address, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()).unwrap(), account);
        let other = cc58_address_with_prefix(account, if prefix == 1 { 2 } else { 1 });
        assert!(parse_citizen_cc58_address(&other, crate::chain::assets::network("CN").unwrap().config.cc58_prefix()).is_err());
    }

    #[test]
    fn country_prefixes_use_canonical_short_and_long_wire_forms() {
        let account = AccountId32::from_bytes([7; 32]);
        for prefix in [1, 42, 63, 64, 1000, 16383] {
            let address = cc58_address_with_prefix(account, prefix);
            assert_eq!(parse_cc58_with_prefix(&address, prefix).unwrap(), account);
            assert!(parse_cc58_with_prefix(&address, if prefix == 1 { 2 } else { 1 }).is_err());
            assert_eq!(bs58::decode(&address).into_vec().unwrap().len(), if prefix < 64 { 35 } else { 36 });
        }
        assert_eq!(cc58_prefix_bytes(42), vec![42]);
    }
}
