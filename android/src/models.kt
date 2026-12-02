// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.

package org.citizen.sdk

import java.math.BigInteger

// 定义Android公开SDK数据模型及钱包输入校验结果。 / Define the Android public SDK data model and wallet input verification results.



enum class CitizenSdkLifecycle { CREATED, IMPORTING_STATE, STARTING, RUNNING, START_FAILED, STOPPED, DISPOSED }
enum class CitizenFinality { BEST, FINALIZED }
enum class CitizenWalletOrigin { CREATED, IMPORTED }
enum class CitizenWalletSignMode { HOT, COLD }
/** 与Core闭集数值一一对应；文字展示由宿主决定。 / Map one to one to the closed set of Core numeric values; the host determines their displayed text. */
enum class CitizenWalletInputReason {
    VALID, INPUT_TOO_LONG, WORD_COUNT, UNKNOWN_WORD, CHECKSUM,
    PASSWORD_FORMAT, MNEMONIC_FORMAT, PASSWORD_LENGTH, PASSWORD_NORMALIZATION,
}
data class CitizenWalletInputValidation(val reason: CitizenWalletInputReason, val position: Int?) {
    val isValid: Boolean get() = reason == CitizenWalletInputReason.VALID
}
enum class CitizenSigningTransform { RAW, SUBSTRATE_SIGNING_PAYLOAD, BLAKE2_DOMAIN }
enum class CitizenExternalSignerTransport { QR_V1 }
enum class CitizenTransactionResolution { FINALIZED_SUCCESS, FINALIZED_FAILED, POOL_REJECTED }
enum class CitizenTransactionHistoryStatus { PENDING, IN_BLOCK, POOL_REJECTED, FINALIZED_SUCCESS, FINALIZED_FAILED }
enum class CitizenExecutionStatus { SUCCESS, FAILED, UNVERIFIED }

enum class CitizenCapabilityName {
    CHAIN_READ,
    TRANSACTION_BUILD,
    TRANSACTION_SUBMIT,
    TRANSACTION_VERIFY,
    WALLET_PROFILE,
    LOCAL_SIGNING,
    HARDWARE_VAULT,
    USER_AUTHENTICATION,
    HISTORY,
    BACKGROUND_SYNC,
}

enum class CitizenCapabilityReason {
    NONE,
    BUILD_UNSUPPORTED,
    DEVICE_UNAVAILABLE,
    HOST_DISABLED,
    ENGINE_NOT_RUNNING,
    DEPENDENCY_NOT_READY,
    USER_AUTHENTICATION_REQUIRED,
    VAULT_LOCKED,
    CHAIN_STARTING,
    CHAIN_UNSYNCED,
    STORAGE_UNAVAILABLE,
}

/** 具有Java安全十进制表示的精确无符号128位值。 / Exact unsigned 128-bit value with a Java-safe decimal representation. */
class CitizenU128(decimal: String) {
    val decimal: String
    @get:JvmSynthetic
    internal val low: Long
    @get:JvmSynthetic
    internal val high: Long

    init {
        // 规范的u128最多有39十进制数字。 拒绝O（1） 正则表达式或BigInteger执行比例工作之前的字符串长度。
        // A canonical u128 has at most 39 decimal digits. Reject by O(1)
        // String length before regex or BigInteger performs proportional work.
        require(decimal.length in 1..MAX_DECIMAL_DIGITS) { "u128 is out of range" }
        require(decimal.matches(Regex("0|[1-9][0-9]*"))) { "u128 must be canonical unsigned decimal" }
        val value = BigInteger(decimal)
        require(value.bitLength() <= 128) { "u128 is out of range" }
        this.decimal = value.toString()
        low = value.and(MASK_64).toLong()
        high = value.shiftRight(64).toLong()
    }

    internal constructor(low: Long, high: Long) : this(
        unsignedLong(high).shiftLeft(64).or(unsignedLong(low)).toString(),
    )

    override fun equals(other: Any?): Boolean = other is CitizenU128 && decimal == other.decimal
    override fun hashCode(): Int = decimal.hashCode()
    override fun toString(): String = decimal

    companion object {
        private const val MAX_DECIMAL_DIGITS = 39
        private val MASK_64 = BigInteger.ONE.shiftLeft(64).subtract(BigInteger.ONE)
        private fun unsignedLong(value: Long): BigInteger =
            BigInteger.valueOf(value and Long.MAX_VALUE).let {
                if (value < 0) it.setBit(63) else it
            }
    }
}

