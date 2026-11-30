//! 校验钱包助记词和密码并提供词表补全，返回不含秘密的原因和位置。 / Check the wallet mnemonic phrase and password and provide the word list to complete, and return the reason and location without secrets.

use crate::error::ContractErrorCode;
use bip39::Language;
use bip39::Mnemonic;

use crate::error::EngineError;

const MAX_INPUT_BYTES: usize = 1024;
const MAX_SUGGESTIONS: usize = 6;

/// 跨语言输入校验原因；只携带功能事实，不提供界面文案或回显输入。 / Cross-language input verification reason; only carry functional facts, do not provide interface copywriting or echo input.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalletInputReason {
    Valid = 0,
    InputTooLong = 1,
    WordCount = 2,
    UnknownWord = 3,
    Checksum = 4,
    PasswordFormat = 5,
    MnemonicFormat = 6,
    PasswordLength = 7,
    PasswordNormalization = 8,
}

/// position仅在UnknownWord时包含零起始词位置，所有其它原因均为None。 / Position only contains zero starting word position when unknownWord, and all other reasons are None.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WalletInputValidation {
    pub reason: WalletInputReason,
    pub position: Option<usize>,
}

impl WalletInputValidation {
    pub const fn new(reason: WalletInputReason) -> Self {
        Self {
            reason,
            position: None,
        }
    }

    fn into_error(self) -> EngineError {
        let message = match self.reason {
            WalletInputReason::Valid => "钱包输入有效".to_owned(),
            WalletInputReason::InputTooLong => "助记词输入超过长度上限".to_owned(),
            WalletInputReason::WordCount => "助记词只允许与所选词数一致的12、18或24词".to_owned(),
            WalletInputReason::UnknownWord => format!(
                "第 {} 个助记词不在英文词表中",
                self.position.unwrap_or(0) + 1,
            ),
            WalletInputReason::Checksum => "助记词校验和不正确".to_owned(),
            WalletInputReason::PasswordFormat => "钱包派生密码格式不符".to_owned(),
            WalletInputReason::MnemonicFormat => "助记词无效".to_owned(),
            WalletInputReason::PasswordLength => "密码长度必须为 6–30 位".to_owned(),
            WalletInputReason::PasswordNormalization => {
                "密码包含规范化后无法安全恢复的字符".to_owned()
            }
        };
        invalid(message)
    }
}

/// 密码规范化与派生共用既有唯一规则；成功后立即释放规范化的可清零副本。 / There is a unique rule for password normalization and derived sharing; after success, the standardized zero-clearable copy will be released immediately.
pub fn wallet_password_validation(password: &str) -> WalletInputValidation {
    let reason = if password.len() > MAX_INPUT_BYTES {
        WalletInputReason::InputTooLong
    } else {
        match crate::wallet::input::normalize_wallet_password_checked(password) {
            Ok(_) => WalletInputReason::Valid,
            Err(reason) => reason,
        }
    };
    WalletInputValidation::new(reason)
}

/// 返回无UI校验事实；与实际导入/派生走同一解析器，不在绑定层复制BIP-39。 / Return the fact that there is no UI verification; the same parser as the actual import/derivation, and do not copy BIP-39 at the binding layer.
pub fn wallet_mnemonic_validation(
    sentence: &str,
    word_count: WalletWordCount,
) -> WalletInputValidation {
    match parse_mnemonic_checked(sentence, Some(word_count)) {
        Ok(_) => WalletInputValidation::new(WalletInputReason::Valid),
        Err(validation) => validation,
    }
}

/// 校验所选词数和 English BIP-39 checksum；成功不返回助记词副本。 / Check the number of selected words and English BIP-39 checksum; success does not return a copy of mnemonic phrase.
pub fn validate_wallet_mnemonic(
    sentence: &str,
    word_count: WalletWordCount,
) -> Result<(), EngineError> {
    parse_wallet_mnemonic(sentence, Some(word_count)).map(|_| ())
}

