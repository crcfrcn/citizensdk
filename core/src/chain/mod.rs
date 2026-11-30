//! 定义链身份、准确区块、账户和验证型客户端契约。 / Define chain identity, accurate blocks, accounts and verified client contracts.

#![forbid(unsafe_code)]

// 带验证语义的 CitizenChain 客户端合同。 / CitizenChain client contract with verification semantics.

use std::fmt;
use std::sync::Arc;

use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::ContractFuture;
use crate::error::ContractResult;
use crate::ContractStream;
use crate::transaction::ExtrinsicWatchEvent;
use crate::transaction::SignedExtrinsic;
use crate::transaction::SubmittedExtrinsic;

/// 单次 finalized ancestry/history 请求允许的最大连续块数；Engine 与 provider 共用本常量。 / The maximum number of consecutive blocks allowed by a single finalized ancestry/history request; Engine and provider share this constant.
pub const MAX_FINALIZED_BLOCKS_PER_BATCH: u64 = 120;
/// 在提供程序分配或主机投影之前，公共精确块读取是有限制的。 / Public exact-block reads are bounded before provider allocation or host projection.
pub const MAX_STORAGE_KEY_BYTES: usize = 4 * 1024;
pub const MAX_STORAGE_BATCH_KEYS: usize = 1024;
pub const MAX_STORAGE_BATCH_KEY_BYTES: usize = 1024 * 1024;
pub const MAX_STORAGE_KEYS_PAGE_LIMIT: u32 = 1000;
pub const MAX_STORAGE_KEYS_PAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_RUNTIME_API_METHOD_BYTES: usize = 128;
pub const MAX_RUNTIME_API_ARGUMENT_BYTES: usize = 1024 * 1024;
pub const MAX_RUNTIME_API_OUTPUT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_HEADER_DIGEST_BYTES: usize = 1024 * 1024;
pub const MAX_RUNTIME_METADATA_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_BLOCK_BODY_EXTRINSICS: usize = 16 * 1024;
pub const MAX_BLOCK_BODY_BYTES: usize = 64 * 1024 * 1024;
/// 验证 finalized 闭区间并返回安全的本机元素数量。 / Verify the finalized closed interval and return the number of secure native elements.
///
/// 本函数必须在网络访问和结果集合分配前调用；121 块、反向区间及长度算术溢出均失败。 / This function must be called before network access and result set allocation; 121 blocks, inverse intervals and length arithmetic overflows all fail.
pub fn validated_finalized_block_range_len(
    start_number: u64,
    end_number: u64,
) -> ContractResult<usize> {
    if start_number > end_number {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "finalized 块闭区间起点不能高于终点",
        ));
    }
    let length = end_number
        .checked_sub(start_number)
        .and_then(|distance| distance.checked_add(1))
        .ok_or_else(|| {
            ContractError::new(
                ContractErrorCode::InvalidArgument,
                "finalized 块闭区间长度溢出",
            )
        })?;
    if length > MAX_FINALIZED_BLOCKS_PER_BATCH {
        return Err(ContractError::new(
            ContractErrorCode::InvalidArgument,
            "finalized 块闭区间不能超过 120 块",
        ));
    }
    usize::try_from(length).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidArgument,
            "finalized 块闭区间超过平台容量",
        )
    })
}

/// 32 字节链哈希。区块哈希、genesis hash 和 extrinsic hash 共享字节宽度，调用处仍须 / 32-byte chain hash. Block hash, genesis hash and extrinsic hash share the byte width, and the call must still
/// 通过字段名保持业务语义，不允许从可变长度文本猜测。 / Maintain business semantics through field names, and guessing from variable-length text is not allowed.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Hash32([u8; 32]);

impl Hash32 {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub const fn into_bytes(self) -> [u8; 32] {
        self.0
    }
}

impl fmt::Debug for Hash32 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Hash32").field(&self.0).finish()
    }
}

/// CitizenChain AccountId32；与字符串形式的 CC58 展示地址分离。 / CitizenChain AccountId32; separated from the CC58 display address in string form.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AccountId32([u8; 32]);

impl AccountId32 {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub const fn into_bytes(self) -> [u8; 32] {
        self.0
    }
}

impl std::str::FromStr for AccountId32 {
    type Err = ContractError;

    fn from_str(value: &str) -> ContractResult<Self> {
        let invalid = || {
            ContractError::new(
                ContractErrorCode::InvalidArgument,
                "AccountId 必须是小写 0x 加 64 位十六进制",
            )
        };
        let text = value.strip_prefix("0x").ok_or_else(invalid)?;
        if text.len() != 64 || text.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Err(invalid());
        }
        let mut bytes = [0; 32];
        hex::decode_to_slice(text, &mut bytes).map_err(|_| invalid())?;
        Ok(Self::from_bytes(bytes))
    }
}

impl fmt::Display for AccountId32 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("0x")?;
        for byte in self.as_bytes() {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// provider 已核对出的块语义；不能把 best 口头当成 finalized。 / The block semantics that provider has checked; best cannot be verbally regarded as finalized.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockFinality {
    Best,
    Finalized,
}

/// 带哈希、高度和验证语义的准确块引用。 / Accurate block references with hash, height and verification semantics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VerifiedBlockRef {
    hash: Hash32,
    number: u64,
    finality: BlockFinality,
}

impl VerifiedBlockRef {
    pub const fn best(hash: Hash32, number: u64) -> Self {
        Self {
            hash,
            number,
            finality: BlockFinality::Best,
        }
    }

    pub const fn finalized(hash: Hash32, number: u64) -> Self {
        Self {
            hash,
            number,
            finality: BlockFinality::Finalized,
        }
    }

    pub const fn hash(&self) -> Hash32 {
        self.hash
    }

    pub const fn number(&self) -> u64 {
        self.number
    }

    pub const fn finality(&self) -> BlockFinality {
        self.finality
    }

    pub const fn is_finalized(&self) -> bool {
        matches!(self.finality, BlockFinality::Finalized)
    }

    pub fn require_finalized(self) -> ContractResult<FinalizedBlockRef> {
        FinalizedBlockRef::try_from(self)
    }
}

/// 编译期强制 finalized-only 调用不能接收 best 块。 / The compilation period forced finalized-only call cannot receive the best block.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinalizedBlockRef(VerifiedBlockRef);

impl FinalizedBlockRef {
    pub const fn from_parts(hash: Hash32, number: u64) -> Self {
        Self(VerifiedBlockRef::finalized(hash, number))
    }

    pub const fn verified(self) -> VerifiedBlockRef {
        self.0
    }

    pub const fn hash(self) -> Hash32 {
        self.0.hash()
    }

    pub const fn number(self) -> u64 {
        self.0.number()
    }
}

impl TryFrom<VerifiedBlockRef> for FinalizedBlockRef {
    type Error = ContractError;