class CitizenBlockRef(
    hash: ByteArray,
    val number: String,
    val finality: CitizenFinality,
) {
    private val hashValue = hash.requireSize(32, "block hash")
    fun hash(): ByteArray = hashValue.clone()
}

class CitizenChainSyncStatus(
    val peerCount: String,
    val isSyncing: Boolean,
    val isUsable: Boolean,
    val best: CitizenBlockRef,
    val finalized: CitizenBlockRef,
)

class CitizenBlockHeader(
    val block: CitizenBlockRef,
    parentHash: ByteArray,
    stateRoot: ByteArray,
    extrinsicsRoot: ByteArray,
    digest: ByteArray,
) {
    private val parentValue = parentHash.requireSize(32, "parentHash")
    private val stateValue = stateRoot.requireSize(32, "stateRoot")
    private val extrinsicsValue = extrinsicsRoot.requireSize(32, "extrinsicsRoot")
    private val digestValue = digest.clone()
    fun parentHash(): ByteArray = parentValue.clone()
    fun stateRoot(): ByteArray = stateValue.clone()
    fun extrinsicsRoot(): ByteArray = extrinsicsValue.clone()
    fun digest(): ByteArray = digestValue.clone()
}

class CitizenBlockBody(
    val block: CitizenBlockRef,
    extrinsics: List<ByteArray>,
) {
    private val values = extrinsics.map(ByteArray::clone)
    fun extrinsics(): List<ByteArray> = values.map(ByteArray::clone)
}

class CitizenRuntimeContext(
    val block: CitizenBlockRef,
    val specVersion: Long,
    val transactionVersion: Long,
    metadata: ByteArray,
) {
    private val metadataValue = metadata.clone()
    fun metadata(): ByteArray = metadataValue.clone()
}

/** 仅明确的smoldot状态传输；这不是遗留应用程序迁移信封。 / Explicit smoldot state transport only; this is not a legacy-app migration envelope. */
class CitizenChainState(
    val formatVersion: Long,
    val finalized: CitizenBlockRef,
    database: ByteArray,
) {
    init {
        require(formatVersion in 1..0xffff_ffffL) { "chain state format version must be nonzero uint32" }
        require(finalized.finality == CitizenFinality.FINALIZED) { "chain state anchor must be finalized" }
        require(database.isNotEmpty() && database.size <= 256 * 1024) { "chain state database is invalid" }
    }
    private val databaseValue = database.clone()
    fun database(): ByteArray = databaseValue.clone()
}

class CitizenCapabilityStatus(
    val name: CitizenCapabilityName,
    val reason: CitizenCapabilityReason,
    val supported: Boolean,
    val available: Boolean,
    val enabled: Boolean,
    val ready: Boolean,
)

class CitizenSdkCapabilities(
    val revision: String,
    statuses: List<CitizenCapabilityStatus>,
) {
    val statuses: List<CitizenCapabilityStatus> = statuses.toList()
}

