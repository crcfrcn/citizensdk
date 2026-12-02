// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 定义Apple绑定的公开钱包、账户、模块和链状态模型。 / Define the public wallet, account, module and chain status model bound by Apple.

import Foundation

/// 与Core同一原因闭集；界面文字由宿主按自己的原交互呈现。 / Closed set for the same reason as Core; the interface text is presented by the host according to its own original interaction.
public enum CitizenWalletInputReason: UInt32, Sendable {
    case valid = 0, inputTooLong = 1, wordCount = 2, unknownWord = 3, checksum = 4
    case passwordFormat = 5, mnemonicFormat = 6, passwordLength = 7, passwordNormalization = 8
}
public struct CitizenWalletInputValidation: Sendable, Equatable {
    public let reason: CitizenWalletInputReason
    public let position: UInt32?
    public var isValid: Bool { reason == .valid }
}

/// 同一 Rust 核心的模块集合；这里只投影位值，组合合法性由核心统一校验。 / Module collection of the same Rust core; only the bit value is projected here, and the legality of the combination is verified by the core.
public struct CitizenSDKModules: OptionSet, Sendable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }
    public static let wallet = Self(rawValue: 1)
    public static let signing = Self(rawValue: 2)
    public static let chain = Self(rawValue: 4)
    public static let transactions = Self(rawValue: 8)
    public static let history = Self(rawValue: 16)
    public static let qr = Self(rawValue: 32)
    public static let full: Self = [.wallet, .signing, .chain, .transactions, .history, .qr]

    internal var usesSecrets: Bool { !intersection([.wallet, .signing]).isEmpty }
}

public enum CitizenSDKLifecycle: UInt32, Sendable {
    case created = 1
    case importingState = 2
    case starting = 3
    case running = 4
    case startFailed = 5
    case stopped = 6
    case disposed = 7
}

public enum CitizenFinality: UInt32, Sendable { case best = 1, finalized = 2 }
public enum CitizenWalletOrigin: UInt32, Sendable { case created = 1, imported = 2 }
public enum CitizenWalletSignMode: UInt32, Sendable { case hot = 1, cold = 2 }
public enum CitizenSigningTransform: UInt32, Sendable {
    case raw = 1
    case substrateSigningPayload = 2
    case blake2Domain = 3
}
public enum CitizenExternalSignerTransport: UInt32, Sendable { case qrV1 = 1 }
@frozen public enum CitizenTransactionResolution: UInt32, Sendable {
    case finalizedSuccess = 1, finalizedFailed = 2, poolRejected = 3
}
public enum CitizenTransactionHistoryStatus: UInt32, Sendable {
    case pending = 1, inBlock = 2, poolRejected = 3, finalizedSuccess = 4, finalizedFailed = 5
}
public enum CitizenExecutionStatus: UInt32, Sendable { case success = 1, failed = 2, unverified = 3 }

public enum CitizenCapabilityName: UInt32, CaseIterable, Sendable {
    case chainRead = 1
    case transactionBuild = 2
    case transactionSubmit = 3
    case transactionVerify = 4
    case walletProfile = 5
    case localSigning = 6
    case hardwareVault = 7
    case userAuthentication = 8
    case history = 9
    case backgroundSync = 10
}

public enum CitizenCapabilityReason: UInt32, Sendable {
    case none = 0
    case buildUnsupported = 1
    case deviceUnavailable = 2
    case hostDisabled = 3
    case engineNotRunning = 4
    case dependencyNotReady = 5
    case userAuthenticationRequired = 6
    case vaultLocked = 7
    case chainStarting = 8
    case chainUnsynced = 9
    case storageUnavailable = 10
}

/// 精确的无符号128位整数以十进制表示。 / Exact unsigned 128-bit integer represented canonically in decimal.
public struct CitizenU128: Equatable, Hashable, Sendable, CustomStringConvertible {
    public let decimal: String
    internal let low: UInt64
    internal let high: UInt64