    fn try_from(value: VerifiedBlockRef) -> Result<Self, Self::Error> {
        if value.is_finalized() {
            Ok(Self(value))
        } else {
            Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "finalized-only 操作拒绝 best 块引用",
            ))
        }
    }
}

impl From<FinalizedBlockRef> for VerifiedBlockRef {
    fn from(value: FinalizedBlockRef) -> Self {
        value.verified()
    }
}

/// 来自同一运行的轻型客户端实例的一个类型快照。 / One typed snapshot from the same running light-client instance.
///
/// 同行和进步事实永远不会产生最终性：两个区块引用都已经 由提供商验证，调用方必须使用 `is_usable`，而不是从 同伴计数或身高运动。
/// Peer and progress facts never manufacture finality: both block references were already
/// verified by the provider, and callers must use `is_usable` rather than infer readiness from
/// peer count or height movement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChainSyncStatus {
    peer_count: u64,
    is_syncing: bool,
    is_usable: bool,
    best: VerifiedBlockRef,
    finalized: FinalizedBlockRef,
}

impl ChainSyncStatus {
    pub fn try_new(
        peer_count: u64,
        is_syncing: bool,
        is_usable: bool,
        best: VerifiedBlockRef,
        finalized: FinalizedBlockRef,
    ) -> ContractResult<Self> {
        if best.finality() != BlockFinality::Best {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "同步状态的 best 块必须具有 best finality",
            ));
        }
        if finalized.number() > best.number() {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "同步状态的 finalized 高度不能超过 best 高度",
            ));
        }
        Ok(Self {
            peer_count,
            is_syncing,
            is_usable,
            best,
            finalized,
        })
    }

    pub const fn peer_count(self) -> u64 {
        self.peer_count
    }

    pub const fn is_syncing(self) -> bool {
        self.is_syncing
    }

    pub const fn is_usable(self) -> bool {
        self.is_usable
    }

    pub const fn best(self) -> VerifiedBlockRef {
        self.best
    }

    pub const fn finalized(self) -> FinalizedBlockRef {
        self.finalized
    }
}

/// 标题字段从一个精确的提供商验证块中解码。 / Header fields decoded from one exact provider-verified block.
///
/// `digest`是标题摘要的完整SCALE编码（紧凑的日志计数，然后是 编码的DigestItems）。 它仍然是一个链级不透明值，永远不会被解释为 申请事件。
/// `digest` is the complete SCALE encoding of the header Digest (compact log count followed by
/// the encoded DigestItems). It remains a chain-level opaque value and is never interpreted as an
/// application event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedBlockHeader {
    block: VerifiedBlockRef,
    parent_hash: Hash32,
    state_root: Hash32,
    extrinsics_root: Hash32,
    digest: Vec<u8>,
}

impl VerifiedBlockHeader {
    pub fn try_new(
        block: VerifiedBlockRef,
        parent_hash: Hash32,
        state_root: Hash32,
        extrinsics_root: Hash32,
        digest: Vec<u8>,
    ) -> ContractResult<Self> {
        if digest.len() > MAX_HEADER_DIGEST_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "block header digest 超过 1 MiB",
            ));
        }
        Ok(Self {
            block,
            parent_hash,
            state_root,
            extrinsics_root,
            digest,
        })
    }

    pub const fn block(&self) -> VerifiedBlockRef {
        self.block
    }

    pub const fn parent_hash(&self) -> Hash32 {
        self.parent_hash
    }

    pub const fn state_root(&self) -> Hash32 {
        self.state_root
    }

    pub const fn extrinsics_root(&self) -> Hash32 {
        self.extrinsics_root
    }

    pub fn digest(&self) -> &[u8] {
        &self.digest
    }
}

/// 不透明从一个精确的提供商验证块中订购外在。 / Opaque ordered extrinsics from one exact provider-verified block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedBlockBody {
    block: VerifiedBlockRef,
    extrinsics: Vec<Vec<u8>>,
}

impl VerifiedBlockBody {
    pub fn try_new(block: VerifiedBlockRef, extrinsics: Vec<Vec<u8>>) -> ContractResult<Self> {
        if extrinsics.len() > MAX_BLOCK_BODY_EXTRINSICS {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "block body extrinsic 数量超过 16384",
            ));
        }
        let total = extrinsics.iter().try_fold(0_usize, |total, value| {
            if value.is_empty() {
                return Err(ContractError::new(
                    ContractErrorCode::Integrity,
                    "block body 包含空 extrinsic",
                ));
            }
            total.checked_add(value.len()).ok_or_else(|| {
                ContractError::new(ContractErrorCode::Integrity, "block body 长度溢出")
            })
        })?;
        if total > MAX_BLOCK_BODY_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::Integrity,
                "block body 超过 64 MiB",
            ));
        }
        Ok(Self { block, extrinsics })
    }

    pub const fn block(&self) -> VerifiedBlockRef {
        self.block
    }

    pub fn extrinsics(&self) -> &[Vec<u8>] {
        &self.extrinsics
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeVersion {
    spec_version: u32,
    transaction_version: u32,
}

impl RuntimeVersion {
    pub const fn new(spec_version: u32, transaction_version: u32) -> Self {
        Self {
            spec_version,
            transaction_version,
        }
    }

    pub const fn spec_version(self) -> u32 {
        self.spec_version
    }

    pub const fn transaction_version(self) -> u32 {
        self.transaction_version
    }
}

/// 同一准确块上的runtime version与不可变共享metadata；克隆不复制完整字节。 / Runtime version on the same accurate block shares metadata with immutable; clone does not copy the full byte.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeContext {
    block: VerifiedBlockRef,
    version: RuntimeVersion,
    metadata: Arc<[u8]>,
}

impl RuntimeContext {
    pub fn try_new(
        block: VerifiedBlockRef,
        version: RuntimeVersion,
        metadata: Vec<u8>,
    ) -> ContractResult<Self> {
        if metadata.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "runtime metadata 不能为空",
            ));
        }
        if metadata.len() > MAX_RUNTIME_METADATA_BYTES {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "runtime metadata 超过 64 MiB",
            ));
        }
        Ok(Self {
            block,
            version,
            metadata: metadata.into(),
        })
    }

    pub const fn block(&self) -> VerifiedBlockRef {
        self.block
    }

    pub const fn version(&self) -> RuntimeVersion {
        self.version
    }

    pub fn metadata(&self) -> &[u8] {
        &self.metadata
    }
}

/// 一条链的不可混淆身份。 / The identity of a chain cannot be confused.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainIdentity {
    chain_id: String,
    protocol_id: String,
    genesis_hash: Hash32,
}

