//! 定义金库、秘密引用和受控秘密缓冲区，并核对设备可用性。

#![forbid(unsafe_code)]

// 系统金库和 Rust 受控秘密缓冲区合同。

use std::fmt;

use zeroize::Zeroizing;

use crate::chain::AccountId32;
use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::ContractFuture;
use crate::error::ContractResult;

/// 只能保存在热钱包中的账户 child mini-secret；本合同不增加第二套母种子持久化入口。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SecretKind {
    AccountMiniSecret,
}

/// 每次钱包生命周期独占的 128 位硬件密钥 generation。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct VaultGeneration([u8; 16]);

impl VaultGeneration {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// 每个秘密槽不可复用的 128 位 owner。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SecretOwner([u8; 16]);

impl SecretOwner {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// 一份账户秘密的完整、不可复用身份，也作为系统金库 AAD 的结构化输入。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SecretRef {
    wallet_index: u32,
    generation: VaultGeneration,
    owner: SecretOwner,
    account_id: AccountId32,
    kind: SecretKind,
}

impl SecretRef {
    pub const fn account_mini_secret(
        wallet_index: u32,
        generation: VaultGeneration,
        owner: SecretOwner,
        account_id: AccountId32,
    ) -> Self {
        Self {
            wallet_index,
            generation,
            owner,
            account_id,
            kind: SecretKind::AccountMiniSecret,
        }
    }

    pub const fn wallet_index(self) -> u32 {
        self.wallet_index
    }

    pub const fn generation(self) -> VaultGeneration {
        self.generation
    }

    pub const fn owner(self) -> SecretOwner {
        self.owner
    }

    pub const fn account_id(self) -> AccountId32 {
        self.account_id
    }

    pub const fn kind(self) -> SecretKind {
        self.kind
    }
}

/// 本类型拥有的一份 Rust 缓冲区会在析构时清零；它不承诺锁页、进程硬隔离或清除受信任闭包另行产生的副本。
///
/// ```compile_fail
/// use citizensdk::wallet::vault::SecretBuffer;
/// let secret = SecretBuffer::try_new(vec![7; 32]).unwrap();
/// let copied = secret.clone();
/// # let _ = copied;
/// ```
pub struct SecretBuffer {
    bytes: Zeroizing<Vec<u8>>,
}

impl SecretBuffer {
    pub fn try_new(bytes: Vec<u8>) -> ContractResult<Self> {
        if bytes.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "秘密缓冲区不能为空",
            ));
        }
        Ok(Self {
            bytes: Zeroizing::new(bytes),
        })
    }

    /// 只直接借给同步 Rust 闭包；本 API 不直接归还切片或普通 `Vec`。
    ///
    /// 闭包实现仍属于受信任 Rust 边界，技术上可以复制输入，因此 provider 审查与后续
    /// C ABI 的不透明所有权同样是安全合同的一部分，不能把本方法描述成进程内硬隔离。
    pub fn with_secret<T>(&self, operation: impl FnOnce(&[u8]) -> T) -> T {
        operation(self.bytes.as_slice())
    }
}

impl fmt::Debug for SecretBuffer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretBuffer([REDACTED])")
    }
}

/// 系统金库产生的密文信封；它不是秘密明文，可以交给专用密文仓储。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EncryptedSecretEnvelope {
    format_version: u32,
    associated_data_digest: Hash32Bytes,
    ciphertext: Vec<u8>,
}

/// AAD 摘要使用独立类型，避免与区块哈希混用。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Hash32Bytes([u8; 32]);

impl Hash32Bytes {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl EncryptedSecretEnvelope {
    pub fn try_new(
        format_version: u32,
        associated_data_digest: Hash32Bytes,
        ciphertext: Vec<u8>,
    ) -> ContractResult<Self> {
        if format_version == 0 || ciphertext.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "密文信封格式版本和正文必须有效",
            ));
        }
        Ok(Self {
            format_version,
            associated_data_digest,
            ciphertext,
        })
    }

    pub const fn format_version(&self) -> u32 {
        self.format_version
    }

    pub const fn associated_data_digest(&self) -> Hash32Bytes {
        self.associated_data_digest
    }

    pub fn ciphertext(&self) -> &[u8] {
        &self.ciphertext
    }
}

/// 当前设备上的系统金库能力事实。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultAvailability {
    Available,
    NoStrongUserAuthentication,
    Unsupported,
    Unavailable,
}

/// 系统硬件/安全金库合同。它不能冒充 sr25519 签名器。
pub trait SecretVault: Send + Sync {
    fn availability(&self) -> ContractFuture<'_, VaultAvailability>;