    public init(_ decimal: String) throws {
        try Checks.require(!decimal.isEmpty && decimal.count <= 39, "u128 is out of range")
        try Checks.require(decimal == "0" || (decimal.first != "0" && decimal.allSatisfy(\.isNumber)),
                                     "u128 must be canonical unsigned decimal")
        var high: UInt64 = 0
        var low: UInt64 = 0
        for scalar in decimal.unicodeScalars {
            guard scalar.value >= 48 && scalar.value <= 57 else {
                throw CitizenSDKError(.invalidArgument, "u128 must be canonical unsigned decimal")
            }
            let digit = UInt64(scalar.value - 48)
            let lowProduct = low.multipliedFullWidth(by: 10)
            let highProduct = high.multipliedReportingOverflow(by: 10)
            let highSum = highProduct.partialValue.addingReportingOverflow(lowProduct.high)
            let lowSum = lowProduct.low.addingReportingOverflow(digit)
            let highCarry = highSum.partialValue.addingReportingOverflow(lowSum.overflow ? 1 : 0)
            guard !highProduct.overflow && !highSum.overflow && !highCarry.overflow else {
                throw CitizenSDKError(.invalidArgument, "u128 is out of range")
            }
            high = highCarry.partialValue
            low = lowSum.partialValue
        }
        self.high = high
        self.low = low
        self.decimal = decimal
    }

    internal init(low: UInt64, high: UInt64) {
        self.low = low
        self.high = high
        self.decimal = CitizenU128.decimal(low: low, high: high)
    }

    public var description: String { decimal }

    private static func decimal(low: UInt64, high: UInt64) -> String {
        if high == 0 { return String(low) }
        var highPart = high
        var lowPart = low
        var digits: [UInt8] = []
        repeat {
            let highDivision = highPart.quotientAndRemainder(dividingBy: 10)
            let lowDivision = UInt64(10).dividingFullWidth((high: highDivision.remainder, low: lowPart))
            digits.append(UInt8(lowDivision.remainder) + 48)
            highPart = highDivision.quotient
            lowPart = lowDivision.quotient
        } while highPart != 0 || lowPart != 0
        return String(bytes: digits.reversed(), encoding: .ascii)!
    }
}

public struct CitizenBlockRef: Equatable, Sendable {
    public let hash: Data
    public let number: UInt64
    public let finality: CitizenFinality

    public init(hash: Data, number: UInt64, finality: CitizenFinality) throws {
        try Checks.require(hash.count == 32, "block hash must contain exactly 32 bytes")
        self.hash = hash
        self.number = number
        self.finality = finality
    }
}

public struct CitizenChainSyncStatus: Equatable, Sendable {
    public let peerCount: UInt64
    public let isSyncing: Bool
    public let isUsable: Bool
    public let best: CitizenBlockRef
    public let finalized: CitizenBlockRef
}

public struct CitizenBlockHeader: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let parentHash: Data
    public let stateRoot: Data
    public let extrinsicsRoot: Data
    public let digest: Data
}

public struct CitizenBlockBody: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let extrinsics: [Data]
}

public struct CitizenRuntimeContext: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let specVersion: UInt32
    public let transactionVersion: UInt32
    public let metadata: Data
}

/// 仅明确的smoldot状态传输；这不是遗留应用程序迁移信封。 / Explicit smoldot state transport only; this is not a legacy-app migration envelope.
public struct CitizenChainState: Equatable, Sendable {
    public let formatVersion: UInt32
    public let finalized: CitizenBlockRef
    public let database: Data

    public init(formatVersion: UInt32, finalized: CitizenBlockRef, database: Data) throws {
        try Checks.require(formatVersion > 0, "chain state format version must be nonzero")
        try Checks.require(finalized.finality == .finalized,
                                     "chain state anchor must be finalized")
        try Checks.require((1...256 * 1_024).contains(database.count),
                                     "chain state database is invalid")
        self.formatVersion = formatVersion
        self.finalized = finalized
        self.database = database
    }
}

public struct CitizenCapabilityStatus: Equatable, Sendable {
    public let name: CitizenCapabilityName
    public let reason: CitizenCapabilityReason
    public let supported: Bool
    public let available: Bool
    public let enabled: Bool
    public let ready: Bool
}