impl ChainIdentity {
    pub fn try_new(
        chain_id: impl Into<String>,
        protocol_id: impl Into<String>,
        genesis_hash: Hash32,
    ) -> ContractResult<Self> {
        let chain_id = chain_id.into();
        let protocol_id = protocol_id.into();
        if chain_id.trim().is_empty() || protocol_id.trim().is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "chain_id 与 protocol_id 不能为空",
            ));
        }
        Ok(Self {
            chain_id,
            protocol_id,
            genesis_hash,
        })
    }

    pub fn chain_id(&self) -> &str {
        &self.chain_id
    }

    pub fn protocol_id(&self) -> &str {
        &self.protocol_id
    }

    pub const fn genesis_hash(&self) -> Hash32 {
        self.genesis_hash
    }
}

/// provider 导出的轻节点数据库信封；只含公开链状态，不含钱包或秘密。 / The light node database envelope exported by the provider; only contains the public chain status, not the wallet or secret.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportedChainState {
    identity: ChainIdentity,
    format_version: u32,
    finalized: FinalizedBlockRef,
    database: Vec<u8>,
}

impl ExportedChainState {
    pub fn try_new(
        identity: ChainIdentity,
        format_version: u32,
        finalized: FinalizedBlockRef,
        database: Vec<u8>,
    ) -> ContractResult<Self> {
        if format_version == 0 || database.is_empty() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "链状态格式版本和数据库正文必须有效",
            ));
        }
        Ok(Self {
            identity,
            format_version,
            finalized,
            database,
        })
    }

    pub const fn format_version(&self) -> u32 {
        self.format_version
    }

    pub fn identity(&self) -> &ChainIdentity {
        &self.identity
    }

    pub const fn finalized(&self) -> FinalizedBlockRef {
        self.finalized
    }

    pub fn database(&self) -> &[u8] {
        &self.database
    }

    pub fn into_database(self) -> Vec<u8> {
        self.database
    }
}

/// provider 接受导入后的回执；Engine 仍须在调用前独立完成全部门禁。 / The provider returns a receipt after accepting an import; Engine must still independently enforce all checks before the call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StateImportReceipt {
    finalized: FinalizedBlockRef,
}

impl StateImportReceipt {
    pub const fn new(finalized: FinalizedBlockRef) -> Self {
        Self { finalized }
    }

    pub const fn finalized(self) -> FinalizedBlockRef {
        self.finalized
    }
}

/// 经过验证语义收口的链客户端；不得增加任意 JSON-RPC 公共入口。 / Chain client with verified semantics; do not add an arbitrary public JSON-RPC entry point.
pub trait VerifiedChainClient: Send + Sync {
    fn identity(&self) -> ContractFuture<'_, ChainIdentity>;

    fn get_best_head(&self) -> ContractFuture<'_, VerifiedBlockRef>;

    fn get_finalized_head(&self) -> ContractFuture<'_, FinalizedBlockRef>;