    /// 对一次完整追加请求进行生物认证；不解封账户，不缓存成功，不修改金库密钥。
    /// Core固定本次钱包与目标集合，并在认证后重新核对状态；平台仅回报真实认证终态。
    fn authorize_add_accounts(
        &self,
        provisioning_operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, ()>;

    /// 仅新建/导入钱包在取得 provisioning 后调用；同一 generation 只允许原创建操作初始化。
    /// 永久退休的 generation 不能复活；追加账户不得调用本方法。
    fn ensure_wallet_key(
        &self,
        provisioning_operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, ()>;

    /// 使用既有活动密钥，以完整 SecretRef 作为 AAD 保护秘密；成功后输入缓冲区结束生命周期。
    /// Core 在封装前后核对本次 provisioning 对账户秘密的所有权；平台在持久锁内核对
    /// generation 与物理钥仍有效。缺钥或已退休必须失败，本方法不得初始化或重建密钥。
    fn seal(
        &self,
        provisioning_operation_id: [u8; 16],
        secret_ref: SecretRef,
        secret: SecretBuffer,
    ) -> ContractFuture<'_, EncryptedSecretEnvelope>;

    /// 解锁后的秘密只返回 Rust `SecretBuffer`，后续绑定层不得导出它。
    fn open(
        &self,
        secret_ref: SecretRef,
        envelope: EncryptedSecretEnvelope,
    ) -> ContractFuture<'_, SecretBuffer>;

    /// 检查同一钱包索引全部实际物理钥，不因代际退休就忽略尚未删除的钥。
    /// 只返回存在性，不解锁/导出钥；无法完整查询时必须报错，不能猜测不存在。
    fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool>;

    fn has_wallet_key(
        &self,
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, bool>;

    /// 删除必须幂等，并持久写入 generation 退休墓碑；只有整钱包删除或已取得所有权的
    /// 补偿计划可以调用。墓碑必须先于返回成功落盘，使旧 `seal` 永远不能复活密钥。
    fn delete_wallet_key(
        &self,
        cleanup_operation_id: [u8; 16],
        wallet_index: u32,
        generation: VaultGeneration,
    ) -> ContractFuture<'_, ()>;
}

use crate::error::EngineError;

pub(crate) async fn require_secure_device(vault: &dyn SecretVault) -> Result<(), EngineError> {
    match vault.availability().await? {
        VaultAvailability::Available => Ok(()),
        VaultAvailability::NoStrongUserAuthentication => Err(EngineError::contract(
            ContractErrorCode::AuthenticationRequired,
            "设备没有可用的强用户认证",
        )),
        VaultAvailability::Unsupported => Err(EngineError::contract(
            ContractErrorCode::Unsupported,
            "当前设备不支持 CitizenSDK 系统金库",
        )),
        VaultAvailability::Unavailable => Err(EngineError::contract(
            ContractErrorCode::Unavailable,
            "当前设备系统金库暂不可用",
        )),
    }
}

#[cfg(test)]
mod tests {
    //! SecretBuffer、同步sr25519函数与SecretVault的隔离合同。

    use std::collections::HashSet;
    use std::future::Future;
    use std::sync::Mutex;
    use std::task::Context;
    use std::task::Poll;
    use std::task::Waker;

    use crate::chain::AccountId32;

    use crate::ContractFuture;
    use crate::error::ContractResult;
    
    use crate::wallet::vault::EncryptedSecretEnvelope;
    use crate::wallet::vault::Hash32Bytes;
    use crate::wallet::vault::SecretBuffer;
    use crate::wallet::vault::SecretOwner;
    use crate::wallet::vault::SecretRef;
    use crate::wallet::vault::SecretVault;

    use crate::wallet::vault::VaultAvailability;
    use crate::wallet::vault::VaultGeneration;
    use crate::sign::SR25519_SIGNING_CONTEXT;

    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = std::pin::pin!(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn value_or_panic<T>(result: ContractResult<T>) -> T {
        match result {
            Ok(value) => value,
            Err(error) => panic!("合同调用失败: {error}"),
        }
    }

    #[derive(Default)]
    struct FakeVault {
        keys: Mutex<HashSet<(u32, VaultGeneration)>>,
        query_error: Mutex<Option<crate::error::ContractErrorCode>>,
    }

    impl SecretVault for FakeVault {
        fn authorize_add_accounts(
            &self,
            _: [u8; 16],
            _: u32,
            _: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            panic!("此夹具不得执行追加认证")
        }
        fn ensure_wallet_key(
            &self,
            _: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            Box::pin(async move {
                self.keys
                    .lock()
                    .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                    .insert((wallet_index, generation));
                Ok(())
            })
        }
        fn has_any_wallet_key(&self, wallet_index: u32) -> ContractFuture<'_, bool> {
            Box::pin(async move {
                if let Some(code) = *self
                    .query_error
                    .lock()
                    .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                {
                    return Err(crate::error::ContractError::new(
                        code,
                        "合成金库查询失败",
                    ));
                }
                Ok(self
                    .keys
                    .lock()
                    .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                    .iter()
                    .any(|(index, _)| *index == wallet_index))
            })
        }

        fn availability(&self) -> ContractFuture<'_, VaultAvailability> {
            Box::pin(async { Ok(VaultAvailability::Available) })
        }

        fn seal(
            &self,
            _provisioning_operation_id: [u8; 16],
            secret_ref: SecretRef,
            secret: SecretBuffer,
        ) -> ContractFuture<'_, EncryptedSecretEnvelope> {
            Box::pin(async move {
                if !self
                    .has_wallet_key(secret_ref.wallet_index(), secret_ref.generation())
                    .await?
                {
                    return Err(crate::error::ContractError::new(
                        crate::error::ContractErrorCode::KeyInvalidated,
                        "合成密钥缺失",
                    ));
                }
                let ciphertext =
                    secret.with_secret(|bytes| bytes.iter().map(|byte| *byte ^ 0xaa).collect());
                EncryptedSecretEnvelope::try_new(1, Hash32Bytes::from_bytes([3; 32]), ciphertext)
            })
        }

        fn open(
            &self,
            _secret_ref: SecretRef,
            envelope: EncryptedSecretEnvelope,
        ) -> ContractFuture<'_, SecretBuffer> {
            Box::pin(async move {
                let plaintext = envelope
                    .ciphertext()
                    .iter()
                    .map(|byte| *byte ^ 0xaa)
                    .collect();
                SecretBuffer::try_new(plaintext)
            })
        }

        fn has_wallet_key(
            &self,
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, bool> {
            Box::pin(async move {
                Ok(self
                    .keys
                    .lock()
                    .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                    .contains(&(wallet_index, generation)))
            })
        }

        fn delete_wallet_key(
            &self,
            _cleanup_operation_id: [u8; 16],
            wallet_index: u32,
            generation: VaultGeneration,
        ) -> ContractFuture<'_, ()> {
            Box::pin(async move {
                self.keys
                    .lock()
                    .unwrap_or_else(|_| panic!("合成测试锁不可用"))
                    .remove(&(wallet_index, generation));
                Ok(())
            })
        }
    }