public struct CitizenSDKCapabilities: Equatable, Sendable {
    public let revision: UInt64
    public let statuses: [CitizenCapabilityStatus]
}

public struct CitizenAccountBalance: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let accountID: Data
    public let freeFen: CitizenU128
    public let reservedFen: CitizenU128
    public let totalFen: CitizenU128
}

public struct CitizenAccountNonce: Equatable, Sendable {
    public let bestBlock: CitizenBlockRef
    public let accountID: Data
    public let nonce: UInt64
}

public struct CitizenFeeSnapshot: Equatable, Sendable {
    public let bestBlock: CitizenBlockRef
    public let feeRateParts: UInt32
    public let minimumFeeFen: CitizenU128
    public let existentialDepositFen: CitizenU128
    public let FLAT_FEE: CitizenU128
}

public struct CitizenWalletAccount: Equatable, Sendable {
    public let index: UInt32
    public let accountID: Data
    public let cc58Address: String
    public let name: String?
    public let createdAtMillis: UInt64
    public let active: Bool
}

public struct CitizenWalletProfile: Equatable, Sendable {
    /// 独立钱包级标签，不复用账户0名称。 / Independent wallet-level label, do not reuse the account 0 name.
    public let walletName: String
    public let origin: CitizenWalletOrigin
    public let walletIndex: UInt32
    public let createdAtMillis: UInt64
    public let masterAccountID: Data
    public let activeAccountID: Data
    public let accounts: [CitizenWalletAccount]
}

/// 全局排序的冷热钱包目录中一条不含秘密的条目。 / One secret-free entry in the globally ordered hot/cold wallet catalog.
public struct CitizenWalletStateAccount: Equatable, Sendable {
    public let signMode: CitizenWalletSignMode
    public let walletIndex: UInt32
    public let accountIndex: UInt32?
    public let accountID: Data
    public let cc58Address: String
    public let name: String
    public let createdAtMillis: UInt64
    public let isDefault: Bool
}

/// 同一Core精确校验输出的公开清理目标；不含秘密引用，不授予删除权限。 / The public cleaning target of the same Core accurately checks the output; does not include secret references and does not grant deletion permissions.
public struct CitizenWalletCleanupTargets: Equatable, Sendable {
    public let accountIDs: [Data]
    public let deleteWalletWideKey: Bool
}

/// 只读异常事实，不是可签名账户；缺失地址不伪造为空地址。 / Only read abnormal facts, not a signable account; the missing address is not forged as an empty address.
public struct CitizenWalletDiagnostic: Equatable, Sendable {
    public let walletIndex: UInt32
    public let walletName: String
    public let accountID: Data
    public let cc58Address: String?
    public let diagnosticReason: UInt32
    public let signMode: CitizenWalletSignMode?
    public let cleanupTargets: CitizenWalletCleanupTargets?
}

/// 稳定的公开钱包快照；第一个账户是唯一的默认账户投影。 / Stable public wallet snapshot. The first account is the only default projection.
public struct CitizenWalletState: Equatable, Sendable {
    public let revision: UInt64
    public let hotProfile: CitizenWalletProfile?
    public let accounts: [CitizenWalletStateAccount]
    public let initializationState: UInt32
    public let cleanupPending: Bool
    /// 独立付款钱包，不改变默认账户或热钱包activeAccountID。 / Independent payment wallet, do not change the default account or hot wallet activeAccountID.
    public let activeWalletIndex: UInt32?
    public let removedAccountIDs: [Data]
    public let diagnostics: [CitizenWalletDiagnostic]

    internal init(revision: UInt64, hotProfile: CitizenWalletProfile?, accounts: [CitizenWalletStateAccount],
                  initializationState: UInt32, cleanupPending: Bool, activeWalletIndex: UInt32?,
                  removedAccountIDs: [Data] = [], diagnostics: [CitizenWalletDiagnostic] = []) {
        self.revision = revision; self.hotProfile = hotProfile; self.accounts = accounts
        self.initializationState = initializationState; self.cleanupPending = cleanupPending
        self.activeWalletIndex = activeWalletIndex; self.diagnostics = diagnostics
        self.removedAccountIDs = removedAccountIDs
    }