    /// 从正在运行的经过验证的提供商处返回一个内部一致的状态快照。 / Return one internally consistent status snapshot from the running verified provider.
    fn get_sync_status(&self) -> ContractFuture<'_, ChainSyncStatus> {
        Box::pin(async {
            Err(ContractError::new(
                ContractErrorCode::Unsupported,
                "provider does not expose typed sync status",
            ))
        })
    }

    /// 通知只表示 provider 已验证的 finalized 快照变化；不得把未验证 RPC 头当作证明。 / The notification only indicates the finalized snapshot changes that the provider has verified; the unverified RPC header shall not be used as proof.
    /// 未提供订阅的组合明确失败一次后结束，不以轮询伪装订阅。 / The combination that does not provide subscriptions ends after a clear failure, and does not disguise the subscription with polling.
    fn subscribe_finalized_heads(&self) -> ContractStream<'_, FinalizedBlockRef> {
        struct Unsupported(bool);
        impl futures_core::Stream for Unsupported {
            type Item = crate::error::ContractResult<FinalizedBlockRef>;
            fn poll_next(
                mut self: std::pin::Pin<&mut Self>,
                _: &mut std::task::Context<'_>,
            ) -> std::task::Poll<Option<Self::Item>> {
                std::task::Poll::Ready(if std::mem::replace(&mut self.0, false) {
                    Some(Err(ContractError::new(
                        ContractErrorCode::Unsupported,
                        "provider does not support finalized subscriptions",
                    )))
                } else {
                    None
                })
            }
        }
        Box::pin(Unsupported(true))
    }

    /// 读取一个准确 finalized 块上的有界 storage key 页面。 / Read the bounded storage key page on an accurate finalized block.
    ///
    /// prefix/start key 都是 opaque 字节；provider 不解释业务 storage，也不得把本方法 / Prefix/start key are both opaque bytes; provider does not explain business storage, and must not use this method
    /// 扩展为任意 RPC。默认实现明确拒绝，不以扫描或逐 key 查询伪装分页能力。 / Expand to any RPC. By default, it is clearly rejected, and the paging ability is not disguised by scanning or querying by key.
    fn get_storage_keys_paged(
        &self,
        _block: FinalizedBlockRef,
        _prefix: Vec<u8>,
        _start_key: Option<Vec<u8>>,
        _limit: u32,
    ) -> ContractFuture<'_, Vec<Vec<u8>>> {
        Box::pin(async {
            Err(ContractError::new(
                ContractErrorCode::Unsupported,
                "provider does not expose storage keys paging",
            ))
        })
    }

    /// 在一个 provider-verified 准确块上执行有界 Runtime API。 / Execute bounded Runtime API on a provider-verified accurate block.
    ///
    /// method 和 arguments 对 SDK 保持 opaque；业务方法、参数与返回解码属于调用 App。 / Method and arguments keep opaque to SDK; business methods, parameters and return decoding belong to the call App.
    fn call_runtime_api(
        &self,
        _block: VerifiedBlockRef,
        _method: String,
        _arguments: Vec<u8>,
    ) -> ContractFuture<'_, Vec<u8>> {
        Box::pin(async {
            Err(ContractError::new(
                ContractErrorCode::Unsupported,
                "provider does not expose runtime API calls",
            ))
        })
    }

    /// 解析一个高度在当前 verified finalized 上界内的 canonical finalized 块。 / Analyze a canonical finalized block that is high in the upper bounds of the current verified finalized.
    ///
    /// 生产 provider 必须先读取 verified finalized 上界，再解析目标高度的 canonical hash； / The production provider must first read the verified finalized upper bound, and then parse the canonical hash of the target height;
    /// 不得先读 hash、再用稍后的头部采样补写 finality。默认实现只返回它能直接证明的当前 / Do not read the hash first, and then use the head sample later to make up the finality. The default implementation only returns the current that it can directly prove.
    /// finalized head：历史高度和未来高度均失败关闭，绝不为未知高度伪造 hash。 / Finalized head: both historical height and future height fail to close, and never forge hash for unknown heights.
    fn get_finalized_block_at(&self, number: u64) -> ContractFuture<'_, FinalizedBlockRef> {
        Box::pin(async move {
            let upper = self.get_finalized_head().await?;
            if upper.number() == number {
                Ok(upper)
            } else {
                Err(ContractError::new(
                    ContractErrorCode::NotFound,
                    "默认 provider 不能证明目标高度的 finalized canonical hash",
                ))
            }
        })
    }

    /// 按高度升序解析一个闭区间内的 canonical finalized 块。 / Analyze a canonical finalized block in a closed interval in ascending order of height.
    ///
    /// 生产 provider 应从一次准确 verified finalized 锚完成整段 ancestry 验证，避免每个 / The production provider should complete the whole ancestry verification from an accurate verified finalized anchor to avoid each
    /// 高度分别从链头回溯形成 O(n²)。默认实现仅逐项委托强类型单块入口，安全但不承诺 / The height is traced back from the chain head to form O(n²). By default, only one-by-item entrusting strong type single-block entry, which is safe but not committed.
    /// 历史解析能力；空区间以参数错误失败，绝不返回部分结果。 / Historical analysis ability; empty intervals fail with parameter errors and never return some results.
    fn get_finalized_blocks_at(
        &self,
        start_number: u64,
        end_number: u64,
    ) -> ContractFuture<'_, Vec<FinalizedBlockRef>> {
        Box::pin(async move {
            let expected_len = validated_finalized_block_range_len(start_number, end_number)?;

            let mut blocks = Vec::with_capacity(expected_len);
            let mut number = start_number;
            loop {
                let block = self.get_finalized_block_at(number).await?;
                if block.number() != number {
                    return Err(ContractError::new(
                        ContractErrorCode::Integrity,
                        "provider 返回的 finalized 块高度偏离请求顺序",
                    ));
                }
                blocks.push(block);
                if number == end_number {
                    break;
                }
                number = number.checked_add(1).ok_or_else(|| {
                    ContractError::new(
                        ContractErrorCode::InvalidArgument,
                        "finalized 块闭区间高度溢出",
                    )
                })?;
            }
            Ok(blocks)
        })
    }

    /// 把不受信任的 hash/height 解析为 provider 已证明位于 finalized canonical 链上的块。 / Parse the untrusted hash/height into a block that provider has been proven to be located on the finalized canonical chain.
    ///
    /// 生产 provider 必须支持历史 finalized 块；默认实现只安全接受当前 finalized head，供 / The production provider must support the historical finalized block; the default implementation only safely accepts the current finalized head, for
    /// 最小只读 provider 使用。Engine 不得把宿主传入的 `finality` 位当成证明。 / The minimum read-only provider is used. Engine shall not take the `finality` bit passed by the host as proof.
    fn resolve_finalized_block(
        &self,
        hash: Hash32,
        number: u64,
    ) -> ContractFuture<'_, FinalizedBlockRef> {
        Box::pin(async move {
            let canonical = self.get_finalized_block_at(number).await?;
            if canonical.hash() == hash {
                Ok(canonical)
            } else {
                Err(ContractError::new(
                    ContractErrorCode::Conflict,
                    "目标 hash 不是该高度的 finalized canonical hash",
                ))
            }
        })
    }

    fn get_storage_at(
        &self,
        block: VerifiedBlockRef,
        key: Vec<u8>,
    ) -> ContractFuture<'_, Option<Vec<u8>>>;

    fn get_storage_batch_at(
        &self,
        block: VerifiedBlockRef,
        keys: Vec<Vec<u8>>,
    ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>>;

    /// finalized-only 强类型读取；余额、历史和不可逆事实必须使用该入口。 / Finalized-only strong type reading; balance, history and irreversible facts must use this entrance.
    fn get_finalized_storage_at(
        &self,
        block: FinalizedBlockRef,
        key: Vec<u8>,
    ) -> ContractFuture<'_, Option<Vec<u8>>> {
        self.get_storage_at(block.into(), key)
    }

    /// finalized-only 批量读取，返回顺序必须与输入 key 完全一致。 / Finalized-only batch reading, the return order must be exactly the same as the input key.
    fn get_finalized_storage_batch_at(
        &self,
        block: FinalizedBlockRef,
        keys: Vec<Vec<u8>>,
    ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>> {
        self.get_storage_batch_at(block.into(), keys)
    }

    fn get_runtime_context_at(&self, block: VerifiedBlockRef)
        -> ContractFuture<'_, RuntimeContext>;

    /// 返回确切请求块的标题字段。 提供商必须重新验证冻结 身份，不得从无关的移动头脑中回答。
    /// Return header fields for the exact requested block. Providers must revalidate the block
    /// identity and must not answer from an unrelated moving head.
    fn get_block_header_at(
        &self,
        _block: VerifiedBlockRef,
    ) -> ContractFuture<'_, VerifiedBlockHeader> {
        Box::pin(async {
            Err(ContractError::new(
                ContractErrorCode::Unsupported,
                "provider does not expose verified block headers",
            ))
        })
    }

    fn get_finalized_runtime_context_at(
        &self,
        block: FinalizedBlockRef,
    ) -> ContractFuture<'_, RuntimeContext> {
        self.get_runtime_context_at(block.into())
    }

    /// 读取目标块完整 extrinsic 字节，供 Engine 按完整哈希定位准确 index。 / Read the complete extrinsic byte of the target block for the Engine to locate the accurate index according to the complete hash.
    fn get_block_extrinsics_at(&self, block: VerifiedBlockRef) -> ContractFuture<'_, Vec<Vec<u8>>>;

    fn get_block_body_at(&self, block: VerifiedBlockRef) -> ContractFuture<'_, VerifiedBlockBody> {
        Box::pin(async move {
            let extrinsics = self.get_block_extrinsics_at(block).await?;
            VerifiedBlockBody::try_new(block, extrinsics)
        })
    }

    fn get_finalized_block_extrinsics_at(
        &self,
        block: FinalizedBlockRef,
    ) -> ContractFuture<'_, Vec<Vec<u8>>> {
        self.get_block_extrinsics_at(block.into())
    }

    /// 节点接收只返回提交事实，不代表入块、finalized 或 runtime 执行成功。 / The node reception only returns the submission fact, which does not mean that the block, finalized or runtime execution is successful.
    fn submit_extrinsic(
        &self,
        extrinsic: SignedExtrinsic,
    ) -> ContractFuture<'_, SubmittedExtrinsic>;

    /// watch 事件的块锚必须携带 provider 已核对的 `VerifiedBlockRef`。 / The block anchor of the watch event must carry the `VerifiedBlockRef` checked by the provider.
    fn watch_extrinsic(
        &self,
        extrinsic: SignedExtrinsic,
    ) -> ContractStream<'_, ExtrinsicWatchEvent>;

    fn export_state(&self) -> ContractFuture<'_, ExportedChainState>;

    /// 只允许在 provider 启动前调用。Engine 仍须先核对身份、格式、finalized 与非倒退。 / It is only allowed to call before the provider starts. Engine still needs to check the identity, format, finalized and non-regression.
    fn import_state(&self, state: ExportedChainState) -> ContractFuture<'_, StateImportReceipt>;
}
#[cfg(test)]
mod finalized_block_range_tests {
    //! 验证最终块范围的数量、顺序和溢出边界。 / Verify the quantity, order and overflow boundary of the final block range.