/// 只返回官方词表中的静态候选词，最多六项；不会返回调用方输入。 / Only return static candidates in the official word list, up to six items; will not return the input of the caller.
/// 空前缀无建议。前缀仅接受小写 ASCII，不隐式改写用户正在输入的单词。 / There is no suggestion for empty prefixes. The prefix only accepts lowercase ASCII, and does not implicitly rewrite the words that the user is typing.
pub fn wallet_word_suggestions(prefix: &str) -> Result<Vec<&'static str>, EngineError> {
    if prefix.len() > MAX_INPUT_BYTES || !prefix.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return Err(invalid("助记词前缀必须是小写英文字母"));
    }
    if prefix.is_empty() {
        return Ok(Vec::new());
    }
    Ok(Language::English
        .word_list()
        .iter()
        .copied()
        .filter(|word| word.starts_with(prefix))
        .take(MAX_SUGGESTIONS)
        .collect())
}

/// `None`仅供核心派生从输入识别词数；公开校验必须传入显式选择值。 / `None` is only used for kernel derivation from the input to identify the number of words; public verification must enter the explicit selection value.
/// Mnemonic 开启上游 zeroize 特性，验证和派生返回后其内部索引也会清零。 / Mnemonic turns on the upstream zeroize feature, and its internal index will also be cleared after verification and derivation return.
pub(crate) fn parse_wallet_mnemonic(
    sentence: &str,
    selected: Option<WalletWordCount>,
) -> Result<Mnemonic, EngineError> {
    parse_mnemonic_checked(sentence, selected).map_err(WalletInputValidation::into_error)
}

fn parse_mnemonic_checked(
    sentence: &str,
    selected: Option<WalletWordCount>,
) -> Result<Mnemonic, WalletInputValidation> {
    if sentence.len() > MAX_INPUT_BYTES {
        return Err(WalletInputValidation::new(WalletInputReason::InputTooLong));
    }
    let count = sentence.split_whitespace().count();
    if !matches!(count, 12 | 18 | 24) {
        return Err(WalletInputValidation::new(WalletInputReason::WordCount));
    }
    if selected.is_some_and(|word_count| word_count.words() != count) {
        return Err(WalletInputValidation::new(WalletInputReason::WordCount));
    }
    Mnemonic::parse_in(Language::English, sentence.trim()).map_err(|error| match error {
        bip39::Error::UnknownWord(index) => WalletInputValidation {
            reason: WalletInputReason::UnknownWord,
            position: Some(index),
        },
        bip39::Error::InvalidChecksum => WalletInputValidation::new(WalletInputReason::Checksum),
        _ => WalletInputValidation::new(WalletInputReason::MnemonicFormat),
    })
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::contract(ContractErrorCode::InvalidArgument, message)
}

// 在受控秘密缓冲区中按BIP39密码及硬派生序号生成钱包账户。 / Generate a wallet account according to the BIP39 password and hard derivative serial number in the controlled secret buffer.


use crate::error::ContractError;
use crate::error::ContractResult;
use crate::sign::DerivationJunction;
use crate::wallet::vault::SecretBuffer;
use crate::sign::Sr25519PublicKey;
use crate::wallet::model::MAX_WALLET_ACCOUNT_INDEX;
use hmac::Hmac;
use pbkdf2::pbkdf2;
use sha2::Sha512;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroize;
use zeroize::Zeroizing;


const BIP39_ROUNDS: u32 = 2_048;
const BIP39_SEED_BYTES: usize = 64;
const MINI_SECRET_BYTES: usize = 32;
const OWNER_BYTES: usize = 16;

/// SDK 创建与恢复只接受 12、18、24 词，不接受 BIP-39 的其他词数。 / SDK creation and recovery only accepts 12, 18 and 24 words, and does not accept other words of BIP-39.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalletWordCount {
    Words12,
    Words18,
    Words24,
}