    public var defaultAccount: CitizenWalletStateAccount? { accounts.first }
}

public struct CitizenSignature: Equatable, Sendable {
    public let bytes: Data
    internal init(_ bytes: Data) throws {
        try Checks.require((bytes.count == 64 || bytes.count == 5261), "账户签名信封必须为 sr 的 64 字节或 PQ 的 5261 字节")
        self.bytes = bytes
    }
}

/// 独立于产品的签名输入。 有效载荷、域和QR操作是不透明的 集成应用程序拥有的协议字节。
/// Product-independent signing input. Payload, domain and QR action are opaque
/// protocol bytes owned by the integrating application.
public struct CitizenSigningIntent: Equatable, Sendable {
    public let accountID: Data
    public let payload: Data
    public let transform: CitizenSigningTransform
    public let domain: Data
    public let externalSignerTransport: CitizenExternalSignerTransport?
    public let opaqueAction: UInt16
    public let ttlSeconds: UInt64

    public init(accountID: Data, payload: Data, transform: CitizenSigningTransform,
                domain: Data = Data(),
                externalSignerTransport: CitizenExternalSignerTransport? = nil,
                opaqueAction: UInt16 = 0, ttlSeconds: UInt64 = 120) throws {
        try Checks.require(accountID.count == 32, "accountID must contain 32 bytes")
        try Checks.require((1...16 * 1_024 * 1_024).contains(payload.count),
                                     "payload must contain 1...16 MiB bytes")
        try Checks.require((1...300).contains(ttlSeconds), "ttlSeconds must be 1...300")
        try Checks.require(
            (transform == .blake2Domain && (1...32).contains(domain.count)) ||
            (transform != .blake2Domain && domain.isEmpty),
            "signing transform/domain combination is invalid"
        )
        self.accountID = accountID
        self.payload = payload
        self.transform = transform
        self.domain = domain
        self.externalSignerTransport = externalSignerTransport
        self.opaqueAction = opaqueAction
        self.ttlSeconds = ttlSeconds
    }
}

@frozen public enum CitizenSigningOutcome: Equatable, Sendable {
    case completed(accountID: Data, payloadHash: Data, signature: CitizenSignature)
    case externalPending(accountID: Data, payloadHash: Data,
                         transport: CitizenExternalSignerTransport,
                         expiresAt: UInt64, sessionID: String, transportRequest: String)
}

@frozen public enum CitizenDefaultAccountChangeOutcome: Equatable, Sendable {
    case completed(currentDefaultAccountID: Data, payloadHash: Data, committedRevision: UInt64)
    case externalPending(currentDefaultAccountID: Data, payloadHash: Data,
                         transport: CitizenExternalSignerTransport,
                         expiresAt: UInt64, sessionID: String, transportRequest: String)
}

public struct CitizenExecution: Equatable, Sendable {
    public let status: CitizenExecutionStatus
    public let reasonOrDispatchVariant: UInt32
    public let block: CitizenBlockRef?
    public let extrinsicIndex: UInt32?
    public let palletIndex: UInt8?
    public let errorIndex: UInt8?
}

/// Core 拥有的一项非持久交易准备资源的不含秘密摘要。 / Secret-free summary for one non-persistent Core-owned transaction preparation.
public struct CitizenPreparedTransaction: Equatable, Sendable {
    public let preparationID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let bestBlock: CitizenBlockRef
    public let runtimeSpecNumber: UInt32
    public let transactionFormatNumber: UInt32
    public let nonce: UInt64
}

public struct CitizenTransactionExternalSigningPending: Equatable, Sendable {
    public let executionID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let expiresAt: UInt64
    public let qrRequest: String
}