    use super::*;

    #[test]
    fn range_limit_accepts_120_and_rejects_121_reverse_and_overflow() {
        assert_eq!(validated_finalized_block_range_len(1, 120).ok(), Some(120));
        assert!(validated_finalized_block_range_len(1, 121).is_err());
        assert!(validated_finalized_block_range_len(2, 1).is_err());
        assert!(validated_finalized_block_range_len(0, u64::MAX).is_err());
    }
}

/// Substrate `Perbill` 的固定分母。 / Substrate the fixed denominator of `Perbill`.
pub const PERBILL_DENOMINATOR: u128 = 1_000_000_000;

/// 在一个准确 finalized 块解码出的账户余额，单位均为 CitizenChain 整数分。 / The account balance decoded in an accurate finalized block is all CitizenChain integer points.
///
/// `free + reserved` 必须仍能由 u128 精确表示；合同层不会静默回绕或饱和一份链上事实。 / `free + reserved` must still be able to be accurately represented by u128; the contract layer will not silently go back or saturated a fact on the chain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinalizedAccountBalance {
    block: FinalizedBlockRef,
    account_id: AccountId32,
    free_fen: u128,
    reserved_fen: u128,
    total_fen: u128,
}

impl FinalizedAccountBalance {
    pub fn try_new(
        identity: &ChainIdentity,
        block: FinalizedBlockRef,
        account_id: AccountId32,
        free_fen: u128,
        reserved_fen: u128,
    ) -> ContractResult<Self> {
        require_registered_identity(identity)?;
        let total_fen = free_fen.checked_add(reserved_fen).ok_or_else(|| {
            ContractError::new(
                ContractErrorCode::Integrity,
                "账户 free 与 reserved 相加超出 u128，拒绝构造余额事实",
            )
        })?;
        Ok(Self {
            block,
            account_id,
            free_fen,
            reserved_fen,
            total_fen,
        })
    }

    pub const fn block(self) -> FinalizedBlockRef {
        self.block
    }

    pub const fn account_id(self) -> AccountId32 {
        self.account_id
    }

    pub const fn free_fen(self) -> u128 {
        self.free_fen
    }

    pub const fn reserved_fen(self) -> u128 {
        self.reserved_fen
    }

    pub const fn total_fen(self) -> u128 {
        self.total_fen
    }
}

/// 在一个准确 best 块取得的账户 Runtime nonce。 / Runtime nonce of the account obtained in an accurate best block.
///
/// 交易构造必须把本对象与同一 best 块的 [`crate::chain::RuntimeContext`] 配对，不能把不同时刻 / The transaction structure must pair this object with the [`crate::chain::RuntimeContext`] of the same best block, and different moments cannot be
/// 的 nonce、metadata 和 runtime version 拼成一笔交易。本对象只表达链上 Runtime / Nonce, metadata and runtime version are put together into a transaction. This object only expresses Runtime on the chain.
/// 已确认值，不冒充宿主或本机交易池的并发预留；钱包交易入口还必须在持久历史 CAS 中 / Confirmed value, does not impersonate the host or the concurrent reservation of the local trading pool; the wallet transaction entrance must also be in the persistent history CAS.
/// 执行同账户 single-flight 门禁，确保最多一笔未决提交能够广播。 / Enforce a single-flight gate for the same account so that at most one pending submission can broadcast.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccountNonce {
    best_block: VerifiedBlockRef,
    account_id: AccountId32,
    value: u64,
}

impl AccountNonce {
    pub fn try_new(
        identity: &ChainIdentity,
        best_block: VerifiedBlockRef,
        account_id: AccountId32,
        value: u64,
    ) -> ContractResult<Self> {
        require_registered_identity(identity)?;
        if best_block.finality() != BlockFinality::Best {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "交易 nonce 必须绑定准确 best 块",
            ));
        }
        Ok(Self {
            best_block,
            account_id,
            value,
        })
    }

    pub const fn best_block(self) -> VerifiedBlockRef {
        self.best_block
    }

    pub const fn account_id(self) -> AccountId32 {
        self.account_id
    }

    pub const fn value(self) -> u64 {
        self.value
    }
}

/// CitizenChain 准确 best Runtime nonce 来源。 / CitizenChain accurate best Runtime nonce source.
///
/// 生产实现必须在一次已固定的 Runtime 调用内取得 nonce 和准确块身份，不能用调用前后的 / Production implementation must obtain nonce and accurate block identity within a fixed Runtime call, and cannot be used before and after the call.
/// head 采样拼接，也不能从另一 finalized `System.Account` 读取冒充 best。smoldot 的 / Head sampling splicing, can't read from another finalized `System.Account` to pretend to be best. Smoldot's
/// `AccountNonceApi_account_nonce` 不包含本机交易池预留，因此本合同不宣称 pool-aware； / `AccountNonceApi_account_nonce` does not include the local trading pool reservation, so this contract does not declare pool-aware;
/// 钱包 Engine 必须另以持久 pending single-flight 门阻止同账户并发复用 nonce。实现必须 / The wallet Engine must also prevent the concurrent reuse of nonce with the same account with a persistent pending single-flight gate. It is necessary to realize
/// 返回与 `at_best` 同一准确 best 块、同一账户绑定的 [`AccountNonce`]；本接口不提供任意 / Returns the same accurate best block as `at_best` and the same account binding [`AccountNonce`]; this interface does not provide arbitrary
/// RPC 方法。 / RPC method.
pub trait AccountNonceSource: Send + Sync {
    fn account_next_index(
        &self,
        account_id: AccountId32,
        at_best: VerifiedBlockRef,
    ) -> ContractFuture<'_, AccountNonce>;
}

/// 从同一准确 runtime metadata 解码出的链上资金交易费率。 / The on-chain fund transaction rate decoded from the same accurate runtime metadata.
///
/// `fee_rate_parts` 对应 `Onchain.OnchainFeeRate`，`minimum_fee_fen` 对应 / `fee_rate_parts` corresponds to `Onchain.OnchainFeeRate`, `minimum_fee_fen` corresponds to
/// `Onchain.OnchainMinFee`。本对象不允许本地默认值或无效的零费率。 / `Onchain.OnchainMinFee`. This object does not allow local defaults or invalid zero rates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OnchainFeePolicy {
    block: VerifiedBlockRef,
    fee_rate_parts: u32,
    minimum_fee_fen: u128,
}