impl WalletWordCount {
    pub const fn words(self) -> usize {
        match self {
            Self::Words12 => 12,
            Self::Words18 => 18,
            Self::Words24 => 24,
        }
    }

    const fn entropy_bytes(self) -> usize {
        match self {
            Self::Words12 => 16,
            Self::Words18 => 24,
            Self::Words24 => 32,
        }
    }
}

/// 可注入的安全熵源。测试使用确定性实现，正式 Engine 使用操作系统 CSPRNG。 / A safe entropy source that can be injected. The test uses certainty implementation, and the official Engine uses the operating system CSPRNG.
pub trait WalletEntropySource: Send + Sync {
    fn fill(&self, output: &mut [u8]) -> ContractResult<()>;
}

/// 操作系统安全随机数实现。 / Operating system security random number realization.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemWalletEntropy;

impl WalletEntropySource for SystemWalletEntropy {
    fn fill(&self, output: &mut [u8]) -> ContractResult<()> {
        getrandom::fill(output).map_err(|_| {
            ContractError::new(ContractErrorCode::Unavailable, "操作系统安全随机数不可用")
        })
    }
}

/// 一个已验证派生账户。`secret` 不实现 Clone，并在析构时清零。 / A verified derived account. `secret` does not implement Clone, and it is cleared at the time of decomposition.
pub struct DerivedWalletAccount {
    index: u32,
    public_key: Sr25519PublicKey,
    secret: SecretBuffer,
}

impl DerivedWalletAccount {
    pub const fn index(&self) -> u32 {
        self.index
    }

    pub const fn public_key(&self) -> Sr25519PublicKey {
        self.public_key
    }

    pub fn pq_account_id(&self) -> ContractResult<crate::chain::AccountId32> {
        Ok(crate::chain::AccountId32::from_bytes(mldsa::account_id(&crate::sign::pq_public_key(&self.secret)?)))
    }

    pub fn into_secret(self) -> SecretBuffer {
        self.secret
    }
}

impl core::fmt::Debug for DerivedWalletAccount {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("DerivedWalletAccount")
            .field("index", &self.index)
            .field("public_key", &self.public_key)
            .field("secret", &"[REDACTED]")
            .finish()
    }
}

/// 生成 English BIP-39 助记词；返回值仍是不透明可清零缓冲区。 / Generate English BIP-39 mnemonic phrase; the return value is still opaque and can be cleared to zero buffer.
pub fn generate_mnemonic(
    entropy_source: &dyn WalletEntropySource,
    word_count: WalletWordCount,
) -> Result<SecretBuffer, EngineError> {
    let mut entropy = Zeroizing::new(vec![0_u8; word_count.entropy_bytes()]);
    entropy_source.fill(entropy.as_mut_slice())?;
    let mnemonic =
        Mnemonic::from_entropy_in(Language::English, entropy.as_slice()).map_err(|error| {
            EngineError::contract(
                ContractErrorCode::Internal,
                format!("BIP-39 助记词生成失败：{error}"),
            )
        })?;
    let mut sentence = Zeroizing::new(mnemonic.to_string());
    let result = SecretBuffer::try_new(sentence.as_bytes().to_vec()).map_err(EngineError::from);
    sentence.zeroize();
    result
}