class CitizenAccountBalance(
    val block: CitizenBlockRef,
    accountId: ByteArray,
    val freeFen: CitizenU128,
    val reservedFen: CitizenU128,
    val totalFen: CitizenU128,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

class CitizenAccountNonce(
    val bestBlock: CitizenBlockRef,
    accountId: ByteArray,
    val nonce: String,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

class CitizenFeeSnapshot(
    val bestBlock: CitizenBlockRef,
    val feeRateParts: Long,
    val minimumFeeFen: CitizenU128,
    val existentialDepositFen: CitizenU128,
    val FLAT_FEE: CitizenU128,
)

class CitizenWalletAccount(
    val index: Long,
    accountId: ByteArray,
    val cc58Address: String,
    val name: String?,
    val createdAtMillis: String,
    val active: Boolean,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

class CitizenWalletProfile(
    val origin: CitizenWalletOrigin,
    val walletIndex: Long,
    val createdAtMillis: String,
    masterAccountId: ByteArray,
    activeAccountId: ByteArray,
    accounts: List<CitizenWalletAccount>,
    /** 钱包级标签独立于账户0的name。 / The wallet-level label is independent of the name of account 0. */
    val walletName: String,
) {
    private val masterValue = masterAccountId.requireSize(32, "masterAccountId")
    private val activeValue = activeAccountId.requireSize(32, "activeAccountId")
    val accounts: List<CitizenWalletAccount> = accounts.toList()
    fun masterAccountId(): ByteArray = masterValue.clone()
    fun activeAccountId(): ByteArray = activeValue.clone()
}

class CitizenWalletStateAccount(
    val signMode: CitizenWalletSignMode,
    val walletIndex: Long,
    val accountIndex: Long?,
    accountId: ByteArray,
    val cc58Address: String,
    val name: String,
    val createdAtMillis: String,
    val isDefault: Boolean,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

/** Core精确校验的公开关联；不能作为绕过原删除校验的权限。 / The public association of Core accurate verification; cannot be used as the permission to bypass the original deletion verification. */
class CitizenWalletCleanupTargets(accountIds: List<ByteArray>, val deleteWalletWideKey: Boolean) {
    private val identities = accountIds.map { it.requireSize(32, "accountId") }
    fun accountIds(): List<ByteArray> = identities.map { it.clone() }
}

/** 同次快照的异常事实，不参与普通签名；字节身份对外只返回副本。 / The abnormal fact of the same snapshot does not participate in ordinary signatures; the byte identity only returns a copy to the outside world. */
class CitizenWalletDiagnostic(
    val walletIndex: Long,
    val walletName: String,
    accountId: ByteArray,
    val cc58Address: String?,
    val diagnosticReason: Int,
    val signMode: CitizenWalletSignMode?,
    val cleanupTargets: CitizenWalletCleanupTargets?,
) {
    private val identity = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = identity.clone()
}

class CitizenWalletState(
    val revision: String,
    val hotProfile: CitizenWalletProfile?,
    accounts: List<CitizenWalletStateAccount>,
    val initializationState: Int,
    val cleanupPending: Boolean,
    /** 独立付款选择，不代表默认账户或热钱包activeAccountId。 / Independent payment options do not represent the default account or hot wallet activeAccountId. */
    val activeWalletIndex: Long?,
    diagnostics: List<CitizenWalletDiagnostic> = emptyList(),
    removedAccountIds: List<ByteArray> = emptyList(),
) {
    private val removed = removedAccountIds.map { it.requireSize(32, "accountId").clone() }
    fun removedAccountIds(): List<ByteArray> = removed.map { it.clone() }
    val diagnostics: List<CitizenWalletDiagnostic> = diagnostics.toList()
    val accounts: List<CitizenWalletStateAccount> = accounts.toList()
    val defaultAccount: CitizenWalletStateAccount? get() = accounts.firstOrNull()
}

class CitizenSignature(signature: ByteArray) {
    private val value = signature.copyOf().also { require(it.size == 64 || it.size == 5261) { "invalid account signature" } }
    fun bytes(): ByteArray = value.clone()
}

class CitizenSigningIntent(
    accountId: ByteArray,
    payload: ByteArray,
    val transform: CitizenSigningTransform,
    domain: ByteArray = byteArrayOf(),
    val externalSignerTransport: CitizenExternalSignerTransport? = null,
    val opaqueAction: Int = 0,
    val ttlSeconds: Long = 120,
) {
    private val accountValue = accountId.requireSize(32, "accountId")
    private val payloadValue = payload.clone()
    private val domainValue = domain.clone()

    init {
        require(payloadValue.isNotEmpty() && payloadValue.size <= 16 * 1024 * 1024)
        require(opaqueAction in 0..0xffff && ttlSeconds in 1..300)
        require(
            (transform == CitizenSigningTransform.BLAKE2_DOMAIN && domainValue.size in 1..32) ||
                (transform != CitizenSigningTransform.BLAKE2_DOMAIN && domainValue.isEmpty()),
        )
    }

    fun accountId(): ByteArray = accountValue.clone()
    fun payload(): ByteArray = payloadValue.clone()
    fun domain(): ByteArray = domainValue.clone()
}

sealed class CitizenSigningOutcome(
    accountId: ByteArray,
    payloadHash: ByteArray,
) {
    private val accountValue = accountId.requireSize(32, "accountId")
    private val hashValue = payloadHash.requireSize(32, "payloadHash")
    fun accountId(): ByteArray = accountValue.clone()
    fun payloadHash(): ByteArray = hashValue.clone()

    class Completed(
        accountId: ByteArray,
        payloadHash: ByteArray,
        val signature: CitizenSignature,
    ) : CitizenSigningOutcome(accountId, payloadHash)

    class ExternalPending(
        accountId: ByteArray,
        payloadHash: ByteArray,
        val transport: CitizenExternalSignerTransport,
        val expiresAt: String,
        val sessionId: String,
        val transportRequest: String,
    ) : CitizenSigningOutcome(accountId, payloadHash)
}

sealed class CitizenDefaultAccountChangeOutcome(
    currentDefaultAccountId: ByteArray,
    payloadHash: ByteArray,
) {
    private val currentValue = currentDefaultAccountId.requireSize(32, "currentDefaultAccountId")
    private val hashValue = payloadHash.requireSize(32, "payloadHash")
    fun currentDefaultAccountId(): ByteArray = currentValue.clone()
    fun payloadHash(): ByteArray = hashValue.clone()

    class Completed(
        currentDefaultAccountId: ByteArray,
        payloadHash: ByteArray,
        val committedRevision: String,
    ) : CitizenDefaultAccountChangeOutcome(currentDefaultAccountId, payloadHash)

    class ExternalPending(
        currentDefaultAccountId: ByteArray,
        payloadHash: ByteArray,
        val transport: CitizenExternalSignerTransport,
        val expiresAt: String,
        val sessionId: String,
        val transportRequest: String,
    ) : CitizenDefaultAccountChangeOutcome(currentDefaultAccountId, payloadHash)
}

class CitizenExecution(
    val status: CitizenExecutionStatus,
    val reasonOrDispatchVariant: Long,
    val block: CitizenBlockRef?,
    val extrinsicIndex: Long?,
    val palletIndex: Long?,
    val errorIndex: Long?,
)

/** SDK拥有的不透明交易准备的安全投影。 / Safe projection of an SDK-owned opaque transaction preparation. */
class CitizenPreparedTransaction internal constructor(
    val preparationId: String,
    sourceAccountId: ByteArray,
    callDataHash: ByteArray,
    val bestBlock: CitizenBlockRef,
    val runtimeSpecNumber: Long,
    val transactionFormatNumber: Long,
    val nonce: String,
    @get:JvmSynthetic internal val nativeHandle:Long,
) : AutoCloseable {
    private val sourceValue = sourceAccountId.requireSize(32, "sourceAccountId")
    private val callHashValue = callDataHash.requireSize(32, "callDataHash")
    fun sourceAccountId(): ByteArray = sourceValue.clone()
    fun callDataHash(): ByteArray = callHashValue.clone()
    @JvmSynthetic internal var release:(()->Unit)?=null
    override fun close(){val action=synchronized(this){val current=release;release=null;current};action?.invoke()}
}

sealed class CitizenTransactionExecution(
    val executionId: String,
    sourceAccountId: ByteArray,
    callDataHash: ByteArray,
) {
    private val sourceValue = sourceAccountId.requireSize(32, "sourceAccountId")
    private val callHashValue = callDataHash.requireSize(32, "callDataHash")
    fun sourceAccountId(): ByteArray = sourceValue.clone()
    fun callDataHash(): ByteArray = callHashValue.clone()

    class ExternalSigningPending internal constructor(
        executionId: String,
        sourceAccountId: ByteArray,
        callDataHash: ByteArray,
        val expiresAt: String,
        val qrRequest: String,
    ) : CitizenTransactionExecution(executionId, sourceAccountId, callDataHash)

    class Completed internal constructor(
        executionId: String,
        sourceAccountId: ByteArray,
        callDataHash: ByteArray,
        transactionHash: ByteArray,
        val resolution: CitizenTransactionResolution,
        val execution: CitizenExecution?,
        val poolRejectionReason: String?,
        replacementHash: ByteArray?,
    ) : CitizenTransactionExecution(executionId, sourceAccountId, callDataHash) {
        private val transactionHashValue = transactionHash.requireSize(32, "transactionHash")
        private val replacementHashValue = replacementHash?.requireSize(32, "replacementHash")
        fun transactionHash(): ByteArray = transactionHashValue.clone()
        fun replacementHash(): ByteArray? = replacementHashValue?.clone()
    }
}

/** 一个SDK提交的交易的独立于产品的公开投影。 / Product-independent public projection of one SDK-submitted transaction. */
class CitizenTransactionHistoryRecord(
    executionId: ByteArray,
    sourceAccountId: ByteArray,
    callDataHash: ByteArray,
    transactionHash: ByteArray,
    val status: CitizenTransactionHistoryStatus,
    val block: CitizenBlockRef?,
    val execution: CitizenExecution?,
    replacementHash: ByteArray?,
    val createdAtMillis: String,
    val updatedAtMillis: String,
    val poolRejectionReason: String?,
) {
    private val executionIdValue = executionId.requireSize(16, "executionId")
    private val sourceValue = sourceAccountId.requireSize(32, "sourceAccountId")
    private val callHashValue = callDataHash.requireSize(32, "callDataHash")
    private val transactionHashValue = transactionHash.requireSize(32, "transactionHash")
    private val replacementHashValue = replacementHash?.requireSize(32, "replacementHash")
    fun executionId(): ByteArray = executionIdValue.clone()
    fun sourceAccountId(): ByteArray = sourceValue.clone()
    fun callDataHash(): ByteArray = callHashValue.clone()
    fun transactionHash(): ByteArray = transactionHashValue.clone()
    fun replacementHash(): ByteArray? = replacementHashValue?.clone()
}

/** 来自SDK的仅执行存储的最新优先确定性页面。 / Newest-first deterministic page from the SDK's execution-only store. */
class CitizenTransactionHistoryPage(
    val revision: String,
    records: List<CitizenTransactionHistoryRecord>,
    nextBeforeExecutionId: ByteArray?,
) {
    val records: List<CitizenTransactionHistoryRecord> = records.toList()
    private val nextValue = nextBeforeExecutionId?.requireSize(16, "nextBeforeExecutionId")
    fun nextBeforeExecutionId(): ByteArray? = nextValue?.clone()
}

internal fun ByteArray.requireSize(expected: Int, label: String): ByteArray {
    require(size == expected) { "$label must contain exactly $expected bytes" }
    return clone()
}

internal fun requireU64(value: String, label: String): ULong {
    require(value.length in 1..20 && value.matches(Regex("0|[1-9][0-9]*"))) {
        "$label must be canonical unsigned decimal"
    }
    return value.toULong()
}

/** 仅投影 Rust 模块位集合；依赖与非法组合由核心统一判定。 / Only project the Rust module bit set; dependency and illegal combination are uniformly determined by the core. */
object CitizenSdkModules {
    const val WALLET = 1
    const val SIGNING = 2
    const val CHAIN = 4
    const val TRANSACTIONS = 8
    const val HISTORY = 16
    const val QR = 32
    const val FULL = 63
}

enum class CitizenAccountDerivation(val value: Int) { AUTOMATIC(0), SR25519(1), MLDSA65(2) }

// 定义Android公开错误码及SDK异常。 / Define Android public error code and SDK anomalies.


/** 与`citizensdk_error_code_t`共享的稳定错误词汇。 / Stable error vocabulary shared with `citizensdk_error_code_t`. */
enum class CitizenSdkErrorCode(val value: Int) {
    OK(0),
    INVALID_ARGUMENT(1),
    INVALID_HANDLE(2),
    INVALID_STATE(3),
    UNSUPPORTED(4),
    UNAVAILABLE(5),
    NOT_READY(6),
    NOT_FOUND(7),
    CONFLICT(8),
    INTEGRITY(9),
    AUTHENTICATION_CANCELLED(10),
    AUTHENTICATION_REQUIRED(11),
    KEY_INVALIDATED(12),
    PERMISSION_DENIED(13),
    STORAGE(14),
    NETWORK(15),
    DECODE(16),
    TIMEOUT(17),
    BUSY(18),
    QUEUE_FULL(19),
    INTERNAL(20),
    PANIC(21),
    CANCELLED(22);

    companion object {
        @JvmStatic
        fun fromValue(value: Int): CitizenSdkErrorCode =
            entries.firstOrNull { it.value == value } ?: INTEGRITY
    }
}

/** 与`citizensdk_failure_stage_t`共享稳定的独立于产品的故障阶段。 / Stable product-independent failure phase shared with `citizensdk_failure_stage_t`. */
enum class CitizenSdkFailureStage(val value: Int) {
    ADMISSION(1),
    VALIDATION(2),
    AUTHENTICATION(3),
    PERSISTENCE(4),
    PROVIDER(5),
    VERIFICATION(6),
    CANCELLATION(7),
    TEARDOWN(8);

    companion object {
        @JvmStatic
        fun fromValue(value: Int): CitizenSdkFailureStage? = entries.firstOrNull { it.value == value }

        @JvmStatic
        fun fromErrorCode(code: CitizenSdkErrorCode): CitizenSdkFailureStage = when (code) {
            CitizenSdkErrorCode.INVALID_ARGUMENT, CitizenSdkErrorCode.DECODE -> VALIDATION
            CitizenSdkErrorCode.AUTHENTICATION_CANCELLED,
            CitizenSdkErrorCode.AUTHENTICATION_REQUIRED,
            CitizenSdkErrorCode.KEY_INVALIDATED,
            CitizenSdkErrorCode.PERMISSION_DENIED -> AUTHENTICATION
            CitizenSdkErrorCode.STORAGE -> PERSISTENCE
            CitizenSdkErrorCode.UNAVAILABLE,
            CitizenSdkErrorCode.NETWORK,
            CitizenSdkErrorCode.TIMEOUT -> PROVIDER
            CitizenSdkErrorCode.INTEGRITY -> VERIFICATION
            CitizenSdkErrorCode.CANCELLED -> CANCELLATION
            CitizenSdkErrorCode.INTERNAL, CitizenSdkErrorCode.PANIC -> TEARDOWN
            else -> ADMISSION
        }
    }
}

/** 公开失败信息绝不包含秘密或原生实例、结果的身份标识。 / Public failures never contain secrets or native/result identities. */
class CitizenSdkException(
    val code: CitizenSdkErrorCode,
    message: String,
    cause: Throwable? = null,
    val stage: CitizenSdkFailureStage,
    /** 当故障越过该边界时，公共Flutter/facade方法名称之一。 / One of the public Flutter/facade method names when the failure crossed that boundary. */
    val method: String? = null,
    val sessionId: String? = null,
    val requestSequence: Long? = null,
) : RuntimeException(message, cause) {
    /** 保留JNI异常桥使用的确切构造函数描述符。 / Keeps the exact constructor descriptor used by the JNI exception bridge. */
    constructor(
        code: CitizenSdkErrorCode,
        message: String,
        cause: Throwable? = null,
    ) : this(code, message, cause, CitizenSdkFailureStage.fromErrorCode(code))

    fun contextualized(method: String, sessionId: String? = null, requestSequence: Long? = null) =
        CitizenSdkException(code, message ?: code.name, this, stage, method, sessionId, requestSequence)
}

// 转换并分发Android SDK生命周期和请求事件。 / Convert and distribute Android SDK lifecycle and request events.


/** Android 桥接层在同一有序执行器发布无秘密的历史失效、最终区块、生命周期和能力快照事件。 / The Android bridge layer publishes non-secret historical failure, final block, lifecycle and capability snapshot events in the same ordered actuator. */
object CitizenSdkEvents {
    sealed class Event(open val sequence: String) {
        /** 仅无效；查询现有历史记录API以获取当前状态。 / Invalidation only; query the existing history API for the current state. */
        class HistoryChanged(override val sequence: String) : Event(sequence)
        /** 钱包失效通知；只按后续真实目录修订更新UI，不推断提交成功。 / Wallet invalidation notice; only revise and update the UI according to the subsequent real directory, and do not infer the successful submission. */
        class WalletChanged(override val sequence: String) : Event(sequence)
        class FinalizedBlockChanged(
            override val sequence: String,
            val finalized: CitizenBlockRef,
        ) : Event(sequence)
        class LifecycleChanged(
            override val sequence: String,
            val lifecycle: CitizenSdkLifecycle,
        ) : Event(sequence)

        /** 提供完整的快照；消费者永远不会竞相后续查询。 / Carries the complete snapshot; consumers never race a follow-up query. */
        class CapabilitiesChanged(
            override val sequence: String,
            val capabilities: CitizenSdkCapabilities,
        ) : Event(sequence)

    }

    fun interface Listener {
        fun onEvent(event: Event)
    }

}

/** 经Core核验的不可变单文件快照；公开信息不构成另一份国家配置。 / Immutable single-file snapshot verified by Core; public information does not create a second country configuration. */
class CitizenNetwork internal constructor(val countryCode: String, data: ByteArray, metadata: ByteArray) {
    private val encoded = data.copyOf()
    private val info = org.json.JSONObject(String(metadata, Charsets.UTF_8))
    /** 同一国家文件的六字段名称，只读交付。 / Read-only six-field names from the same country file. */
    val countryName: Map<String, String> get() {
        val names = info.getJSONObject("countryName")
        return java.util.Collections.unmodifiableMap(listOf("full_name", "short_name", "full_name_zh", "short_name_zh", "full_name_en", "short_name_en").associateWith(names::getString))
    }
    val chainId: String get() = info.getString("chainId")
    val protocolId: String get() = info.getString("protocolId")
    val genesisHash: String get() = info.getString("genesisHash")
    val cc58Prefix: Int get() = info.getInt("cc58Format")
    val tokenSymbol: String get() = info.getString("tokenSymbol")
    val tokenDecimals: Int get() = info.getInt("tokenDecimals")
    internal fun bytes(): ByteArray = encoded.copyOf()
}