impl OnchainFeePolicy {
    pub fn try_new(
        identity: &ChainIdentity,
        block: VerifiedBlockRef,
        fee_rate_parts: u32,
        minimum_fee_fen: u128,
    ) -> ContractResult<Self> {
        require_registered_identity(identity)?;
        if block.finality() != BlockFinality::Best {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "链上交易费策略必须绑定准确 best 块",
            ));
        }
        if fee_rate_parts == 0 || u128::from(fee_rate_parts) > PERBILL_DENOMINATOR {
            return Err(ContractError::new(
                ContractErrorCode::Decode,
                "OnchainFeeRate 必须是有效的正 Perbill",
            ));
        }
        if minimum_fee_fen == 0 {
            return Err(ContractError::new(
                ContractErrorCode::Decode,
                "OnchainMinFee 必须大于 0 分",
            ));
        }
        Ok(Self {
            block,
            fee_rate_parts,
            minimum_fee_fen,
        })
    }

    pub const fn block(self) -> VerifiedBlockRef {
        self.block
    }

    pub const fn fee_rate_parts(self) -> u32 {
        self.fee_rate_parts
    }

    pub const fn minimum_fee_fen(self) -> u128 {
        self.minimum_fee_fen
    }

    /// 与现有 Dart/Runtime `mul_perbill_round` 一致地估算费用。 / Estimate the cost consistent with the existing Dart/Runtime `mul_perbill_round`.
    ///
    /// 中间 u128 运算使用饱和语义，余量加半个 Perbill 分母后执行 half-up 整数舍入； / The middle u128 operation uses saturation semantics, and the half-up integer rounding is performed after adding half of the Perbill denominator to the remainder;
    /// 最终结果不得低于链上最小费用。 / The final result shall not be lower than the minimum cost on the chain.
    pub fn estimate(&self, amount_fen: u128) -> ContractResult<u128> {
        let parts = u128::from(self.fee_rate_parts);
        let whole = amount_fen / PERBILL_DENOMINATOR;
        let remainder = amount_fen % PERBILL_DENOMINATOR;
        let whole_component = whole.saturating_mul(parts);
        let rounded_remainder = remainder
            .saturating_mul(parts)
            .saturating_add(PERBILL_DENOMINATOR / 2)
            / PERBILL_DENOMINATOR;
        let by_rate = whole_component.saturating_add(rounded_remainder);
        Ok(by_rate.max(self.minimum_fee_fen))
    }

    /// 计算现有钱包“最低链上费用 + 存在性存款”的最低自付余额。 / Calculate the minimum depoid balance of the existing wallet "minimum on-chain fee + existential deposit".
    ///
    /// 与费率估算不同，这是一份必须精确展示给用户的余额门槛，溢出时明确失败，不能饱和。 / Unlike the rate estimate, this is a balance threshold that must be accurately displayed to the user. When overflowing, it clearly fails and cannot be saturated.
    pub fn minimum_self_pay(&self, existential_deposit_fen: u128) -> ContractResult<u128> {
        self.minimum_fee_fen
            .checked_add(existential_deposit_fen)
            .ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::Integrity,
                    "OnchainMinFee 与 ExistentialDeposit 相加超出 u128",
                )
            })
    }
}

/// 值对象只接受发行目录中的启用身份；实例另核对其所属网络。 / Value objects accept only enabled identities from the distribution catalog; instances separately verify their own network.
pub(crate) fn require_registered_identity(identity:&ChainIdentity)->ContractResult<()> {
    assets::registered_identity(identity)
}

pub(crate) fn blake2b<const N: usize>(input: &[u8]) -> [u8; N] {
    use blake2::digest::{Update, VariableOutput};
    let mut output = [0; N];
    if let Ok(mut hash) = blake2::Blake2bVar::new(N) {
        hash.update(input);
        let _ = hash.finalize_variable(&mut output);
    }
    output
}

#[cfg(feature = "chain")]
pub(crate) mod client;
#[cfg(feature = "chain")]
pub mod account;
#[cfg(feature = "chain")]
pub mod codec;
pub mod context;
pub mod state;
pub mod assets;

#[cfg(test)]
mod tests {
    //! 验证账户标识解析、链客户端块语义、对象安全及同块Runtime合同。 / Verify account identification resolution, chain client block semantics, object security and same-block Runtime contracts.

    use std::future::Future;
    use std::pin::Pin;
    use std::task::Context;
    use std::task::Poll;
    use std::task::Waker;

    use crate::chain::BlockFinality;
    use crate::chain::ChainIdentity;
    use crate::ContractFuture;
    use crate::error::ContractResult;
    use crate::ContractStream;
    use crate::chain::ExportedChainState;
    use crate::transaction::ExtrinsicWatchEvent;
    use crate::chain::FinalizedBlockRef;
    use crate::chain::Hash32;
    use crate::chain::RuntimeContext;
    use crate::chain::RuntimeVersion;
    use crate::transaction::SignedExtrinsic;
    use crate::chain::StateImportReceipt;
    use crate::transaction::SubmittedExtrinsic;
    use crate::chain::VerifiedBlockRef;
    use crate::chain::VerifiedChainClient;
    use crate::chain::MAX_RUNTIME_METADATA_BYTES;
    use futures_core::Stream;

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

    struct OneEvent(Option<ContractResult<ExtrinsicWatchEvent>>);

    impl Stream for OneEvent {
        type Item = ContractResult<ExtrinsicWatchEvent>;

        fn poll_next(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            Poll::Ready(self.get_mut().0.take())
        }
    }

    fn identity() -> ContractResult<ChainIdentity> {
        ChainIdentity::try_new("test-chain", "test-chain", Hash32::from_bytes([1; 32]))
    }

    struct FakeChainClient;

    impl VerifiedChainClient for FakeChainClient {
        fn identity(&self) -> ContractFuture<'_, ChainIdentity> {
            Box::pin(async { identity() })
        }