public struct CitizenTransactionExecutionCompleted: Equatable, Sendable {
    public let executionID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let transactionHash: Data
    public let resolution: CitizenTransactionResolution
    public let execution: CitizenExecution?
    public let poolRejectionReason: String?
    public let replacementHash: Data?
}

@frozen public enum CitizenTransactionExecution: Equatable, Sendable {
    case externalSigningPending(CitizenTransactionExternalSigningPending)
    case completed(CitizenTransactionExecutionCompleted)
}

/// 一个SDK提交的交易的独立于产品的公开投影。 / Product-independent public projection of one SDK-submitted transaction.
public struct CitizenTransactionHistoryRecord: Equatable, Sendable {
    public let executionID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let transactionHash: Data
    public let status: CitizenTransactionHistoryStatus
    public let block: CitizenBlockRef?
    public let execution: CitizenExecution?
    public let replacementHash: Data?
    public let createdAtMillis: UInt64
    public let updatedAtMillis: UInt64
    public let poolRejectionReason: String?
}

/// 来自SDK的仅执行存储的最新优先确定性页面。 / Newest-first deterministic page from the SDK's execution-only store.
public struct CitizenTransactionHistoryPage: Equatable, Sendable {
    public let revision: UInt64
    public let records: [CitizenTransactionHistoryRecord]
    public let nextBeforeExecutionID: String?
}

public enum CitizenAccountDerivation: UInt32, Sendable { case automatic = 0, sr25519 = 1, mldsa65 = 2 }

// 定义Apple公开错误类别、失败阶段和跨界结果检查。 / Define Apple's public error categories, failure stages, and cross-border result checks.


/// 与`citizensdk_error_code_t`逐字共享的稳定错误词汇。 / Stable error vocabulary shared verbatim with `citizensdk_error_code_t`.
public enum CitizenSDKErrorCode: Int32, CaseIterable, Sendable {
    case ok = 0
    case invalidArgument = 1
    case invalidHandle = 2
    case invalidState = 3
    case unsupported = 4
    case unavailable = 5
    case notReady = 6
    case notFound = 7
    case conflict = 8
    case integrity = 9
    case authenticationCancelled = 10
    case authenticationRequired = 11
    case keyInvalidated = 12
    case permissionDenied = 13
    case storage = 14
    case network = 15
    case decode = 16
    case timeout = 17
    case busy = 18
    case queueFull = 19
    case internalFailure = 20
    case panic = 21
    case cancelled = 22

    internal static func checked(_ rawValue: Int32) -> CitizenSDKErrorCode {
        CitizenSDKErrorCode(rawValue: rawValue) ?? .integrity
    }
}

/// 与产品无关的故障阶段与`citizensdk_failure_stage_t`逐字共享。 / Product-independent failure phase shared verbatim with `citizensdk_failure_stage_t`.
public enum CitizenSDKFailureStage: UInt32, CaseIterable, Sendable {
    case admission = 1
    case validation = 2
    case authentication = 3
    case persistence = 4
    case provider = 5
    case verification = 6
    case cancellation = 7
    case teardown = 8

    public static func defaultStage(for code: CitizenSDKErrorCode) -> Self {
        switch code {
        case .invalidArgument, .decode: return .validation
        case .authenticationCancelled, .authenticationRequired, .keyInvalidated, .permissionDenied:
            return .authentication
        case .storage: return .persistence
        case .unavailable, .network, .timeout: return .provider
        case .integrity: return .verification
        case .cancelled: return .cancellation
        case .internalFailure, .panic: return .teardown
        default: return .admission
        }
    }
}

/// 公开失败信息既不包含秘密，也不包含 Core 请求或结果身份。 / Public failures contain neither secrets nor Core request/result identities.
public struct CitizenSDKError: LocalizedError, Sendable, Equatable {
    public let code: CitizenSDKErrorCode
    public let stage: CitizenSDKFailureStage
    public let message: String
    public let method: String?
    public let sessionID: String?
    public let requestSequence: Int64?