/// 从助记词派生多个 child mini-secret；输出顺序与输入 index 完全一致。 / Multiple child mini-secrets are derived from mnemonic phrase; the output order is exactly the same as the input index.
pub fn derive_wallet_accounts(
    mnemonic: &SecretBuffer,
    password: &str,
    indices: &[u32],
) -> Result<Vec<DerivedWalletAccount>, EngineError> {
    if indices.is_empty() {
        return Err(EngineError::contract(
            ContractErrorCode::InvalidArgument,
            "派生账户列表不能为空",
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    if indices
        .iter()
        .any(|index| *index > MAX_WALLET_ACCOUNT_INDEX || !seen.insert(*index))
    {
        return Err(EngineError::contract(
            ContractErrorCode::InvalidArgument,
            "派生账户 index 必须唯一且位于 0..19890604",
        ));
    }

    let normalized_password = validate_wallet_password(password)?;
    let master = mnemonic
        .with_secret(|bytes| derive_master_mini_secret(bytes, normalized_password.as_str()))?;
    let mut accounts = Vec::with_capacity(indices.len());
    for index in indices {
        let junction = DerivationJunction::from_chain_code(hard_junction_chain_code(*index));
        let child = crate::sign::derive_hard(&master, junction)?;
        let public_key = crate::sign::public_key(&child)?;
        accounts.push(DerivedWalletAccount {
            index: *index,
            public_key,
            secret: child,
        });
    }
    Ok(accounts)
}

/// 验证并规范化当前产品允许的 BIP-39 password。 / Verify and standardize the BIP-39 password allowed by the current product.
///
/// 行为与 Dart `WalletPassword.parse` 一致：空值允许；非空原文和 NFKD 后都必须为 / The behavior is consistent with Dart `WalletPassword.parse`: empty values are allowed; non-empty original text and NFKD must be
/// 6–30 个 grapheme，且每个 grapheme 只能是单个 ASCII graphic 或 Han 字符。 / 6–30 grapheme, and each grapheme can only be a single ASCII graphic or Han character.
pub fn validate_wallet_password(password: &str) -> Result<Zeroizing<String>, EngineError> {
    normalize_wallet_password_checked(password).map_err(|reason| {
        use crate::wallet::input::WalletInputReason;
        let message = match reason {
            WalletInputReason::PasswordLength => "密码长度必须为 6–30 位",
            WalletInputReason::PasswordNormalization => "密码包含规范化后无法安全恢复的字符",
            _ => "密码只能使用大写字母、小写字母、数字、指定符号或汉字",
        };
        EngineError::contract(ContractErrorCode::InvalidArgument, message)
    })
}

/// 校验、规范化及错误原因共用此实现，供实际派生与无UI输入事实共同调用。 / Verification, normalization and error causes share this implementation for the actual derivation and no UI input facts to be called together.
pub(crate) fn normalize_wallet_password_checked(
    password: &str,
) -> Result<Zeroizing<String>, crate::wallet::input::WalletInputReason> {
    if password.is_empty() {
        return Ok(Zeroizing::new(String::new()));
    }
    validate_password_form(password)?;
    // 先进入可清零容器再做第二次校验；NFKD 后失败也不能遗留普通 String。 / Enter the zero-clearable container first and then do the second verification; failure after NFKD cannot leave an ordinary String.
    let normalized = Zeroizing::new(password.nfkd().collect::<String>());
    validate_password_form(normalized.as_str())
        .map_err(|_| crate::wallet::input::WalletInputReason::PasswordNormalization)?;
    Ok(normalized)
}

fn validate_password_form(value: &str) -> Result<(), crate::wallet::input::WalletInputReason> {
    use crate::wallet::input::WalletInputReason;
    let graphemes: Vec<_> = UnicodeSegmentation::graphemes(value, true).collect();
    if !(6..=30).contains(&graphemes.len()) {
        return Err(WalletInputReason::PasswordLength);
    }
    if graphemes.iter().any(|grapheme| {
        let mut chars = grapheme.chars();
        let Some(character) = chars.next() else {
            return true;
        };
        chars.next().is_some() || !(character.is_ascii_graphic() || is_han_character(character))
    }) {
        return Err(WalletInputReason::PasswordFormat);
    }
    Ok(())
}

fn is_han_character(character: char) -> bool {
    // Unicode 16 `Script=Han` 的完整区间。不能用连续 CJK block 粗略代替：例如 / The complete interval of Unicode 16 `Script=Han`. It cannot be roughly replaced by continuous CJK block: for example
    // U+2E9A、U+FA6E 与扩展区间的保留空洞并不属于 Han，而 U+3005、U+3007、 / The reserved void of U+2E9A, U+FA6E and the extended interval does not belong to Han, while U+3005, U+3007,
    // U+16FE2 又确实属于 Han。这里与 Dart `\p{Script=Han}` 的语义逐项对齐。 / U+16FE2 does belong to Han. Here is the semantic alignment of Dart `\p{Script=Han}` item by item.
    matches!(
        character as u32,
        0x2E80..=0x2E99
            | 0x2E9B..=0x2EF3
            | 0x2F00..=0x2FD5
            | 0x3005..=0x3005
            | 0x3007..=0x3007
            | 0x3021..=0x3029
            | 0x3038..=0x303B
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFA6D
            | 0xFA70..=0xFAD9
            | 0x16FE2..=0x16FE3
            | 0x16FF0..=0x16FF1
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2B739
            | 0x2B740..=0x2B81D
            | 0x2B820..=0x2CEA1
            | 0x2CEB0..=0x2EBE0
            | 0x2EBF0..=0x2EE5D
            | 0x2F800..=0x2FA1D
            | 0x30000..=0x3134A
            | 0x31350..=0x323AF
    )
}

fn derive_master_mini_secret(
    mnemonic_bytes: &[u8],
    password: &str,
) -> Result<SecretBuffer, EngineError> {
    let sentence = core::str::from_utf8(mnemonic_bytes).map_err(|_| {
        EngineError::contract(
            ContractErrorCode::InvalidArgument,
            "助记词必须是 UTF-8 English BIP-39 文本",
        )
    })?;
    // UI 校验、导入、恢复和追加账户必须使用同一个词数与 checksum 入口。 / UI verification, import, recovery and addition of accounts must use the same number of words and checksum entrance.
    let mnemonic = crate::wallet::input::parse_wallet_mnemonic(sentence, None)?;

    let mut entropy = Zeroizing::new(mnemonic.to_entropy());
    let mut salt = Zeroizing::new(String::with_capacity(8 + password.len()));
    salt.push_str("mnemonic");
    salt.push_str(password);
    let mut seed = Zeroizing::new([0_u8; BIP39_SEED_BYTES]);
    pbkdf2::<Hmac<Sha512>>(
        entropy.as_slice(),
        salt.as_bytes(),
        BIP39_ROUNDS,
        seed.as_mut(),
    )
    .map_err(|_| EngineError::contract(ContractErrorCode::Internal, "Substrate BIP-39 派生失败"))?;
    entropy.zeroize();
    SecretBuffer::try_new(seed[..MINI_SECRET_BYTES].to_vec()).map_err(EngineError::from)
}

/// Substrate `DeriveJunction::fromStr('/index')` 的固定数字 junction 编码。 / Substrate the fixed number junction code of `DeriveJunction::fromStr('/index')`.
pub const fn hard_junction_chain_code(index: u32) -> [u8; 32] {
    let mut chain_code = [0_u8; 32];
    let encoded = (index as u64).to_le_bytes();
    let mut offset = 0;
    while offset < encoded.len() {
        chain_code[offset] = encoded[offset];
        offset += 1;
    }
    chain_code
}

/// 从安全熵源铸造不可复用 128 位身份。 / Cast a non-reusable 128-bit identity from a secure entropy source.
pub fn mint_owner(
    entropy_source: &dyn WalletEntropySource,
    forbidden: &std::collections::BTreeSet<[u8; OWNER_BYTES]>,
) -> Result<[u8; OWNER_BYTES], EngineError> {
    for _ in 0..64 {
        let mut candidate = [0_u8; OWNER_BYTES];
        entropy_source.fill(&mut candidate)?;
        if !forbidden.contains(&candidate) {
            return Ok(candidate);
        }
    }
    Err(EngineError::contract(
        ContractErrorCode::Internal,
        "无法生成不可复用的钱包所有权标识",
    ))
}