        fn get_best_head(&self) -> ContractFuture<'_, VerifiedBlockRef> {
            Box::pin(async { Ok(VerifiedBlockRef::best(Hash32::from_bytes([2; 32]), 8)) })
        }

        fn get_finalized_head(&self) -> ContractFuture<'_, FinalizedBlockRef> {
            Box::pin(async {
                Ok(FinalizedBlockRef::from_parts(
                    Hash32::from_bytes([3; 32]),
                    7,
                ))
            })
        }

        fn get_storage_at(
            &self,
            _block: VerifiedBlockRef,
            key: Vec<u8>,
        ) -> ContractFuture<'_, Option<Vec<u8>>> {
            Box::pin(async move { Ok(Some(key)) })
        }

        fn get_storage_batch_at(
            &self,
            _block: VerifiedBlockRef,
            keys: Vec<Vec<u8>>,
        ) -> ContractFuture<'_, Vec<Option<Vec<u8>>>> {
            Box::pin(async move { Ok(keys.into_iter().map(Some).collect()) })
        }

        fn get_runtime_context_at(
            &self,
            block: VerifiedBlockRef,
        ) -> ContractFuture<'_, RuntimeContext> {
            Box::pin(async move {
                RuntimeContext::try_new(
                    block,
                    RuntimeVersion::new(42, 9),
                    vec![0x6d, 0x65, 0x74, 0x61],
                )
            })
        }

        fn get_block_extrinsics_at(
            &self,
            _block: VerifiedBlockRef,
        ) -> ContractFuture<'_, Vec<Vec<u8>>> {
            Box::pin(async { Ok(vec![vec![0x04, 0x84]]) })
        }

        fn submit_extrinsic(
            &self,
            _extrinsic: SignedExtrinsic,
        ) -> ContractFuture<'_, SubmittedExtrinsic> {
            Box::pin(async { Ok(SubmittedExtrinsic::new(Hash32::from_bytes([4; 32]))) })
        }

        fn watch_extrinsic(
            &self,
            _extrinsic: SignedExtrinsic,
        ) -> ContractStream<'_, ExtrinsicWatchEvent> {
            Box::pin(OneEvent(Some(Ok(ExtrinsicWatchEvent::InBlock {
                block: VerifiedBlockRef::best(Hash32::from_bytes([5; 32]), 9),
            }))))
        }

        fn export_state(&self) -> ContractFuture<'_, ExportedChainState> {
            Box::pin(async {
                ExportedChainState::try_new(
                    identity()?,
                    1,
                    FinalizedBlockRef::from_parts(Hash32::from_bytes([3; 32]), 7),
                    vec![7, 8, 9],
                )
            })
        }

        fn import_state(&self, state: ExportedChainState) -> ContractFuture<'_, StateImportReceipt> {
            Box::pin(async move { Ok(StateImportReceipt::new(state.finalized())) })
        }
    }

    #[test]
    fn finalized_only_type_rejects_best_blocks() {
        let best = VerifiedBlockRef::best(Hash32::from_bytes([8; 32]), 12);
        assert_eq!(best.finality(), BlockFinality::Best);
        assert!(best.require_finalized().is_err());

        let finalized = VerifiedBlockRef::finalized(Hash32::from_bytes([9; 32]), 11);
        let narrowed = value_or_panic(finalized.require_finalized());
        assert_eq!(narrowed.number(), 11);
        assert_eq!(narrowed.verified().finality(), BlockFinality::Finalized);
    }

    #[test]
    fn selected_country_identity_matches_the_country_file() {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        assert_eq!(identity.chain_id(), "citizenchain-cn");
        assert_eq!(identity.protocol_id(), "citizenchain-cn");
        assert_eq!(identity.genesis_hash(), crate::chain::assets::network("CN").unwrap().config.identity().genesis_hash());
        let country: serde_json::Value = serde_json::from_str(include_str!("../../../chains/citizenchain-cn.json")).unwrap();
        assert_eq!(format!("0x{}", hex::encode(identity.genesis_hash().as_bytes())), country["properties"]["genesisHash"]);
    }

    #[test]
    fn runtime_context_keeps_version_metadata_and_exact_block_together() {
        let block = VerifiedBlockRef::best(Hash32::from_bytes([6; 32]), 31);
        let context = value_or_panic(RuntimeContext::try_new(
            block,
            RuntimeVersion::new(100, 12),
            vec![0x6d, 0x65, 0x74, 0x61],
        ));
        assert_eq!(context.block(), block);
        assert_eq!(context.version().spec_version(), 100);
        assert_eq!(context.version().transaction_version(), 12);
        assert_eq!(context.metadata(), b"meta");
        // 克隆保持不可变字节共享，不能使每次缓存读取重新分配完整metadata。 / Cloning maintains immutable byte sharing, and cannot redistribute the complete metadata every time the cache is read.
        let cloned = context.clone();
        assert!(std::ptr::eq(
            context.metadata().as_ptr(),
            cloned.metadata().as_ptr()
        ));
        assert!(RuntimeContext::try_new(block, RuntimeVersion::new(1, 1), Vec::new()).is_err());
    }

    #[test]
    fn runtime_metadata_functional_limit_remains_sixty_four_mib() {
        let block = VerifiedBlockRef::finalized(Hash32::from_bytes([0x6a; 32]), 32);
        let context = value_or_panic(RuntimeContext::try_new(
            block,
            RuntimeVersion::new(101, 13),
            vec![0x6d; MAX_RUNTIME_METADATA_BYTES],
        ));
        assert_eq!(context.metadata().len(), 64 * 1024 * 1024);
        drop(context);

        let rejected = RuntimeContext::try_new(
            block,
            RuntimeVersion::new(101, 13),
            vec![0x6d; MAX_RUNTIME_METADATA_BYTES + 1],
        )
        .err()
        .unwrap_or_else(|| panic!("64 MiB + 1 metadata must be rejected"));
        assert_eq!(
            rejected.code(),
            crate::error::ContractErrorCode::InvalidArgument
        );
    }

    #[test]
    fn verified_client_is_object_safe_and_never_implies_submit_success() {
        let client: Box<dyn VerifiedChainClient> = Box::new(FakeChainClient);
        let best = value_or_panic(block_on(client.get_best_head()));
        let finalized = value_or_panic(block_on(client.get_finalized_head()));
        assert_eq!(best.number(), 8);
        assert_eq!(finalized.number(), 7);
        let by_number = value_or_panic(block_on(client.get_finalized_block_at(7)));
        assert_eq!(by_number, finalized);
        assert!(block_on(client.get_finalized_block_at(6)).is_err());
        assert!(block_on(client.get_finalized_block_at(8)).is_err());
        let singleton = value_or_panic(block_on(client.get_finalized_blocks_at(7, 7)));
        assert_eq!(singleton, vec![finalized]);
        assert!(block_on(client.get_finalized_blocks_at(8, 7)).is_err());
        assert!(block_on(client.get_finalized_blocks_at(0, 120)).is_err());
        let resolved = value_or_panic(block_on(
            client.resolve_finalized_block(finalized.hash(), finalized.number()),
        ));
        assert_eq!(resolved, finalized);
        assert!(block_on(client.resolve_finalized_block(Hash32::from_bytes([9; 32]), 7)).is_err());

        let context = value_or_panic(block_on(client.get_runtime_context_at(best)));
        assert_eq!(context.block(), best);

        let finalized_value = value_or_panic(block_on(
            client.get_finalized_storage_at(finalized, vec![0x26, 0xaa]),
        ));
        assert_eq!(finalized_value, Some(vec![0x26, 0xaa]));

        let signed = value_or_panic(SignedExtrinsic::try_new(vec![0x04, 0x84]));
        let submitted = value_or_panic(block_on(client.submit_extrinsic(signed)));
        assert_eq!(submitted.hash(), Hash32::from_bytes([4; 32]));

        let watched = value_or_panic(SignedExtrinsic::try_new(vec![0x04, 0x84]));
        let mut stream = client.watch_extrinsic(watched);
        let waker = Waker::noop();
        let mut poll_context = Context::from_waker(waker);
        let event = match stream.as_mut().poll_next(&mut poll_context) {
            Poll::Ready(Some(result)) => value_or_panic(result),
            other => panic!("watch 没有返回预期事件: {other:?}"),
        };
        assert!(matches!(event, ExtrinsicWatchEvent::InBlock { .. }));

        let exported = value_or_panic(block_on(client.export_state()));
        assert_eq!(exported.identity().chain_id(), "test-chain");
        assert_eq!(exported.identity().protocol_id(), "test-chain");
        assert_eq!(exported.finalized().number(), 7);
    }

    #[test]
    fn account_id_text_parsing_is_available_without_chain_feature() {
        use crate::chain::AccountId32;
        let text = format!("0x{}", "ab".repeat(32));
        let value: AccountId32 = text.parse().expect("valid lowercase account id");
        assert_eq!(value, AccountId32::from_bytes([0xab; 32]));
        for invalid in [
            text.to_uppercase(),
            format!("0x{}", "AB".repeat(32)),
            "0x00".to_owned(),
            format!("0x{}", "gg".repeat(32)),
            "ab".repeat(32),
            format!("{text}00"),
        ] {
            assert!(invalid.parse::<AccountId32>().is_err(), "accepted {invalid}");
        }
    }
}