    public init(_ code: CitizenSDKErrorCode, _ message: String,
                stage: CitizenSDKFailureStage? = nil, method: String? = nil,
                sessionID: String? = nil, requestSequence: Int64? = nil) {
        self.code = code
        self.stage = stage ?? .defaultStage(for: code)
        self.message = message
        self.method = method
        self.sessionID = sessionID
        self.requestSequence = requestSequence
    }

    public var errorDescription: String? { message }
}

internal enum Checks {
    static func requireOK(_ rawCode: Int32, _ fallback: String) throws {
        guard rawCode == CitizenSDKErrorCode.ok.rawValue else {
            throw CitizenSDKError(.checked(rawCode), Core.lastError(fallback: fallback))
        }
    }

    static func require(_ condition: @autoclosure () -> Bool, _ message: String) throws {
        guard condition() else { throw CitizenSDKError(.invalidArgument, message) }
    }
}

// 定义带单调序号的Apple公开生命周期、请求和状态事件。 / Define Apple public lifecycle, request and status events with monotonous serial numbers.


/// Apple 平台公开的无秘密事件闭集；每项携带单调序列号供调用方保持一致观察顺序。 / Closed set without secret events published on the Apple platform; each item carries a monotonous serial number for the caller to maintain a consistent observation order.
public enum CitizenSDKEvent: Equatable, Sendable {
    /// 仅无效；使用现有历史记录API读取最新状态。 / Invalidation only; read the latest state with the existing history API.
    case historyChanged(sequence: UInt64)
    /// 只使宿主回读真实钱包目录，不携带秘密或成功假设。 / Only let the host read back the real wallet directory without carrying secrets or success assumptions.
    case walletChanged(sequence: UInt64)
    case finalizedBlockChanged(sequence: UInt64, finalized: CitizenBlockRef)
    case lifecycleChanged(sequence: UInt64, lifecycle: CitizenSDKLifecycle)
    case capabilitiesChanged(sequence: UInt64, capabilities: CitizenSDKCapabilities)
}

// 校验Apple公开接口的批量大小、派生序号和输入容量边界。 / Check the batch size, derived serial number and input capacity boundary of Apple's public interface.


internal enum InputLimits {
    static let maximumBalanceAccounts = 1_990
    static let maximumSigningPayloadBytes = 16 * 1_024 * 1_024
    static let maximumWalletSecretBytes = 1_024
    static let maximumAdditionalAccounts = 1_989
    // 热序号范围与冷容量、追加批次独立；不按范围预分配账户。 / The range of the hot serial number is independent of the cold capacity and the additional batch; the account is not pre-allocated according to the scope.
    static let maximumAccountIndex: UInt32 = 19_890_604
    static let maximumWalletAccounts = 19_890_605
    static let maximumColdAccounts = 1_990
    static let maximumCatalogAccounts = maximumWalletAccounts + maximumColdAccounts
    static let maximumAccountNameUTF16Units = 128
    static let maximumStorageKeyBytes = 4 * 1_024
    static let maximumStorageBatchKeys = 1_024
    static let maximumStorageBatchKeyBytes = 1_024 * 1_024

    static func accountID(_ value: Data, label: String = "accountID") throws -> Data {
        try Checks.require(value.count == 32, "\(label) must contain exactly 32 bytes")
        return value
    }

    /// 批量余额不是历史订阅：允许空列表与重复账户，不排序或去重。 / The bulk balance is not a historical subscription: empty lists and duplicate accounts are allowed, without sorting or de-weighting.
    static func balanceAccountIDs(_ values: [Data]) throws -> [Data] {
        try Checks.require(values.count <= maximumBalanceAccounts,
                                     "accountIDs must contain 0...\(maximumBalanceAccounts) entries")
        return try values.map { try accountID($0) }
    }

    static func signingPayload(_ value: Data) throws -> Data {
        try Checks.require(value.count <= maximumSigningPayloadBytes,
                                     "sign payload exceeds \(maximumSigningPayloadBytes) bytes")
        return value
    }

    static func storageKey(_ value: Data) throws -> Data {
        try Checks.require((1...maximumStorageKeyBytes).contains(value.count),
                                     "storage key must contain 1...4 KiB")
        return value
    }