    #[test]
    fn secret_debug_is_redacted_and_direct_access_is_scoped_to_rust_closure() {
        let secret = value_or_panic(SecretBuffer::try_new(b"secret-never-print".to_vec()));
        let debug = format!("{secret:?}");
        assert_eq!(debug, "SecretBuffer([REDACTED])");
        assert!(!debug.contains("secret-never-print"));
        assert_eq!(secret.with_secret(<[u8]>::len), 18);
    }

    #[test]
    fn vault_secret_is_borrowed_only_by_real_substrate_crypto() {
        assert_eq!(SR25519_SIGNING_CONTEXT, b"substrate");

        let vault: Box<dyn SecretVault> = Box::new(FakeVault::default());
        let generation = VaultGeneration::from_bytes([1; 16]);
        let secret_ref = SecretRef::account_mini_secret(
            0,
            generation,
            SecretOwner::from_bytes([2; 16]),
            AccountId32::from_bytes([4; 32]),
        );

        assert_eq!(
            value_or_panic(block_on(vault.availability())),
            VaultAvailability::Available
        );
        let secret = value_or_panic(SecretBuffer::try_new(vec![7; 32]));
        value_or_panic(block_on(vault.ensure_wallet_key([9; 16], 0, generation)));
        let envelope = value_or_panic(block_on(vault.seal([9; 16], secret_ref, secret)));
        let unlocked = value_or_panic(block_on(vault.open(secret_ref, envelope)));
        let public_key = value_or_panic(crate::sign::public_key(&unlocked));
        let signature = value_or_panic(crate::sign::sign(&unlocked, b"payload".to_vec()));
        assert!(value_or_panic(crate::sign::verify(
            public_key,
            b"payload".to_vec(),
            signature,
        )));
    }

    #[test]
    fn wallet_key_presence_covers_all_generations_and_propagates_query_failure() {
        use crate::error::ContractErrorCode;
        let vault = FakeVault::default();
        let first = VaultGeneration::from_bytes([1; 16]);
        let second = VaultGeneration::from_bytes([2; 16]);
        assert!(!value_or_panic(block_on(vault.has_any_wallet_key(7))));
        vault
            .keys
            .lock()
            .unwrap_or_else(|_| panic!("合成测试锁不可用"))
            .extend([(7, first), (7, second), (u32::MAX, first)]);
        assert!(value_or_panic(block_on(vault.has_any_wallet_key(7))));
        assert!(!value_or_panic(block_on(vault.has_any_wallet_key(8))));
        value_or_panic(block_on(vault.delete_wallet_key([3; 16], 7, first)));
        assert!(value_or_panic(block_on(vault.has_any_wallet_key(7))));
        value_or_panic(block_on(vault.delete_wallet_key([4; 16], 7, second)));
        assert!(!value_or_panic(block_on(vault.has_any_wallet_key(7))));
        assert!(value_or_panic(block_on(vault.has_any_wallet_key(u32::MAX))));
        for code in [
            ContractErrorCode::Unsupported,
            ContractErrorCode::PermissionDenied,
            ContractErrorCode::AuthenticationCancelled,
        ] {
            *vault
                .query_error
                .lock()
                .unwrap_or_else(|_| panic!("合成测试锁不可用")) = Some(code);
            assert!(block_on(vault.has_any_wallet_key(7)).is_err());
        }
    }
}