#[cfg(test)]
mod account_tests {
    //! 验证公开账户、钱包目录、准确nonce及费用策略的强类型合同。 / Verify the strong type of contracts for public accounts, wallet catalogs, accurate nonce and cost strategies.

    use std::future::Future;

    use crate::chain::AccountId32;
    use crate::chain::AccountNonce;
    use crate::chain::AccountNonceSource;
    use crate::chain::ChainIdentity;
    use crate::ContractFuture;
    use crate::error::ContractResult;
    use crate::chain::FinalizedAccountBalance;
    use crate::chain::FinalizedBlockRef;
    use crate::chain::Hash32;
    use crate::chain::OnchainFeePolicy;

    use crate::chain::VerifiedBlockRef;

    use crate::chain::PERBILL_DENOMINATOR;

    fn value_or_panic<T>(result: ContractResult<T>) -> T {
        match result {
            Ok(value) => value,
            Err(error) => panic!("合同调用失败: {error}"),
        }
    }

    fn wrong_identity() -> ChainIdentity {
        value_or_panic(ChainIdentity::try_new(
            "test-chain",
            "test-chain",
            Hash32::from_bytes([0xff; 32]),
        ))
    }

    #[test]
    fn finalized_balance_keeps_exact_block_and_rejects_overflow_or_wrong_network() {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        let block = FinalizedBlockRef::from_parts(Hash32::from_bytes([1; 32]), 42);
        let account_id = AccountId32::from_bytes([2; 32]);
        let balance = value_or_panic(FinalizedAccountBalance::try_new(
            &identity, block, account_id, 700, 300,
        ));
        assert_eq!(balance.block(), block);
        assert_eq!(balance.account_id(), account_id);
        assert_eq!(balance.free_fen(), 700);
        assert_eq!(balance.reserved_fen(), 300);
        assert_eq!(balance.total_fen(), 1_000);

        assert!(FinalizedAccountBalance::try_new(&identity, block, account_id, u128::MAX, 1).is_err());
        assert!(FinalizedAccountBalance::try_new(&wrong_identity(), block, account_id, 1, 0,).is_err());
    }

    struct FakeNonceSource {
        identity: ChainIdentity,
    }

    impl AccountNonceSource for FakeNonceSource {
        fn account_next_index(
            &self,
            account_id: AccountId32,
            at_best: VerifiedBlockRef,
        ) -> ContractFuture<'_, AccountNonce> {
            let result = AccountNonce::try_new(&self.identity, at_best, account_id, 17);
            Box::pin(async move { result })
        }
    }

    #[test]
    fn account_next_index_is_typed_and_bound_to_an_exact_best_block() {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        let best = VerifiedBlockRef::best(Hash32::from_bytes([3; 32]), 43);
        let finalized = VerifiedBlockRef::finalized(Hash32::from_bytes([4; 32]), 42);
        let account_id = AccountId32::from_bytes([5; 32]);
        let nonce = value_or_panic(AccountNonce::try_new(&identity, best, account_id, u64::MAX));
        assert_eq!(nonce.best_block(), best);
        assert_eq!(nonce.account_id(), account_id);
        assert_eq!(nonce.value(), u64::MAX);
        assert!(AccountNonce::try_new(&identity, finalized, account_id, 0).is_err());

        let source: Box<dyn AccountNonceSource> = Box::new(FakeNonceSource { identity });
        let future = source.account_next_index(account_id, best);
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        let mut future = std::pin::pin!(future);
        let nonce = match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(result) => value_or_panic(result),
            std::task::Poll::Pending => panic!("fake nonce source 不应 pending"),
        };
        assert_eq!(nonce.best_block(), best);
        assert_eq!(nonce.value(), 17);
    }

    #[test]
    fn fee_policy_matches_runtime_rounding_and_has_explicit_overflow_paths() {
        let identity = crate::chain::assets::network("CN").unwrap().config.identity().clone();
        let block = VerifiedBlockRef::best(Hash32::from_bytes([6; 32]), 44);
        let policy = value_or_panic(OnchainFeePolicy::try_new(&identity, block, 2_000_000, 10));
        assert_eq!(policy.block(), block);
        assert_eq!(policy.fee_rate_parts(), 2_000_000);
        assert_eq!(policy.minimum_fee_fen(), 10);
        assert_eq!(value_or_panic(policy.estimate(1)), 10);
        assert_eq!(value_or_panic(policy.estimate(5_250)), 11);
        assert_eq!(value_or_panic(policy.minimum_self_pay(90)), 100);

        let saturating = value_or_panic(OnchainFeePolicy::try_new(
            &identity,
            block,
            PERBILL_DENOMINATOR as u32,
            1,
        ));
        assert_eq!(value_or_panic(saturating.estimate(u128::MAX)), u128::MAX);
        assert!(saturating.minimum_self_pay(u128::MAX).is_err());
        assert!(OnchainFeePolicy::try_new(&identity, block, 0, 1).is_err());
        assert!(OnchainFeePolicy::try_new(&identity, block, 1_000_000_001, 1).is_err());
        assert!(OnchainFeePolicy::try_new(&identity, block, 1, 0).is_err());
        assert!(OnchainFeePolicy::try_new(&wrong_identity(), block, 1, 1).is_err());
        assert!(OnchainFeePolicy::try_new(
            &identity,
            VerifiedBlockRef::finalized(Hash32::from_bytes([7; 32]), 44),
            1,
            1,
        )
        .is_err());
    }
}