    static func storageKeys(_ values: [Data]) throws -> [Data] {
        try Checks.require((1...maximumStorageBatchKeys).contains(values.count),
                                     "storage batch must contain 1...1024 keys")
        let checked = try values.map(storageKey)
        try Checks.require(
            checked.reduce(0) { $0 + $1.count } <= maximumStorageBatchKeyBytes,
            "storage batch keys exceed 1 MiB")
        return checked
    }

    static func accountName(_ value: String) throws -> String {
        try Checks.require((1...maximumAccountNameUTF16Units).contains(value.utf16.count),
                                     "wallet account name input is too long")
        let normalized = value.trimmingCharacters(in: .whitespacesAndNewlines)
        try Checks.require(normalized == value && (1...30).contains(normalized.unicodeScalars.count),
                                     "wallet account name must contain 1...30 trimmed Unicode scalars")
        try Checks.require(!normalized.unicodeScalars.contains(where: {
            $0.value <= 0x1f || (0x7f...0x9f).contains($0.value)
        }), "wallet account name must not contain control characters")
        return normalized
    }

    static func additionalIndices(_ values: [UInt32]) throws -> [UInt32] {
        try Checks.require((1...maximumAdditionalAccounts).contains(values.count),
                                     "wallet index list must contain 1...1989 items")
        try Checks.require(Set(values).count == values.count && values.allSatisfy { (1...maximumAccountIndex).contains($0) },
                                     "wallet indices must be unique values in 1...19890604")
        return values
    }
}

// 只读C结果复制；不分配SDK实例或探测设备。 / Copy read-only C results without allocating an SDK instance or probing the device.
internal func networkOutput(_ copy:(UnsafeMutablePointer<UInt8>?,UInt64,UnsafeMutablePointer<UInt64>?)->Int32) throws -> Data {
    var count:UInt64=0
    try Checks.requireOK(copy(nil,0,&count),"网络结果查询失败")
    guard count<=16*1024*1024 else {throw CitizenSDKError(.integrity,"网络结果超限")}
    var result=Data(count:Int(count))
    try result.withUnsafeMutableBytes { raw in
        try Checks.requireOK(copy(raw.bindMemory(to:UInt8.self).baseAddress,count,&count),"网络结果复制失败")
    }
    return result
}
/// 已校验国家单文件的值快照，不暴露可变配置。 / A validated value snapshot of the single country file, exposing no mutable configuration.
public final class CitizenNetwork: @unchecked Sendable {
    public let countryCode:String
    /// 本国语言、中文、英文的全称及简称；只读自已验证的国家文件。 / Six names from the validated country file.
    public let countryName:[String:String]
    internal let data:Data
    public var configurationData:Data { data }
    public let chainID:String
    public let protocolID:String
    public let genesisHash:String
    public let cc58Prefix:UInt16
    public let tokenSymbol:String
    public let tokenDecimals:UInt8
    public init(countryCode:String,data:Data,modules:CitizenSDKModules) throws {
        try Core.validateModules(modules)
        let metadata=try Core.withViews([Data(countryCode.utf8),data]) { views in
            try networkOutput { citizensdk_validate_network(views[0],views[1],modules.rawValue,$0,$1,$2) }
        }
        guard let info=try JSONSerialization.jsonObject(with:metadata) as? [String:Any],
              let countryName=info["countryName"] as? [String:String],
              let chain=info["chainId"] as? String,let protocolID=info["protocolId"] as? String,
              let hash=info["genesisHash"] as? String,let prefix=info["cc58Format"] as? UInt16,
              let symbol=info["tokenSymbol"] as? String,let decimals=info["tokenDecimals"] as? UInt8 else {
            throw CitizenSDKError(.integrity,"国家信息格式无效")
        }
        self.countryCode=countryCode;self.data=data;self.chainID=chain;self.protocolID=protocolID
        self.countryName=countryName
        self.genesisHash=hash;self.cc58Prefix=prefix;self.tokenSymbol=symbol;self.tokenDecimals=decimals
    }
}
