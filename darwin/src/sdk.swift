// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 提供Apple公开SDK接口，协调Core实例、请求、回调和销毁排空。 / Provide public Apple SDK interfaces, coordinating Core instances, requests, callbacks, destruction, and draining.

import Foundation
internal import CitizenSDKInternal

/// 与 `citizensdk.h` 完全一致的单向拆卸合同。回调清除成功后，实例在第一次销毁调用前即进入 `destroyOnly`；此后每次重试只能调用 destroy，不得调用其他控制 API。
/// Monotonic teardown contract matching `citizensdk.h` exactly. Once callback
/// clear succeeds the instance enters `destroyOnly` before its first destroy
/// call; every later retry therefore calls destroy and no other control API.
internal final class Teardown {
    enum Phase: Equatable, Sendable {
        case live
        case monitorStopped
        case destroyOnly
        case closed
    }

    private let lock = NSLock()
    private var phase: Phase = .live
    private var teardownStarted = false

    var snapshot: (phase: Phase, teardownStarted: Bool) {
        lock.lock(); defer { lock.unlock() }
        return (phase, teardownStarted)
    }

    func requireOperational() throws {
        let state = snapshot
        guard state.phase == .live, !state.teardownStarted else {
            throw CitizenSDKError(.invalidState, "CitizenSDK is closing and accepts only teardown retry")
        }
    }

    func perform(
        unsubscribe: () throws -> Void,
        clearCallback: () throws -> Void,
        destroy: () throws -> Void,
        didDestroy: () -> Void
    ) throws {
        lock.lock(); teardownStarted = true; lock.unlock()
        while true {
            switch snapshot.phase {
            case .live:
                // 错误不是没有副作用的。 阶段 只有在后来的等效成功证实了 监视器不在。
                // An error is not guessed to be side-effect-free. The phase
                // advances only after a later idempotent success confirms the
                // monitor is absent.
                try unsubscribe()
                advance(from: .live, to: .monitorStopped)
            case .monitorStopped:
                try clearCallback()
                // 第一次 destroy 调用前持久记录该状态；BUSY 与其他所有销毁失败此时共用同一个直接重试边界。
                // Persist before the first destroy call. BUSY and every other
                // destroy failure now have the same direct-retry boundary.
                advance(from: .monitorStopped, to: .destroyOnly)
            case .destroyOnly:
                try destroy()
                advance(from: .destroyOnly, to: .closed)
                didDestroy()
                return
            case .closed:
                return
            }
        }
    }

    private func advance(from expected: Phase, to next: Phase) {
        lock.lock(); defer { lock.unlock() }
        precondition(phase == expected, "CitizenSDK ABI teardown phase drifted")
        phase = next
    }
}

/// 向 C ABI 显式交付 +1 所有权。此处刻意使用 `Unmanaged`：Core 对回调和宿主 vtable context 的借用超出普通 Swift 对象图，因此 ARC 所有权只在成功销毁后结束。
/// Explicit +1 ownership handed to the C ABI. `Unmanaged` is intentional here:
/// callback and host vtable contexts are borrowed by Core beyond Swift's normal
/// object graph, so ARC ownership ends only after successful destroy.
internal final class RetainLease<Owner: AnyObject> {
    private let lock = NSLock()
    private var retained: Unmanaged<Owner>?

    init(_ owner: Owner) { retained = Unmanaged.passRetained(owner) }

    var isArmed: Bool {
        lock.lock(); defer { lock.unlock() }
        return retained != nil
    }

    func releaseAfterSuccessfulDestroy() {
        lock.lock()
        let owner = retained
        retained = nil
        lock.unlock()
        owner?.release()
    }
}

/// 绑定 Core 借用的两个 Swift 生命周期：Host 与 Core ABI 的 +1 引用。销毁成功先清除 Host 并关闭其 SQLite 存储，再释放自持有引用；因此即使关闭后的外观对象仍存活，也不能在 Core 生命周期结束后继续持有宿主资源。
/// Couples Core's two borrowed Swift lifetimes: Host and Core's ABI
/// +1. Successful destroy clears Host first (closing its SQLite stores),
/// then releases the self-retain. A still-live closed facade therefore cannot
/// extend host resource ownership beyond Core.
internal final class BorrowedResources<Host: AnyObject, Owner: AnyObject> {
    private let lock = NSLock()
    private var host: Host?
    private var ownerLease: RetainLease<Owner>?

    init(host: Host, owner: Owner) {
        self.host = host
        ownerLease = RetainLease(owner)
    }

    var hasHost: Bool {
        lock.lock(); defer { lock.unlock() }
        return host != nil
    }

    var hostSnapshot: Host? {
        lock.lock(); defer { lock.unlock() }
        return host
    }

    var isOwnerLeaseArmed: Bool {
        lock.lock(); defer { lock.unlock() }
        return ownerLease?.isArmed == true
    }

    func releaseAfterSuccessfulDestroy() {
        lock.lock()
        // Core 已保证不再有后续回调或宿主操作。先释放 Host 再释放所有者 +1 引用，使关闭后的外观对象仍存活时，存储也会关闭。
        // Core has promised no later callback/host operation. Drop the host
        // before the owner +1 so stores close even if a closed facade remains.
        host = nil
        let lease = ownerLease
        ownerLease = nil
        lock.unlock()
        lease?.releaseAfterSuccessfulDestroy()
    }
}

/// 生产收割机和确定性XCTest使用的共享重试循环 固定装置。 生产没有尝试限制；回退上限为五秒。
/// Shared retry loop used by the production reaper and deterministic XCTest
/// fixtures. Production has no attempt limit; backoff is capped at five seconds.
internal enum SupervisedRetry {
    static func run(
        maximumAttempts: Int? = nil,
        initialDelayNanoseconds: UInt64 = 250_000_000,
        attempt: @escaping @Sendable () async -> Bool
    ) async -> Bool {
        var attempts = 0
        var delay = initialDelayNanoseconds
        while maximumAttempts == nil || attempts < maximumAttempts! {
            attempts += 1
            if await attempt() { return true }
            if delay != 0 { try? await Task.sleep(nanoseconds: delay) }
            let doubled = delay.multipliedReportingOverflow(by: 2)
            delay = doubled.overflow ? 5_000_000_000 : min(doubled.partialValue, 5_000_000_000)
        }
        return false
    }
}

internal enum SupervisedCloseAction: Equatable, Sendable {
    case stopThenClose
    case close
}

/// 为需要同步查询 Core 的状态通知提供串行交付门。C 回调仅入队并返回；没有活动交付时，close 原子停止受理，已入队工作随后跳过且不再调用 C。存在活动交付则让 close 以 BUSY 重试。
/// Serial delivery gate for state notifications that need a synchronous Core
/// query. C callbacks only enqueue and return. Close atomically stops admission
/// when no delivery is active; already-queued work is then skipped without a C
/// call, while an active delivery makes close retry with BUSY.
internal final class DeferredEventGate: @unchecked Sendable {
    struct Snapshot: Equatable, Sendable {
        let accepting: Bool
        let pending: Int
        let active: Int
    }

    private let lock = NSLock()
    private let queue: DispatchQueue
    private var accepting = true
    /// 计划工作，包括当前活跃的项目。 / Scheduled work, including the currently active item.
    private var pending = 0
    private var active = 0

    init(label: String) { queue = DispatchQueue(label: label) }
    internal init(queue: DispatchQueue) { self.queue = queue }

    var snapshot: Snapshot {
        lock.lock(); defer { lock.unlock() }
        return Snapshot(accepting: accepting, pending: pending, active: active)
    }

    @discardableResult
    func enqueue(_ work: @escaping @Sendable () -> Void) -> Bool {
        lock.lock()
        guard accepting, pending < Int.max else { lock.unlock(); return false }
        pending += 1
        lock.unlock()
        queue.async { [self] in
            guard claim() else { return }
            defer { finishActive() }
            work()
        }
        return true
    }

    /// 用`enqueue`线性化。 返回真实保证没有工作在活动， 以后的工作不能被允许，所有之前排队的工作都将跳过。
    /// Linearizes with `enqueue`. Returning true guarantees no work is active,
    /// no later work can be admitted, and all previously queued work will skip.
    func beginTeardownIfNoActiveDelivery() -> Bool {
        lock.lock(); defer { lock.unlock() }
        if !accepting { return active == 0 }
        guard active == 0 else { return false }
        accepting = false
        return true
    }

    private func claim() -> Bool {
        lock.lock(); defer { lock.unlock() }
        precondition(pending > 0, "CitizenSDK deferred event count underflowed")
        guard accepting else {
            pending -= 1
            return false
        }
        active += 1
        return true
    }

    private func finishActive() {
        lock.lock(); defer { lock.unlock() }
        precondition(active > 0 && pending > 0, "CitizenSDK deferred event count underflowed")
        active -= 1
        pending -= 1
    }
}

/// 持有被遗弃的外观对象或 Core 实例，直到其 Core 句柄成功销毁。Actor 字典是可见的恢复所有者；Core ABI 租约填补 actor 接管前的短暂交接窗口。
/// Owns abandoned facades or core instances until their Core handle reaches
/// successful destruction. Actor dictionaries are the visible recovery owner;
/// Core's ABI lease closes the short handoff interval before actor adoption.
internal actor Supervisor {
    static let shared = Supervisor()
    private var nativeEntries: [ObjectIdentifier: Core] = [:]
    private var facadeEntries: [ObjectIdentifier: CitizenSdk] = [:]

    func adopt(_ core: Core) {
        let identity = ObjectIdentifier(core)
        guard nativeEntries[identity] == nil else { return }
        nativeEntries[identity] = core
        Task { await recoverNative(identity) }
    }

    func adopt(_ facade: CitizenSdk) {
        let identity = ObjectIdentifier(facade)
        guard facadeEntries[identity] == nil else { return }
        facadeEntries[identity] = facade
        Task { await recoverFacade(identity) }
    }

    private func recoverNative(_ identity: ObjectIdentifier) async {
        guard let core = nativeEntries[identity] else { return }
        _ = await SupervisedRetry.run {
            do { try await core.supervisedClose(); return true }
            catch { return false }
        }
        nativeEntries.removeValue(forKey: identity)
    }

    private func recoverFacade(_ identity: ObjectIdentifier) async {
        guard let facade = facadeEntries[identity] else { return }
        _ = await SupervisedRetry.run {
            do { try await facade.supervisedClose(); return true }
            catch { return false }
        }
        facadeEntries.removeValue(forKey: identity)
    }
}

/// 一个 Core 句柄、回调、结果所有权及宿主 context 的唯一所有者。 / Sole owner of one Core handle, callback, result ownership and host context.
internal final class Core: @unchecked Sendable {
    private(set) var network:CitizenNetwork?
    private(set) var storageScope:String=""
    fileprivate enum DeferredStateEvent: Sendable {
        case history(sequence: UInt64)
        case wallet(sequence: UInt64)
        case finalized(sequence: UInt64, block: CitizenBlockRef)
        case capabilities(sequence: UInt64)
        case lifecycle(sequence: UInt64)
    }

    fileprivate final class Pending {
        let decode: (UInt64) throws -> Any
        let complete: (Result<Any, Error>) -> Void
        let retainsResult: Bool

        init(decode: @escaping (UInt64) throws -> Any,
             complete: @escaping (Result<Any, Error>) -> Void,
             retainsResult: Bool) {
            self.decode = decode
            self.complete = complete
            self.retainsResult = retainsResult
        }
    }

    fileprivate final class Cancellation {
        fileprivate let lock = NSLock()
        fileprivate var requestID: UInt64?
        func bind(_ value: UInt64) { lock.lock(); requestID = value; lock.unlock() }
        func value() -> UInt64? { lock.lock(); defer { lock.unlock() }; return requestID }
    }

    fileprivate let callLock = NSRecursiveLock()
    fileprivate let routerLock = NSLock()
    fileprivate let deferredStateEvents = DeferredEventGate(
        label: "org.citizen.sdk.apple.state-events"
    )
    fileprivate let teardown = Teardown()
    fileprivate var handle: UInt64
    fileprivate let selectedModules: CitizenSDKModules
    fileprivate var closed = false
    /// 在绑定回调之前安装，仅在成功销毁时持有 `callLock` 才清除；它拥有 Host 和 Core 的显式 ABI +1 引用。
    /// Installed before callback binding and cleared only under `callLock` at
    /// successful destroy. It owns Host plus Core's explicit ABI +1.
    fileprivate var abiResources: BorrowedResources<Host, Core>?
    fileprivate var pending: [UInt64: Pending] = [:]
    /// 仅在一个串行 C 受理调用尚可能合法地先回调、后让 Swift 观察到 out_request_id 的期间为 true。
    /// True only while one serialized C admission call may legally callback
    /// before its out_request_id has been observed by Swift.
    fileprivate var admissionInProgress = false
    fileprivate var earlyCompletions: [UInt64: UInt64] = [:]
    /// 包括已从映射移除、但尚未完成解码、释放及向外观观察者交付的完成批次。
    /// Includes completion batches removed from maps but not yet fully
    /// decoded, released and delivered to facade observers.
    fileprivate var queuedDeliveries = 0
    fileprivate var preparedHandles: Set<UInt64> = []
    fileprivate var preparedTransactionHandles: [String: UInt64] = [:]
    fileprivate var eventListener: ((CitizenSDKEvent) -> Void)?

    fileprivate init(handle: UInt64, modules: CitizenSDKModules) {
        self.handle = handle
        selectedModules = modules
    }

    static func open(network: CitizenNetwork?, storageRoot: URL? = nil,
                     applicationID: String? = Bundle.main.bundleIdentifier,
                     modules: CitizenSDKModules = .full) throws -> Core {
        try validateModules(modules)
        // QR不依赖存储或金库；统一资源组允许该选择使用空资源，仍由Rust校验模块。 / QR does not depend on storage or vault; the unified resource group allows the selection to use empty resources, and the module is still verified by Rust.
        let requiresNetwork=modules.contains(.chain) || modules.usesSecrets
        guard requiresNetwork == (network != nil) else {throw CitizenSDKError(.invalidArgument,"模块与国家快照不一致")}
        if let network {_ = try CitizenNetwork(countryCode:network.countryCode,data:network.data,modules:modules)}
        let needsHost = modules.contains(.chain) || modules.contains(.history) || modules.usesSecrets
        let host = needsHost
            ? try Host(root: storageRoot, applicationID: applicationID, modules: modules,network:network!)
            : nil
        var handle: UInt64 = 0
        let name = Data("CitizenSDK".utf8)
        let version = Data("1.0.0".utf8)
        let create: (UnsafePointer<citizensdk_stores_v1_t>?) -> Int32 = { stores in
            withViews([Data((network?.countryCode ?? "").utf8), network?.data ?? Data(), name, version]) { views in
                var options = citizensdk_create_options_t()
                options.struct_size = UInt32(MemoryLayout<citizensdk_create_options_t>.size)
                options.abi_version = CITIZENSDK_ABI_VERSION
                options.country_code = views[0]
                options.network_config = views[1]
                options.system_name = views[2]
                options.system_version = views[3]
                return citizensdk_create(&options,modules.rawValue,stores,&handle)
            }
        }
        let code: Int32
        if let host {
            code = host.withStores { create($0) }
        } else {
            var stores=citizensdk_stores_v1_t();stores.struct_size=UInt32(MemoryLayout<citizensdk_stores_v1_t>.size);stores.abi_version = CITIZENSDK_ABI_VERSION
            code = create(&stores)
        }
        try Checks.requireOK(code, "CitizenSDK Core creation failed")
        guard handle != 0 else { throw CitizenSDKError(.integrity, "Core returned an empty instance handle") }
        let core = Core(handle: handle, modules: modules)
        core.network=network;core.storageScope=host?.scope ?? ""
        // 暴露此对象或登记 passUnretained 回调 context 前先激活保活机制；该租约也会保活全部 Host context。
        // Arm before exposing this object or installing a passUnretained
        // callback context. The lease also keeps every Host context live.
        if let host {
            core.abiResources = BorrowedResources(host: host, owner: core)
        }
        try bindOrRecover(
            bind: {

                try core.bindCallback()
            },
            close: core.close,
            supervise: core.enqueueForSupervisedClose
        )
        return core
    }

    /// 回调安装与能力订阅共用一条初始化失败收尾路径。保留原始初始化错误；关闭失败则将仍被保活的 ABI 所有者转交监督恢复。
    /// One setup-failure convergence path for callback installation and
    /// capability subscription. The original setup error is preserved; close
    /// failure transfers the still-retained ABI owner to supervised recovery.
    internal static func bindOrRecover(
        bind: () throws -> Void,
        close: () throws -> Void,
        supervise: () -> Void
    ) throws {
        do { try bind() }
        catch {
            let original = error
            do { try close() }
            catch { supervise() }
            throw original
        }
    }

    func setEventListener(_ listener: ((CitizenSDKEvent) -> Void)?) {
        routerLock.lock(); eventListener = listener; routerLock.unlock()
    }

    func ffiHandle() throws -> UInt64 {try callLock.withLock {try requireOpen();return handle}}

    func lifecycle() throws -> CitizenSDKLifecycle {
        try callLock.withLock {
            try requireOpen()
            return try readLifecycle()
        }
    }

    func capabilities() throws -> CitizenSDKCapabilities {
        try callLock.withLock {
            try requireOpen()
            var value = citizensdk_capability_snapshot_t()
            value.struct_size = UInt32(MemoryLayout<citizensdk_capability_snapshot_t>.size)
            value.abi_version = CITIZENSDK_ABI_VERSION
            try Checks.requireOK(citizensdk_get_capabilities(handle, &value), "Core capability query failed")
            return try Read.capabilities(value)
        }
    }


    /// 只委托Core接纳外壳序号，不分配异步请求或复制计数状态。 / Only entrust Core to accept the shell serial number, and do not assign asynchronous requests or copy count status.
    func acceptRequestSequence(_ sequence: Int64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(
                citizensdk_accept_request_sequence(handle, UInt64(bitPattern: sequence)),
                "CitizenSDK request sequence admission failed")
        }
    }
    func stop() throws -> CitizenSDKOperation<Void> {
        try begin(accept: { citizensdk_stop(handle, $0) }, decode: Read.empty)
    }









    func storage(_ block: CitizenBlockRef, key: Data) throws -> CitizenSDKOperation<Data?> {
        var value = cBlock(block)
        return try withUnsafePointer(to: &value) { pointer in
            try withView(key) { view in
                try begin(accept: { citizensdk_get_storage_at(handle, pointer, view, $0) },
                          decode: Read.storage)
            }
        }
    }
    func storageBatch(_ block: CitizenBlockRef, keys: [Data]) throws -> CitizenSDKOperation<[Data?]> {
        var value = cBlock(block)
        return try withUnsafePointer(to: &value) { pointer in
            try Core.withViews(keys) { views in
                try views.withUnsafeBufferPointer { buffer in
                    try begin(accept: {
                        citizensdk_get_storage_batch_at(
                            handle, pointer, buffer.baseAddress, UInt32(buffer.count), $0)
                    }, decode: Read.storageBatch)
                }
            }
        }
    }







    func walletProfile() throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        try begin(accept: { citizensdk_get_wallet_profile(handle, $0) }, decode: Read.profile)
    }
    func walletState() throws -> CitizenSDKOperation<CitizenWalletState> {
        try begin(accept: { citizensdk_get_wallet_state(handle, $0) }, decode: Read.walletState)
    }

    func inspectWallets() throws -> CitizenSDKOperation<CitizenWalletInspection> {
        // 使用同一真实结果及原完成所有权转交，不建立第二目录或额外查库。 / Use the same real result and the original transfer of ownership, and do not establish a second directory or check the library.
        try begin(accept: { citizensdk_get_wallet_state(handle, $0) }, decode: {
            CitizenWalletInspection(owner: self, result: $0, state: try Read.walletState($0))
        }, retainsResult: true)
    }

    func releaseWalletInspection(_ result: UInt64) throws {
        try Checks.requireOK(citizensdk_result_release(result), "钱包检查资源释放失败")
    }

    func repairHotWallet(_ inspection: CitizenWalletInspection, walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try inspection.withResult(owner: self) { result in
            try begin(accept: { citizensdk_repair_hot_wallet(handle, result, walletIndex, $0) }, decode: Read.walletState)
        }
    }

    func renameDiagnosticWallet(_ inspection: CitizenWalletInspection, walletIndex: UInt32, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        try inspection.withResult(owner: self) { result in
            try withView(Data(name.utf8)) { name in
                try begin(accept: { citizensdk_rename_diagnostic_wallet(handle, result, walletIndex, name, $0) }, decode: Read.walletState)
            }
        }
    }

    func deleteDiagnosticWallet(_ inspection: CitizenWalletInspection, walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try inspection.withResult(owner: self) { result in
            try begin(accept: { citizensdk_delete_diagnostic_wallet(handle, result, walletIndex, $0) }, decode: Read.walletState)
        }
    }

    func importColdAccountID(_ accountID: Data, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        var account = try cAccount(accountID)
        let bytes = Data(name.utf8)
        return try withUnsafePointer(to: &account) { pointer in
            try withView(bytes) { view in
                try begin(accept: { citizensdk_import_cold_account_id(handle, pointer, view, $0) },
                          decode: Read.walletState)
            }
        }
    }













    /// 私有回调只借用受控显示缓冲；普通请求只解码 Empty，并持有 context 到真实终态。 / Private callbacks only borrow controlled display buffers; ordinary requests only decode Empty and hold context to the real end state.
    func openPrivateKeyView(accountID: Data, buffer: PrivateKeyReceiver)
        throws -> (UInt64, CitizenSDKOperation<Void>) {
        var account = try cAccount(accountID)
        guard let host = callLock.withLock({ abiResources?.hostSnapshot }) else {
            throw CitizenSDKError(.invalidState, "fileprivate key view host is closed")
        }
        buffer.bindAuthenticationRegistry(host.registerPrivateKeyAuthentication)
        let context = Unmanaged.passRetained(buffer)
        var view = citizensdk_private_key_receiver_v1_t()
        view.struct_size = UInt32(MemoryLayout<citizensdk_private_key_receiver_v1_t>.size)
        view.abi_version = CITIZENSDK_ABI_VERSION
        view.context = context.toOpaque()
        view.receive = { context, viewID, bytes in
            guard let context else { return CitizenSDKErrorCode.invalidArgument.rawValue }
            return Unmanaged<PrivateKeyReceiver>.fromOpaque(context)
                .takeUnretainedValue().receive(viewID: viewID, bytes: bytes)
        }
        view.settled = { context, viewID, code in
            guard let context else { return }
            Unmanaged<PrivateKeyReceiver>.fromOpaque(context)
                .takeUnretainedValue().settled(viewID: viewID, code: code)
        }
        view.authorizing = { context, viewID, operationID in
            guard let context else { return CitizenSDKErrorCode.invalidArgument.rawValue }
            return Unmanaged<PrivateKeyReceiver>.fromOpaque(context)
                .takeUnretainedValue().authorizing(viewID: viewID, hostOperationID: operationID)
        }
        do {
            var viewID: UInt64 = 0
            let operation = try withUnsafePointer(to: &account) { account in
                try begin(accept: {
                    citizensdk_private_key_open(handle, account, &view, &viewID, $0)
                }, decode: Read.empty)
            }
            operation.observe { _ in
                if let id = buffer.authenticationID { host.releasePrivateKeyAuthentication(id) }
                context.release()
            }
            return (viewID, operation)
        } catch {
            context.release()
            throw error
        }
    }

    func revealPrivateKeyView(_ viewID: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(citizensdk_private_key_reveal(handle, viewID), "fileprivate key view reveal failed")
        }
    }

    func cancelPrivateKeyView(_ viewID: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(citizensdk_private_key_cancel(handle, viewID), "fileprivate key view cancellation failed")
        }
    }

    func finishPrivateKeyView(_ viewID: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(citizensdk_private_key_finish(handle, viewID), "fileprivate key view finish failed")
        }
    }

    func isPrivateKeyAuthenticationActive(_ operationID: UInt64) -> Bool {
        callLock.withLock { abiResources?.hostSnapshot?.isAuthenticationActive(operationID) ?? false }
    }
    func setWalletPrompt(_ prompt: Vault.Prompt) throws {
        try callLock.withLock {
            try requireOpen()
            abiResources?.hostSnapshot?.setWalletPrompt(prompt)
        }
    }
    func cancelPrivateKeyAuthentication(_ operationID: UInt64) {
        let host = callLock.withLock { abiResources?.hostSnapshot }
        host?.cancelAuthentication(operationID)
    }









    func renameAccount(_ accountID: Data, name: String) throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        var account = try cAccount(accountID)
        let bytes = Data(name.utf8)
        return try withUnsafePointer(to: &account) { pointer in
            try withView(bytes) { view in
                try begin(accept: { citizensdk_rename_wallet_account(handle, pointer, view, $0) }, decode: Read.profile)
            }
        }
    }

    func deleteAccount(_ accountID: Data) throws -> CitizenSDKOperation<Void> {
        var account = try cAccount(accountID)
        return try withUnsafePointer(to: &account) { pointer in
            try begin(accept: { citizensdk_delete_wallet_account(handle, pointer, $0) }, decode: Read.empty)
        }
    }





    /// 同步借用受控输入，只返回Core校验事实，不带UI文案或规范化后的秘密。 / Synchronously borrow controlled input, only return Core verification facts, without UI copywriting or standardized secrets.
    static func validateWalletInput(_ value: String, kind: UInt32, wordCount: UInt32) throws -> CitizenWalletInputValidation {
        guard (kind == 1 && wordCount == 0) || (kind == 2 && [12, 18, 24].contains(wordCount)) else {
            throw CitizenSDKError(.invalidArgument, "wallet input kind or word count is invalid")
        }
        guard value.utf8.count <= 1_024 else { return CitizenWalletInputValidation(reason: .inputTooLong, position: nil) }
        return try withWalletInput(value) { view in
            var result = citizensdk_wallet_input_validation_v1_t()
            result.struct_size = UInt32(MemoryLayout.size(ofValue: result))
            result.abi_version = CITIZENSDK_ABI_VERSION
            try Checks.requireOK(citizensdk_validate_wallet_input(kind, view, wordCount, &result), "wallet validation failed")
            guard let reason = CitizenWalletInputReason(rawValue: result.reason),
                  (reason == .unknownWord ? result.position < 24 : result.position == UInt32.max) else {
                throw CitizenSDKError(.integrity, "wallet validation result is invalid")
            }
            return CitizenWalletInputValidation(reason: reason, position: result.position == UInt32.max ? nil : result.position)
        }
    }

    static func walletWordSuggestions(_ prefix: String) throws -> [String] {
        try withWalletInput(prefix) { input in
            var required: UInt64 = 0
            try Checks.requireOK(citizensdk_wallet_word_suggestions(input, nil, 0, &required), "word suggestions failed")
            guard required <= 128 else { throw CitizenSDKError(.integrity, "word suggestions exceed limit") }
            var output = Data(count: Int(required))
            defer { output.resetBytes(in: 0..<output.count) }
            let code = output.withUnsafeMutableBytes {
                citizensdk_wallet_word_suggestions(input, $0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &required)
            }
            try Checks.requireOK(code, "word suggestions failed")
            guard let words = String(data: output, encoding: .utf8) else { throw CitizenSDKError(.integrity, "word suggestions are not UTF-8") }
            return words.split(separator: "\n").map(String.init)
        }
    }

    fileprivate static func withWalletInput<T>(_ value: String, _ body: (citizensdk_bytes_view_t) throws -> T) throws -> T {
        guard value.utf8.count <= 1_024 else { throw CitizenSDKError(.invalidArgument, "wallet input exceeds 1024 bytes") }
        var input = Data(value.utf8)
        defer { input.resetBytes(in: 0..<input.count) }
        return try input.withUnsafeBytes { bytes in
            var view = citizensdk_bytes_view_t()
            view.data = bytes.bindMemory(to: UInt8.self).baseAddress
            view.len = UInt64(bytes.count)
            return try body(view)
        }
    }

    func reconcileWalletCleanup() throws -> CitizenSDKOperation<Void> {
        try begin(accept: { citizensdk_reconcile_wallet_cleanup(handle, $0) }, decode: Read.empty)
    }

    /// 资源或资产创建前先由核心拒绝非法组合；平台不复制模块依赖规则。 / Before the creation of resources or assets, the core rejects illegal combination; the platform does not copy the module dependency rules.
    static func validateModules(_ modules: CitizenSDKModules) throws {
        try Checks.requireOK(citizensdk_validate_modules(modules.rawValue), "Invalid CitizenSDK modules")
    }

    /// 无实例、无宿主资源的公开验签，只借用公开输入并调用同一 Rust 实现。 / Public signature verification without instance and host resources only borrows public input and calls the same Rust implementation.
    static func encodePayload(kind: UInt32, fieldsJSON: String, payload: Data) throws -> Data {
        let fields = Data(fieldsJSON.utf8)
        guard (1...6).contains(kind), fields.count <= 4096, payload.count <= 16 * 1024 * 1024 else {
            throw CitizenSDKError(.invalidArgument, "Payload input exceeds boundary")
        }
        return try withViews([fields, payload]) { views in
            try coreOutput(maximum: 16 * 1024 * 1024) { output, capacity, required in
                citizensdk_encode_signing_payload(kind, views[0], views[1], output, capacity, required)
            }
        }
    }



    static func verify(accountID: Data, signature: Data, message: Data) throws -> Bool {
        guard accountID.count == 32, (signature.count == 64 || signature.count == 5261) else {
            throw CitizenSDKError(.invalidArgument, "accountId/signature length is invalid")
        }
        var account = citizensdk_account_id_t()
        _ = withUnsafeMutableBytes(of: &account.bytes) { accountID.copyBytes(to: $0) }
        var valid: UInt8 = 0
        let code = withViews([signature, message]) { views in
            citizensdk_verify_signature(&account, views[0], views[1], &valid)
        }
        try Checks.requireOK(code, "CitizenSDK signature verification failed")
        guard valid <= 1 else { throw CitizenSDKError(.integrity, "Core returned an invalid verification result") }
        return valid == 1
    }






    /// 独立于产品的签名。 核心拥有帐户模式路由和精确 转换应用程序；此绑定仅借用有界的不透明字节。
    /// Product-independent signing. Core owns account-mode routing and exact
    /// transform application; this binding only borrows bounded opaque bytes.













    func qrParse(_ text: String) throws -> CitizenQRDocument {
        let input = Data(text.utf8)
        let canonical = try withView(input) { view in
            try qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_parse(handle, view, 0, output, capacity, required)
            }
        }
        return try CitizenQRDocument(coreJSON: qrString(canonical))
    }



    func reviewQrSignRequest(_ text: String) throws -> CitizenSDKOperation<CitizenQRReview> {
        try withView(Data(text.utf8)) { view in
            try begin(accept: { citizensdk_review_qr_sign_request(handle, view, $0) }, decode: {
                try CitizenQRReview(owner: self, result: $0, json: Read.qr($0, kind: 19))
            }, retainsResult: true)
        }
    }

    func signQrRequest(_ review: CitizenQRReview) throws -> CitizenSDKOperation<CitizenQRDocument> {
        let operation = try review.withResult(owner: self) { result in
            try begin(accept: { citizensdk_sign_qr_request(handle, result, $0) }, decode: {
                let value = try CitizenQRDocument(coreJSON: Read.qr($0, kind: 20))
                guard value.kind == 2, let request = value.signRequest, !request.isEmpty, request.utf8.count <= 65_536 else {
                    throw CitizenSDKError(.integrity, "Core QR 签名结果缺少原请求关联")
                }
                return value
            })
        }
        // Core已原子标记领取；显式release单独归还原引用，释放失败不能掩盖已接纳的签名操作。 / Core has been atomically marked for collection; explicit release is returned to the return reference separately, and the failure of release cannot cover up the accepted signature operation.
        return operation
    }











    func qrDecodeLuminanceAll(_ data: Data, width: UInt32, height: UInt32,
                              rowStride: UInt32, firstOnly: Bool = false, transport:CitizenQRTransport?=nil, progress:((Int)->Void)?=nil) throws -> [CitizenQRDocument] {
        try callLock.withLock {
            try requireQRModule()
            var required = 0
            let first = data.withUnsafeBytes { bytes in
                citizensdk_qr_image_decode_luminance_all(bytes.bindMemory(to: UInt8.self).baseAddress,
                    data.count, width, height, rowStride, nil, 0, &required)
            }
            guard first == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL, required >= 4, required <= 4 + 64 * (4 + 2_331) else {
                throw qrImageError(first, "ZXing-C++ QR decode failed")
            }
            var output = Data(count: required)
            defer { output.resetBytes(in: 0..<output.count) }
            let capacity = output.count
            let second = data.withUnsafeBytes { bytes in
                output.withUnsafeMutableBytes { destination in
                    citizensdk_qr_image_decode_luminance_all(bytes.bindMemory(to: UInt8.self).baseAddress,
                        data.count, width, height, rowStride, destination.bindMemory(to: UInt8.self).baseAddress,
                        capacity, &required)
                }
            }
            guard second == CITIZENSDK_QR_IMAGE_OK, required == capacity else { throw qrImageError(second, "ZXing-C++ QR decode failed") }
            var offset = 0
            func integer() throws -> Int {
                guard offset + 4 <= output.count else { throw CitizenSDKError(.integrity, "QR image tuple is truncated") }
                let value = (0..<4).reduce(0) { $0 | Int(output[offset + $1]) << ($1 * 8) }
                offset += 4
                return value
            }
            let count = try integer()
            guard (1...64).contains(count) else { throw CitizenSDKError(.integrity, "QR image count is invalid") }
            var documents: [CitizenQRDocument] = []
            for index in 0..<count {
                let length = try integer()
                guard (1...2_331).contains(length), offset + length <= output.count else { throw CitizenSDKError(.integrity, "QR image text length is invalid") }
                if !firstOnly || index == 0 {
                    var raw=try qrString(Data(output[offset..<offset + length]))
                    if let transport,raw.lowercased().hasPrefix("ur:") {
                        let frame=try transport.next(raw);progress?(frame.progress)
                        guard frame.complete else {throw CitizenSDKError(.busy,"QR frames pending")}
                        raw=frame.text
                    }
                    documents.append(try qrParse(raw))
                }
                offset += length
            }
            guard offset == output.count else { throw CitizenSDKError(.integrity, "QR image tuple has trailing bytes") }
            return documents
        }
    }



    fileprivate func qrOutput(maximum: UInt64,
                          _ call: (UnsafeMutablePointer<UInt8>?, UInt64,
                                   UnsafeMutablePointer<UInt64>) -> Int32) throws -> Data {
        try callLock.withLock {
            try requireOpen()
            return try Self.coreOutput(maximum: maximum, call)
        }
    }

    /// 同一结果复制实现同时服务QR与无实例载荷编码，不复制算法或改变输出上限。 / The same result replication realizes simultaneous service QR and no instance load coding, without copying the algorithm or changing the output upper limit.
    fileprivate static func coreOutput(maximum: UInt64,
                          _ call: (UnsafeMutablePointer<UInt8>?, UInt64,
                                   UnsafeMutablePointer<UInt64>) -> Int32) throws -> Data {
            var required: UInt64 = 0
            try Checks.requireOK(call(nil, 0, &required), "QR output query failed")
            guard required > 0, required <= maximum, required <= UInt64(Int.max) else {
                throw CitizenSDKError(.integrity, "QR output length is invalid")
            }
            var output = Data(count: Int(required))
            let code = output.withUnsafeMutableBytes {
                call($0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &required)
            }
            try Checks.requireOK(code, "QR output copy failed")
            guard required == UInt64(output.count) else { throw CitizenSDKError(.integrity, "QR output length changed") }
            return output
    }

    fileprivate func qrString(_ data: Data) throws -> String {
        guard let value = String(data: data, encoding: .utf8), !value.isEmpty else {
            throw CitizenSDKError(.integrity, "QR output is not UTF-8")
        }
        return value
    }

    func requireQRModule() throws {
        try callLock.withLock {
            try requireOpen()
            guard selectedModules.contains(.qr) else {
                throw CitizenSDKError(.unsupported, "CitizenSDK QR module is not enabled")
            }
        }
    }

    fileprivate func qrImageError(_ status: citizensdk_qr_image_status_t,
                              _ fallback: String) -> CitizenSDKError {
        let code: CitizenSDKErrorCode = switch status {
        case CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT, CITIZENSDK_QR_IMAGE_CAPACITY_EXCEEDED: .invalidArgument
        case CITIZENSDK_QR_IMAGE_NO_CODE: .notFound
        case CITIZENSDK_QR_IMAGE_MULTIPLE_CODES: .conflict
        case CITIZENSDK_QR_IMAGE_INVALID_UTF8: .decode
        default: .internalFailure
        }
        return CitizenSDKError(code, fallback)
    }



    func cancelPreparedTransaction(_ preparationID: String) throws {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock()
            let prepared = preparedTransactionHandles.removeValue(forKey: preparationID)
            routerLock.unlock()
            guard let prepared else {
                throw CitizenSDKError(.notFound, "Transaction preparation was not found")
            }
            let status = citizensdk_prepared_transaction_release(handle, prepared)
            guard status == CITIZENSDK_OK else {
                routerLock.lock()
                preparedTransactionHandles[preparationID] = prepared
                routerLock.unlock()
                try Checks.requireOK(status, "prepared transaction release failed")
                return
            }
        }
    }

    func executePreparedTransaction(_ preparationID: String)
        throws -> CitizenSDKOperation<CitizenTransactionExecution> {
        routerLock.lock()
        let prepared = preparedTransactionHandles.removeValue(forKey: preparationID)
        routerLock.unlock()
        guard let prepared else {
            throw CitizenSDKError(.notFound, "Transaction preparation was not found")
        }
        do {
            return try begin(
                accept: { citizensdk_execute_prepared_transaction(handle, prepared, $0) },
                decode: Read.transactionExecution)
        } catch {
            // 当有界入场同步失败时，Core 会保留准备好的句柄。 / Core retains the prepared handle when bounded admission fails synchronously.
            routerLock.lock()
            preparedTransactionHandles[preparationID] = prepared
            routerLock.unlock()
            throw error
        }
    }

    func consumePreparedTransactionQrResponse(_ executionID: String, response: String)
        throws -> CitizenSDKOperation<CitizenTransactionExecution> {
        var identifier = try cExecutionID(executionID)
        return try withUnsafePointer(to: &identifier) { pointer in
            try withView(Data(response.utf8)) { responseView in
                try begin(
                    accept: {
                        citizensdk_transaction_execution_consume_qr_response(
                            handle, pointer, responseView, $0)
                    },
                    decode: Read.transactionExecution)
            }
        }
    }

    func cancelPreparedTransactionExecution(_ executionID: String) throws {
        var identifier = try cExecutionID(executionID)
        try withUnsafePointer(to: &identifier) { pointer in
            try Checks.requireOK(
                citizensdk_transaction_execution_cancel(handle, pointer),
                "transaction execution cancel failed")
        }
    }

    fileprivate func cExecutionID(_ value: String) throws -> citizensdk_transaction_execution_id_t {
        guard value.range(of: #"^0x[0-9a-f]{32}$"#, options: .regularExpression) != nil else {
            throw CitizenSDKError(.invalidArgument, "executionID is invalid")
        }
        var result = citizensdk_transaction_execution_id_t()
        let bytes = stride(from: 2, to: value.count, by: 2).compactMap { offset -> UInt8? in
            let start = value.index(value.startIndex, offsetBy: offset)
            let end = value.index(start, offsetBy: 2)
            return UInt8(value[start..<end], radix: 16)
        }
        guard bytes.count == 16 else { throw CitizenSDKError(.invalidArgument, "executionID is invalid") }
        withUnsafeMutableBytes(of: &result.bytes) { $0.copyBytes(from: bytes) }
        return result
    }













    func copyPreparedMnemonic(_ prepared: UInt64) throws -> SensitiveBytes {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock(); let owned = preparedHandles.contains(prepared); routerLock.unlock()
            guard owned else { throw CitizenSDKError(.invalidHandle, "prepared wallet is unknown") }
            var required: UInt64 = 0
            try Checks.requireOK(
                citizensdk_prepared_wallet_copy_mnemonic(handle, prepared, nil, 0, &required),
                "prepared wallet mnemonic size query failed"
            )
            guard required <= 1_024 else { throw CitizenSDKError(.integrity, "prepared mnemonic exceeds the wallet contract") }
            let output = SensitiveBytes(count: Int(required))
            var confirmed = required
            let code = output.withUnsafeMutableBytes { bytes in
                citizensdk_prepared_wallet_copy_mnemonic(handle, prepared,
                                                         bytes.bindMemory(to: UInt8.self).baseAddress,
                                                         UInt64(bytes.count), &confirmed)
            }
            do {
                try Checks.requireOK(code, "prepared wallet mnemonic copy failed")
                guard confirmed == required else { throw CitizenSDKError(.integrity, "prepared mnemonic length changed") }
                return output
            } catch {
                output.clear()
                throw error
            }
        }
    }

    func commitPrepared(_ prepared: UInt64) throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock(); let owned = preparedHandles.contains(prepared); routerLock.unlock()
            guard owned else { throw CitizenSDKError(.invalidHandle, "prepared wallet is unknown") }
            let operation = try begin(accept: { citizensdk_commit_wallet_creation(handle, prepared, $0) },
                                      decode: Read.profile)
            routerLock.lock(); preparedHandles.remove(prepared); routerLock.unlock()
            return operation
        }
    }

    func releasePrepared(_ prepared: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock(); let owned = preparedHandles.contains(prepared); routerLock.unlock()
            guard owned else { return }
            try Checks.requireOK(citizensdk_prepared_wallet_release(handle, prepared), "prepared wallet release failed")
            routerLock.lock(); preparedHandles.remove(prepared); routerLock.unlock()
        }
    }

    func close() throws {
        var prepared: Set<UInt64> = []
        var preparedTransactions: [String] = []
        try Self.withCheckpointSafeCloseGate(
            lock: callLock,
            checkpointRequired: {
                if closed { return false }
                routerLock.lock()
                let isBusy = !pending.isEmpty || !earlyCompletions.isEmpty || queuedDeliveries != 0
                prepared = preparedHandles
                preparedTransactions = preparedTransactionHandles.keys.sorted()
                routerLock.unlock()
                guard !isBusy else {
                    throw CitizenSDKError(.busy, "CitizenSDK has accepted work that has not completed")
                }
                return !teardown.snapshot.teardownStarted
            },
            lifecycle: readLifecycle
        ) {
            if closed { return }
            for identifier in preparedTransactions {
                try cancelPreparedTransaction(identifier)
                routerLock.lock()
                let removed = preparedTransactionHandles[identifier] == nil
                routerLock.unlock()
                guard removed else {
                    throw CitizenSDKError(.integrity, "prepared transaction release did not commit")
                }
            }
            try Self.releasePreparedBeforeDestroy(
                prepared.sorted(),
                release: { try releasePrepared($0) },
                destroy: {
                    guard deferredStateEvents.beginTeardownIfNoActiveDelivery() else {
                        throw CitizenSDKError(.busy, "CitizenSDK state event delivery is active")
                    }
                    try teardown.perform(
                        unsubscribe: {
                            try Checks.requireOK(
                                citizensdk_unsubscribe_capability_changes(handle),
                                "Core capability monitor could not stop"
                            )
                        },
                        clearCallback: {
                            try Checks.requireOK(
                                citizensdk_set_event_callback(handle, nil, nil),
                                "Core callback could not be cleared"
                            )
                        },
                        destroy: {
                            try Checks.requireOK(
                                citizensdk_destroy(handle),
                                "CitizenSDK Core destruction failed"
                            )
                        },
                        didDestroy: { finishSuccessfulDestroy() }
                    )
                }
            )
        }
    }

    /// 将权威生命周期检查及全部后续关闭工作与每个请求的受理操作串行化。测试注入同一个递归锁，证明并发 start 不能越过此检查点。
    /// Serializes the authoritative lifecycle check and all subsequent close
    /// work with every request admission. Tests inject the same recursive lock
    /// to prove a concurrent start cannot cross this checkpoint.
    internal static func withCheckpointSafeCloseGate<T>(
        lock: NSRecursiveLock,
        checkpointRequired: () throws -> Bool,
        lifecycle: () throws -> CitizenSDKLifecycle,
        body: () throws -> T
    ) throws -> T {
        try lock.withLock {
            if try checkpointRequired() { try requireCheckpointSafeForClose(lifecycle()) }
            return try body()
        }
    }

    /// 对运行中的 provider，Rust shutdown 是破坏性关闭；第一次 ABI 拆卸调用之前必须先正常停止并完成检查点持久化。
    /// Rust shutdown is destructive for a running provider; graceful stop and
    /// checkpoint completion must precede the first ABI teardown call.
    internal static func requireCheckpointSafeForClose(_ lifecycle: CitizenSDKLifecycle) throws {
        switch lifecycle {
        case .created, .stopped, .startFailed:
            return
        case .running:
            throw CitizenSDKError(.invalidState, "A running CitizenSDK must complete stop before close")
        case .starting, .importingState:
            throw CitizenSDKError(.busy, "CitizenSDK lifecycle transition is still running")
        case .disposed:
            throw CitizenSDKError(.invalidState, "Core reported disposed before core destruction")
        }
    }

    /// 恢复没有公共外墙。 实时运行实例首次尝试 正常的检查站停止；部分拆解跳过每个生命周期 查询/控制并直接恢复相位机。
    /// Recovery owns no public facade. A live running instance first attempts
    /// the normal checkpointing stop; partial teardown skips every lifecycle
    /// query/control and resumes the phase machine directly.
    func supervisedClose() async throws {
        switch try Self.supervisedCloseAction(
            teardownStarted: teardown.snapshot.teardownStarted,
            lifecycle: self.lifecycle
        ) {
        case .stopThenClose:
            // 停止或检查点失败可重试，绝不能静默降级为对仍运行实例的破坏性拆卸。
            // Stop/checkpoint failure is retryable and must not silently
            // degrade into destructive teardown of a still-running instance.
            try await stop().value()
        case .close:
            break
        }
        try close()
    }

    /// 依据权威 C 生命周期选择恢复路径，绝不依赖外观层延后收到事件的缓存。查询失败在拆卸开始前传播；已经部分拆卸时，跳过后续全部控制调用。
    /// Chooses recovery from the authoritative C lifecycle, never the facade's
    /// eventually-delivered event cache. Query failure is propagated before
    /// teardown begins; partial teardown bypasses every further control call.
    internal static func supervisedCloseAction(
        teardownStarted: Bool,
        lifecycle: () throws -> CitizenSDKLifecycle
    ) throws -> SupervisedCloseAction {
        if teardownStarted { return .close }
        switch try lifecycle() {
        case .running:
            return .stopThenClose
        case .starting, .importingState:
            throw CitizenSDKError(.busy, "CitizenSDK lifecycle transition is still running")
        case .created, .stopped, .startFailed, .disposed:
            return .close
        }
    }

    func enqueueForSupervisedClose() {
        Task { await Supervisor.shared.adopt(self) }
    }

    var teardownStarted: Bool { teardown.snapshot.teardownStarted }

    /// 只有全部准备资源所有者释放后才能销毁。释放失败立即停止拆卸，保留 Core 的准备资源集合，并允许稍后对同一存活 Core 重试 `close()`。
    /// Destruction is strictly after every prepared owner is released. A
    /// release failure stops teardown, leaves Core's prepared set intact and
    /// permits a later `close()` retry on the same live Core.
    internal static func releasePreparedBeforeDestroy(
        _ prepared: [UInt64],
        release: (UInt64) throws -> Void,
        destroy: () throws -> Void
    ) throws {
        for handle in prepared { try release(handle) }
        try destroy()
    }

    fileprivate func bindCallback() throws {
        try Checks.requireOK(
            citizensdk_set_event_callback(handle, eventCallback,
                                           Unmanaged.passUnretained(self).toOpaque()),
            "Core callback binding failed"
        )
        try Checks.requireOK(
            citizensdk_subscribe_capability_changes(handle),
            "Core capability subscription failed"
        )
    }

    fileprivate func begin<T: Sendable>(accept: (UnsafeMutablePointer<UInt64>) -> Int32,
                                    decode: @escaping (UInt64) throws -> T,
                                    retainsResult: Bool = false) throws -> CitizenSDKOperation<T> {
        try callLock.withLock {
            try requireOpen()
            let cancellation = Cancellation()
            let operationID = try OperationIdentifiers.shared.allocate()
            let operation = CitizenSDKOperation<T>(operationID: operationID) { [weak self, cancellation] in
                guard let self, let request = cancellation.value() else { return false }
                return try self.cancel(request)
            }
            routerLock.lock()
            guard !admissionInProgress, earlyCompletions.isEmpty else {
                routerLock.unlock()
                throw CitizenSDKError(.integrity, "Core admission router is not quiescent")
            }
            admissionInProgress = true
            routerLock.unlock()

            var requestID: UInt64 = 0
            let code = accept(&requestID)
            let pending = Pending(
                decode: { try decode($0) },
                complete: { result in
                    operation.complete(result.flatMap { value in
                        guard let typed = value as? T else {
                            return .failure(CitizenSDKError(.integrity, "Core result type drifted"))
                        }
                        return .success(typed)
                    })
                },
                retainsResult: retainsResult
            )
            routerLock.lock()
            admissionInProgress = false
            let accepted = code == 0 && requestID != 0 && self.pending[requestID] == nil
            let completion = accepted ? earlyCompletions.removeValue(forKey: requestID) : nil
            let ownsEarlyDelivery = accepted && completion != nil
            if ownsEarlyDelivery { queuedDeliveries += 1 }
            let rejectedCompletions = Array(earlyCompletions.values)
            earlyCompletions.removeAll(keepingCapacity: true)
            if accepted && completion == nil { self.pending[requestID] = pending }
            routerLock.unlock()
            rejectedCompletions.forEach { _ = citizensdk_result_release($0) }

            if code != 0 { try Checks.requireOK(code, "Core request was rejected") }
            guard requestID != 0 else { throw CitizenSDKError(.integrity, "Core returned an empty request identity") }
            guard accepted else { throw CitizenSDKError(.integrity, "Core reused an active request identity") }
            cancellation.bind(requestID)
            defer {
                if ownsEarlyDelivery {
                    routerLock.lock(); queuedDeliveries -= 1; routerLock.unlock()
                }
            }
            if let completion { routeCompletion(result: completion, pending: pending) }
            return operation
        }
    }

    fileprivate func cancel(_ requestID: UInt64) throws -> Bool {
        try callLock.withLock {
            try requireOpen()
            let code = citizensdk_cancel_request(handle, requestID)
            if code == CitizenSDKErrorCode.unsupported.rawValue { return false }
            try Checks.requireOK(code, "Core cancellation was rejected")
            return true
        }
    }

    fileprivate func receive(_ event: citizensdk_event_t) {
        switch event.event_type {
        case 1:
            var release: UInt64?
            routerLock.lock()
            if let pending = pending.removeValue(forKey: event.request_id) {
                // 移除与交付所有权在同一次路由锁提交中完成。因此 close 必定看到 `pending` 或已排队交付，即使完成观察者同步恢复或重入，也不能与回调拆卸重叠。
                // Removal and delivery ownership are one router-lock commit.
                // Close therefore observes either `pending` or queued delivery,
                // so even a synchronously resumed/reentrant completion observer
                // cannot overlap callback teardown.
                queuedDeliveries += 1
                routerLock.unlock(); routeCompletion(result: event.result, pending: pending)
                routerLock.lock(); queuedDeliveries -= 1; routerLock.unlock()
            } else if admissionInProgress {
                if earlyCompletions[event.request_id] == nil {
                    earlyCompletions[event.request_id] = event.result
                } else {
                    release = event.result
                }
                routerLock.unlock()
            } else {
                release = event.result
                routerLock.unlock()
            }
            if let release { _ = citizensdk_result_release(release) }
        case 2:
            // Flutter/Darwin 不再暴露已移除的便捷转账入口；原始 Core watch 结果仍保有所属所有权，并在此释放。
            // Flutter/Darwin no longer exposes the removed transfer convenience
            // route. Raw Core watch results remain owned and are released here.
            if event.result != 0 { _ = citizensdk_result_release(event.result) }
        case 3:
            enqueueDeferredStateEvent(.capabilities(sequence: event.sequence))
        case 4:
            enqueueDeferredStateEvent(.lifecycle(sequence: event.sequence))
        case 5:
            guard event.request_id == 0, event.result == 0,
                  event.capability_revision == 0, event.reserved == 0 else { return }
            enqueueDeferredStateEvent(.history(sequence: event.sequence))
        case 7:
            guard event.request_id == 0, event.result == 0,
                  event.capability_revision == 0, event.reserved == 0 else { return }
            enqueueDeferredStateEvent(.wallet(sequence: event.sequence))
        case 6:
            guard event.request_id == 0, event.result != 0,
                  event.capability_revision == 0, event.reserved == 0 else {
                if event.result != 0 { _ = citizensdk_result_release(event.result) }
                return
            }
            do {
                let block = try Read.block(event.result)
                guard block.finality == .finalized else {
                    throw CitizenSDKError(.integrity, "Core finalized event carried a best block")
                }
                _ = citizensdk_result_release(event.result)
                enqueueDeferredStateEvent(.finalized(sequence: event.sequence, block: block))
            } catch {
                _ = citizensdk_result_release(event.result)
            }
        default:
            if event.result != 0 { _ = citizensdk_result_release(event.result) }
        }
    }

    fileprivate func routeCompletion(result: UInt64, pending: Pending) {
        let outcome: Result<Any, Error>
        do { outcome = .success(try pending.decode(result)) }
        catch { outcome = .failure(error) }
        if pending.retainsResult, case .success = outcome {
            // 只有 QrReview 转移结果所有权，内部 owner 在确认接纳或取消后释放。 / Only QrReview transfers the ownership of the results, and the internal owner is released after confirming the acceptance or cancellation.
            pending.complete(outcome)
            return
        }
        let release = citizensdk_result_release(result)
        if release != 0, case .success = outcome {
            pending.complete(.failure(CitizenSDKError(.integrity, "Core result ownership could not be released")))
        } else {
            pending.complete(outcome)
        }
    }

    /// 仅在 C 回调返回后运行。交付门和 `callLock` 将其与 close 线性化：要么本次查询拥有活动交付，close 返回 BUSY；要么拆卸先获执行权，本工作被跳过。
    /// Runs only after the C callback has returned. The delivery gate and
    /// `callLock` linearize against close: either this query owns an active
    /// delivery and close returns BUSY, or teardown wins and the work is skipped.
    fileprivate func enqueueDeferredStateEvent(_ event: DeferredStateEvent) {
        deferredStateEvents.enqueue { [self] in
            do {
                switch event {
                case let .history(sequence):
                    publish(.historyChanged(sequence: sequence))
                case let .wallet(sequence):
                    publish(.walletChanged(sequence: sequence))
                case let .finalized(sequence, block):
                    publish(.finalizedBlockChanged(sequence: sequence, finalized: block))
                case let .capabilities(sequence):
                    publish(.capabilitiesChanged(sequence: sequence, capabilities: try capabilities()))
                case let .lifecycle(sequence):
                    publish(.lifecycleChanged(sequence: sequence, lifecycle: try lifecycle()))
                }
            } catch {
                // 生命周期状态可以同步查询。 失败或 拆解式通知是故意不发明的。
                // Lifecycle state is synchronously queryable. A failed or
                // teardown-raced notification is deliberately not invented.
            }
        }
    }

    fileprivate func publish(_ event: CitizenSDKEvent) {
        routerLock.lock(); let listener = eventListener; routerLock.unlock()
        listener?(event)
    }

    fileprivate func requireOpen() throws {
        if closed || handle == 0 { throw CitizenSDKError(.invalidState, "CitizenSDK core bridge is closed") }
        try teardown.requireOperational()
    }

    /// 呼叫者持有`callLock`（直接或递归），因此返回的值 不能竞速申请入场或第一个拆解阶段。
    /// Caller holds `callLock` (directly or recursively), so the returned value
    /// cannot race request admission or the first teardown phase.
    fileprivate func readLifecycle() throws -> CitizenSDKLifecycle {
        var value: UInt32 = 0
        try Checks.requireOK(citizensdk_get_lifecycle(handle, &value), "Core lifecycle query failed")
        guard let lifecycle = CitizenSDKLifecycle(rawValue: value) else {
            throw CitizenSDKError(.integrity, "Core returned an unknown lifecycle")
        }
        return lifecycle
    }

    fileprivate func finishSuccessfulDestroy() {
        handle = 0
        closed = true
        routerLock.lock(); eventListener = nil; routerLock.unlock()
        // 仅在持有 `callLock` 的 `close()` 内调用。即使公开外观对象随后仍有强引用，Host 及其 SQLite 存储也必须恰在 Core 成功销毁时结束。
        // Called only from `close()` while `callLock` is held. Host (and
        // its SQLite stores) ends exactly at successful Core destruction, even
        // when the public facade remains strongly reachable afterward.
        let resources = abiResources
        abiResources = nil
        resources?.releaseAfterSuccessfulDestroy()
    }

    fileprivate func cAccount(_ data: Data) throws -> citizensdk_account_id_t {
        let checked = try InputLimits.accountID(data)
        var output = citizensdk_account_id_t()
        _ = withUnsafeMutableBytes(of: &output.bytes) { checked.copyBytes(to: $0) }
        return output
    }

    fileprivate func cBlock(_ block: CitizenBlockRef) -> citizensdk_block_ref_t {
        var output = citizensdk_block_ref_t()
        output.struct_size = UInt32(MemoryLayout<citizensdk_block_ref_t>.size)
        output.abi_version = CITIZENSDK_ABI_VERSION
        _ = withUnsafeMutableBytes(of: &output.hash) { block.hash.copyBytes(to: $0) }
        output.number = block.number
        output.finality = block.finality.rawValue
        output.reserved = 0
        return output
    }

    fileprivate func withAccounts<T>(_ values: [Data], body: (UnsafePointer<citizensdk_account_id_t>?, UInt32) throws -> T) throws -> T {
        let accounts = try values.map(cAccount)
        return try accounts.withUnsafeBufferPointer { try body($0.baseAddress, UInt32($0.count)) }
    }

    fileprivate func withSensitiveViews<T>(_ first: SensitiveBytes, _ second: SensitiveBytes,
                                       body: (citizensdk_bytes_view_t, citizensdk_bytes_view_t) throws -> T) rethrows -> T {
        try first.withUnsafeBytes { a in try second.withUnsafeBytes { b in
            var av = citizensdk_bytes_view_t(); av.data = a.bindMemory(to: UInt8.self).baseAddress; av.len = UInt64(a.count)
            var bv = citizensdk_bytes_view_t(); bv.data = b.bindMemory(to: UInt8.self).baseAddress; bv.len = UInt64(b.count)
            return try body(av, bv)
        } }
    }

    internal static func withViews<T>(_ values: [Data], body: ([citizensdk_bytes_view_t]) throws -> T) rethrows -> T {
        func descend(_ index: Int, _ collected: [citizensdk_bytes_view_t]) throws -> T {
            if index == values.count { return try body(collected) }
            return try values[index].withUnsafeBytes { bytes in
                var view = citizensdk_bytes_view_t(); view.data = bytes.bindMemory(to: UInt8.self).baseAddress; view.len = UInt64(bytes.count)
                return try descend(index + 1, collected + [view])
            }
        }
        return try descend(0, [])
    }

    fileprivate func withView<T>(_ value: Data, body: (citizensdk_bytes_view_t) throws -> T) rethrows -> T {
        try value.withUnsafeBytes { bytes in
            var view = citizensdk_bytes_view_t(); view.data = bytes.bindMemory(to: UInt8.self).baseAddress; view.len = UInt64(bytes.count)
            return try body(view)
        }
    }

    static func lastError(fallback: String) -> String {
        var required: UInt64 = 0
        guard citizensdk_last_error_copy(nil, 0, &required) == 0, required <= UInt64(Int.max) else { return fallback }
        var bytes = Data(count: Int(required))
        var confirmed = required
        let code = bytes.withUnsafeMutableBytes {
            citizensdk_last_error_copy($0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &confirmed)
        }
        guard code == 0, confirmed == required, let value = String(data: bytes, encoding: .utf8), !value.isEmpty else { return fallback }
        return value
    }
}

private func eventCallback(_ context: UnsafeMutableRawPointer?,
                                     _ event: UnsafePointer<citizensdk_event_t>?) {
    guard let context, let event else { return }
    Unmanaged<Core>.fromOpaque(context).takeUnretainedValue().receive(event.pointee)
}

private extension NSRecursiveLock {
    func withLock<T>(_ body: () throws -> T) rethrows -> T {
        lock(); defer { unlock() }
        return try body()
    }
}

import CoreGraphics
import ImageIO

/// 同实例真实钱包快照的拥有者；释放与接纳共用锁，不暴露Core句柄。 / The owner of the real wallet snapshot of the same instance; release and accept shared locks without exposing the Core handle.
public final class CitizenWalletInspection: @unchecked Sendable {
    public let state: CitizenWalletState
    private let owner: Core
    private let lock = NSLock()
    private var result: UInt64
    private var released: ((CitizenWalletInspection) -> Void)?
    internal init(owner: Core, result: UInt64, state: CitizenWalletState) {
        self.owner = owner; self.result = result; self.state = state
    }
    internal func withResult<T>(owner: Core, _ body: (UInt64) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        guard self.owner === owner, result != 0 else { throw CitizenSDKError(.invalidState, "钱包检查资源已释放或跨实例") }
        return try body(result)
    }
    internal func onRelease(_ handler: @escaping (CitizenWalletInspection) -> Void) {
        lock.lock(); defer { lock.unlock() }; released = handler
    }
    public func repairHot(walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try owner.repairHotWallet(self, walletIndex: walletIndex)
    }
    public func rename(walletIndex: UInt32, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        try owner.renameDiagnosticWallet(self, walletIndex: walletIndex, name: InputLimits.accountName(name))
    }
    public func delete(walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try owner.deleteDiagnosticWallet(self, walletIndex: walletIndex)
    }
    public func release() throws {
        lock.lock()
        if result != 0 {
            do { try owner.releaseWalletInspection(result) }
            catch { lock.unlock(); throw error }
            result = 0
        }
        let handler = released; released = nil; lock.unlock()
        handler?(self)
    }
    deinit { try? release() }
}

/// 一个CitizenSDK核心实例的原生Swift立面。 / Native Swift facade for one CitizenSDK Core instance.
///
/// 不暴露Core裸句柄，不提供页面或窗口。显式钱包输入和受控备份资源可短时 / Do not expose Core bare handles, and do not provide pages or windows. Emplicit wallet input and controlled backup resources can be short-time
/// 携带敏感内容；普通签名只引用SDK金库，界面与展示文案由宿主负责。 / Carry sensitive content; ordinary signatures only refer to the SDK vault, and the host is responsible for the interface and display copy.
public final class CitizenSdk: @unchecked Sendable {
    @_spi(CitizenSDKFlutter) public func detachFfi() {
        let core=self.core
if let handle=try? core.ffiHandle(){_ = citizensdk_detach(handle)}}
    @_spi(CitizenSDKFlutter) public func ffiHandle() throws -> UInt64 {
        let core=self.core
return try core.ffiHandle()}
    @_spi(CitizenSDKFlutter) public func setWalletPrompt(addAccounts: String, authorize: String, cancel: String) throws {
        try core.setWalletPrompt(Vault.Prompt(addAccounts: addAccounts, authorize: authorize, cancel: cancel))
    }
    public let sessionID = UUID().uuidString
    private let stateLock = NSLock()
    private let core: Core
    private var lifecycleValue: CitizenSDKLifecycle
    private var closed = false
    private var resourcesClosing = false
    private var preparedWallets: [ObjectIdentifier: CitizenSDKPreparedWallet] = [:]
    private var privateKeys: [ObjectIdentifier: CitizenSDKPrivateKey] = [:]
    private var qrReviews: [ObjectIdentifier: CitizenQRReview] = [:]
    private var qrTransports: [ObjectIdentifier: CitizenQRTransport] = [:]
    private var walletInspections: [ObjectIdentifier: CitizenWalletInspection] = [:]
    private var qrCaptures: [ObjectIdentifier: CitizenSDKQrCapture] = [:]
    private var eventHandler: ((CitizenSDKEvent) -> Void)?

    private init(core: Core, lifecycle: CitizenSDKLifecycle) {
        self.core = core
        lifecycleValue = lifecycle
        CloseGate.shared.registerOpen(self)
    }

    /// 钱包、签名和链先校验国家快照；纯QR不读取国家文件。 / Wallet, signing and chain validate the national snapshot first; QR-only reads no national file.
    public var network:CitizenNetwork? {core.network}
    public var storageScope:String {core.storageScope}
    public static func prepareNetwork(countryCode:String,modules:CitizenSDKModules = .full) throws -> CitizenNetwork {
        try Core.validateModules(modules)
        return try CitizenNetwork(countryCode:countryCode,data:Assets.load(countryCode:countryCode),modules:modules)
    }
    public static func open(modules:CitizenSDKModules = .full,network:CitizenNetwork? = nil,storageRoot:URL? = nil) throws -> CitizenSdk {
        try Core.validateModules(modules)
        let selected=modules.contains(.chain) || modules.usesSecrets
            ? try network ?? prepareNetwork(countryCode:"CN",modules:modules):nil
        if selected == nil && network != nil {throw CitizenSDKError(.invalidArgument,"纯QR不接收网络")}
        return try finishOpen(Core.open(network:selected,storageRoot:storageRoot,modules:modules))
    }
    internal static func open(storageRoot:URL,applicationID:String?,network:CitizenNetwork? = nil,modules:CitizenSDKModules = .full) throws -> CitizenSdk {
        let selected=modules.contains(.chain) || modules.usesSecrets
            ? try network ?? prepareNetwork(countryCode:"CN",modules:modules):nil
        return try finishOpen(Core.open(network:selected,storageRoot:storageRoot,applicationID:applicationID,modules:modules))
    }

    private static func finishOpen(_ core: Core) throws -> CitizenSdk {
        return try finalizeOpen(
            lifecycle: core.lifecycle,
            install: { lifecycle in
            let sdk = CitizenSdk(core: core, lifecycle: lifecycle)
            core.setEventListener { [weak sdk] event in sdk?.receive(event) }
            return sdk
            },
            cleanup: {
            // 新创建的实例仍在可销毁的CREATED中 状态。 在关闭 Core 和 所有主机资源尽最大努力。
            // A freshly created instance is still in the destroyable CREATED
            // state. Preserve the initialization error while closing Core and
            // all host resources best-effort.
            core.setEventListener(nil)
            do { try core.close() }
            catch { core.enqueueForSupervisedClose() }
            }
        )
    }

    deinit {
        stateLock.lock()
        let needsRecovery = !closed
        let keys = Array(privateKeys.values)
        let captures = Array(qrCaptures.values)
        stateLock.unlock()
        keys.forEach { $0.requestClose() }
        captures.forEach { $0.requestClose() }
        if needsRecovery { core.enqueueForSupervisedClose() }
        CloseGate.shared.forget(self)
    }

    /// 生产构造函数与源码级故障注入测试共用一条清理门。任一生命周期或监听器安装失败都必须恰好关闭新建 Core 一次，同时保留原始错误。
    /// One cleanup gate shared by the production constructor and source-level
    /// fault-injection tests. Any lifecycle or listener-install failure must
    /// close the freshly-created Core exactly once while preserving the
    /// original error.
    internal static func finalizeOpen<T>(
        lifecycle: () throws -> CitizenSDKLifecycle,
        install: (CitizenSDKLifecycle) throws -> T,
        cleanup: () -> Void
    ) throws -> T {
        do { return try install(lifecycle()) }
        catch { cleanup(); throw error }
    }

    public var lifecycle: CitizenSDKLifecycle {
        stateLock.lock(); defer { stateLock.unlock() }
        return lifecycleValue
    }

    public func setEventHandler(_ handler: ((CitizenSDKEvent) -> Void)?) throws {
        stateLock.lock(); defer { stateLock.unlock() }
        guard !closed else { throw CitizenSDKError(.invalidState, "CitizenSDK is closed") }
        eventHandler = handler
    }

    public func start() async throws {
        let core=self.core

        try await (core.begin(accept: { citizensdk_start(core.handle, $0) }, decode: Read.empty)).value()
    }

    /// Flutter资源通道在参数解码前调用；公共接纳算法只在Rust Core实现。 / Flutter resource channels are called before parameter decoding; the public acceptance algorithm is only implemented in Rust Core.
    @_spi(CitizenSDKFlutter) public func acceptRequestSequence(_ sequence: Int64) throws {
        let core=self.core

        try core.acceptRequestSequence(sequence)
    }

    public func stop() async throws {
        let core=self.core

        try await (core.begin(accept: { citizensdk_stop(core.handle, $0) }, decode: Read.empty)).value()
    }

    public func refreshCapabilities() async throws {
        let core=self.core

        try await (core.begin(accept: { citizensdk_refresh_capabilities(core.handle, $0) }, decode: Read.empty)).value()
    }

    public func capabilities() throws -> CitizenSDKCapabilities {
        let core=self.core
 return try (core.callLock.withLock {
            try core.requireOpen()
            var value = citizensdk_capability_snapshot_t()
            value.struct_size = UInt32(MemoryLayout<citizensdk_capability_snapshot_t>.size)
            value.abi_version = CITIZENSDK_ABI_VERSION
            try Checks.requireOK(citizensdk_get_capabilities(core.handle, &value), "Core capability query failed")
            return try Read.capabilities(value)
        }) }
    public func finalizedHead() async throws -> CitizenBlockRef {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_finalized_head(core.handle, $0) }, decode: Read.block)).value() }
    public func syncStatus() async throws -> CitizenChainSyncStatus {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_sync_status(core.handle, $0) }, decode: Read.syncStatus)).value() }
    public func bestHead() async throws -> CitizenBlockRef {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_best_head(core.handle, $0) }, decode: Read.block)).value() }
    public func finalizedBlock(at number: UInt64) async throws -> CitizenBlockRef {
        let core=self.core

        return try await (core.begin(accept: { citizensdk_get_finalized_block_at(core.handle, (number), $0) },
                  decode: Read.block)).value()
    }
    public func resolveFinalizedBlock(hash: Data, number: UInt64) async throws -> CitizenBlockRef {
        let core=self.core

let checked = try InputLimits.accountID((hash), label: "block hash")
        return try await (checked.withUnsafeBytes { bytes in
            try core.begin(accept: {
                citizensdk_resolve_finalized_block(
                    core.handle, bytes.bindMemory(to: UInt8.self).baseAddress, (number), $0)
            }, decode: Read.block)
        }).value()
    }
    public func blockHeader(_ block: CitizenBlockRef) async throws -> CitizenBlockHeader {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_block_header_at(core.handle, pointer, $0) },
                      decode: Read.blockHeader)
        }).value()
    }
    public func blockBody(_ block: CitizenBlockRef) async throws -> CitizenBlockBody {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_block_body_at(core.handle, pointer, $0) },
                      decode: Read.blockBody)
        }).value()
    }
    public func runtimeContext(_ block: CitizenBlockRef) async throws -> CitizenRuntimeContext {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_runtime_context_at(core.handle, pointer, $0) },
                      decode: Read.runtimeContext)
        }).value()
    }
    public func storage(_ block: CitizenBlockRef, key: Data) async throws -> Data? {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.withView((InputLimits.storageKey(key))) { view in
                try core.begin(accept: { citizensdk_get_storage_at(core.handle, pointer, view, $0) },
                          decode: Read.storage)
            }
        }).value()
    }
    public func storageBatch(_ block: CitizenBlockRef, keys: [Data]) async throws -> [Data?] {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try Core.withViews((InputLimits.storageKeys(keys))) { views in
                try views.withUnsafeBufferPointer { buffer in
                    try core.begin(accept: {
                        citizensdk_get_storage_batch_at(
                            core.handle, pointer, buffer.baseAddress, UInt32(buffer.count), $0)
                    }, decode: Read.storageBatch)
                }
            }
        }).value()
    }
    public func storageKeysPaged(_ finalizedBlock: CitizenBlockRef, prefix: Data,
                                 startKey: Data? = nil, limit: UInt32 = 1_000) async throws -> [Data] {
        let core=self.core

        guard finalizedBlock.finality == .finalized, (1...4_096).contains(prefix.count),
              startKey.map({ (1...4_096).contains($0.count) }) ?? true,
              (1...1_000).contains(limit) else {
            throw CitizenSDKError(.invalidArgument, "storage keys page request is invalid")
        }
var value = core.cBlock((finalizedBlock))
        return try await (withUnsafePointer(to: &value) { pointer in
            try Core.withViews([(prefix), (startKey) ?? Data()]) { views in
                try core.begin(accept: {
                    citizensdk_get_storage_keys_paged(
                        core.handle, pointer, views[0], (startKey) == nil ? 0 : 1,
                        views[1], (limit), $0)
                }, decode: { result in
                    let values = try Read.storageBatch(result)
                    guard values.allSatisfy({ $0 != nil }) else {
                        throw CitizenSDKError(.integrity, "Core storage key page contains an absent key")
                    }
                    return values.compactMap { $0 }
                })
            }
        }).value()
    }
    public func callRuntimeAPI(_ block: CitizenBlockRef, method: String,
                               arguments: Data) async throws -> Data {
        let core=self.core

        guard (1...128).contains(method.utf8.count),
              method.range(of: #"^[A-Za-z][A-Za-z0-9_]*_[A-Za-z0-9_]+$"#,
                           options: .regularExpression) != nil,
              arguments.count <= 1_024 * 1_024 else {
            throw CitizenSDKError(.invalidArgument, "Runtime API request is invalid")
        }
var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try Core.withViews([Data((method).utf8), (arguments)]) { views in
                try core.begin(accept: {
                    citizensdk_call_runtime_api(core.handle, pointer, views[0], views[1], $0)
                }, decode: { result in
                    guard let output = try Read.storage(result) else {
                        throw CitizenSDKError(.integrity, "Core Runtime API output is absent")
                    }
                    return output
                })
            }
        }).value()
    }
    public func systemEvents(_ finalizedBlock: CitizenBlockRef) async throws -> Data? {
        let core=self.core

        guard finalizedBlock.finality == .finalized else {
            throw CitizenSDKError(.invalidArgument, "System.Events requires a finalized block")
        }
var value = core.cBlock((finalizedBlock))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_system_events_at(core.handle, pointer, $0) },
                      decode: Read.storage)
        }).value()
    }
    public func exportState() async throws -> CitizenChainState {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_export_state(core.handle, $0) }, decode: Read.chainState)).value() }
    public func importState(_ state: CitizenChainState) async throws {
        let core=self.core
var block = core.cBlock((state).finalized)
 try await (withUnsafePointer(to: &block) { pointer in
            try core.withView((state).database) { view in
                try core.begin(accept: {
                    citizensdk_import_state(core.handle, pointer, (state).formatVersion, view, $0)
                }, decode: { result in
                    let imported = try Read.block(result)
                    guard imported == (state).finalized else {
                        throw CitizenSDKError(
                            .integrity,
                            "Core imported-state receipt does not match its finalized anchor")
                    }
                    return ()
                })
            }
        }).value() }

    /// 返回 Core 发行包链身份的创世哈希；只要求启用 chain，不要求启动或同步轻节点。 / Return the creation hash of the Core distribution package chain identity; only the chain is required to be enabled, not required to start or synchronize the light node.
    public func genesisHash() throws -> Data {
        let core=self.core
 return try (core.callLock.withLock {
            try core.requireOpen()
            var output = Data(count: 32)
            let code = output.withUnsafeMutableBytes {
                citizensdk_get_genesis_hash(core.handle, $0.bindMemory(to: UInt8.self).baseAddress)
            }
            try Checks.requireOK(code, "Core genesis hash query failed")
            return output
        }) }

    public func accountBalance(accountID: Data) async throws -> CitizenAccountBalance {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try await (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_get_finalized_account_balance(core.handle, pointer, $0) },
                      decode: Read.balance)
        }).value()
    }

    /// 同一已验证 finalized 块的批量余额；保持输入顺序和重复项，空列表仍交由 Core 校验状态。 / The batch balance of the same verified finalized block; keep the input order and duplicate items, and the empty list is still checked by Core.
    public func accountBalances(accountIDs: [Data]) async throws -> [CitizenAccountBalance] {
        let core=self.core

        return try await (core.withAccounts((InputLimits.balanceAccountIDs(accountIDs))) { pointer, count in
            try core.begin(accept: { citizensdk_get_finalized_account_balances(core.handle, pointer, count, $0) },
                      decode: { try Read.balances($0, accountIDs: InputLimits.balanceAccountIDs(accountIDs)) })
        }).value()
    }

    public func accountNonce(accountID: Data) async throws -> CitizenAccountNonce {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try await (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_get_account_nonce(core.handle, pointer, $0) }, decode: Read.nonce)
        }).value()
    }

    public func feeSnapshot() async throws -> CitizenFeeSnapshot {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_best_fee_snapshot(core.handle, $0) }, decode: Read.fee)).value() }
    public func walletState() throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core
 return try (core.begin(accept: { citizensdk_get_wallet_state(core.handle, $0) }, decode: Read.walletState)) }

    public func inspectWallets() throws -> CitizenSDKOperation<CitizenWalletInspection> {
        let core=self.core

        return try resourceOperation {
            try core.inspectWallets().map { [self] inspection in
                inspection.onRelease { [weak self] value in
                    guard let self else { return }
                    self.stateLock.lock(); defer { self.stateLock.unlock() }
                    self.walletInspections.removeValue(forKey: ObjectIdentifier(value))
                }
                self.stateLock.lock()
                let accepting = !self.closed && !self.resourcesClosing
                let available = self.walletInspections.count < 64
                if accepting && available { self.walletInspections[ObjectIdentifier(inspection)] = inspection }
                self.stateLock.unlock()
                guard accepting && available else {
                    try inspection.release()
                    throw CitizenSDKError(accepting ? .queueFull : .cancelled, "钱包检查资源不能接纳")
                }
                return inspection
            }
        }
    }




    public func importColdAccount(accountID: Data, name: String = "") throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        let account = try InputLimits.accountID(accountID)
        let checkedName = name.isEmpty ? "" : try InputLimits.accountName(name)
        return try core.importColdAccountID(account, name: checkedName)
    }

    public func importColdAccount(cc58Address: String, name: String = "") throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        guard !cc58Address.isEmpty, cc58Address.utf8.count <= 64 else {
            throw CitizenSDKError(.invalidArgument, "cold account CC58 is invalid")
        }
        let checkedName = name.isEmpty ? "" : try InputLimits.accountName(name)
let address = Data((cc58Address).utf8), nameBytes = Data((checkedName).utf8)
        return try (core.withView(address) { addressView in
            try core.withView(nameBytes) { nameView in
                try core.begin(accept: { citizensdk_import_cold_account_cc58(core.handle, addressView, nameView, $0) },
                          decode: Read.walletState)
            }
        })
    }

    public func reorderWalletAccountsWithoutDefaultChange(expectedRevision: UInt64, accountIDs: [Data]) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        guard (1...InputLimits.maximumCatalogAccounts).contains(accountIDs.count) else { throw CitizenSDKError(.invalidArgument, "wallet catalog size is invalid") }
        return try (core.withAccounts((accountIDs.map { try InputLimits.accountID($0) })) { pointer, count in
            try core.begin(accept: {
                citizensdk_reorder_wallet_accounts_without_default_change(
                    core.handle, (expectedRevision), pointer, count, $0)
            }, decode: Read.walletState)
        })
    }

    /// 默认顺序只经原默认账户授权的同一Core CAS提交，不在绑定层另建变更门。 / The default order is only submitted through the same Core CAS authorized by the original default account, and no change door is built at the binding layer.
    public func beginDefaultAccountChange(expectedRevision: UInt64, accountIDs: [Data], ttlSeconds: UInt64 = 90) throws -> CitizenSDKOperation<CitizenDefaultAccountChangeOutcome> {
        let core=self.core

        guard (1...256).contains(accountIDs.count), (1...300).contains(ttlSeconds) else {
            throw CitizenSDKError(.invalidArgument, "default-account change input is invalid")
        }
        return try (core.withAccounts((accountIDs.map { try InputLimits.accountID($0) })) { accounts, count in
            try core.begin(accept: {
                citizensdk_begin_default_account_change(
                    core.handle, (expectedRevision), accounts, count, (ttlSeconds), $0)
            }, decode: Read.defaultAccountChange)
        })
    }

    public func consumeDefaultAccountChange(sessionID: String, response: String) throws -> CitizenSDKOperation<CitizenDefaultAccountChangeOutcome> {
        let core=self.core

        try CitizenSdk.validateExternal(sessionID: sessionID, response: response)
        return try (Core.withViews([Data((sessionID).utf8), Data((response).utf8)]) { views in
            try core.begin(accept: {
                citizensdk_consume_default_account_change(core.handle, views[0], views[1], $0)
            }, decode: Read.defaultAccountChange)
        })
    }

    /// 付款选择与钱包级改名不进入签名/默认账户变更；原子修订由Core验证。 / Payment selection and wallet-level name change do not enter the signature/default account change; atomic revision is verified by Core.
    public func setActiveWallet(expectedRevision: UInt64, walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        return try (core.begin(accept: { citizensdk_set_active_wallet(core.handle, (expectedRevision), (walletIndex), $0) },
                  decode: Read.walletState))
    }

    public func renameWallet(expectedRevision: UInt64, walletIndex: UInt32, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        return try (core.withView(Data((InputLimits.accountName(name)).utf8)) { view in
            try core.begin(accept: { citizensdk_rename_wallet(core.handle, (expectedRevision), (walletIndex), view, $0) },
                      decode: Read.walletState)
        })
    }

    public func renameAccount(accountID: Data, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        let bytes = Data(try InputLimits.accountName(name).utf8)
        return try (withUnsafePointer(to: &account) { pointer in
            try core.withView(bytes) { view in
                try core.begin(accept: { citizensdk_rename_account(core.handle, pointer, view, $0) },
                          decode: Read.walletState)
            }
        })
    }

    public func deleteAccount(accountID: Data) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_delete_account(core.handle, pointer, $0) },
                      decode: Read.walletState)
        })
    }

    public func setActiveWalletAccount(accountID: Data) throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_set_active_wallet_account(core.handle, pointer, $0) }, decode: Read.profile)
        }).map {
            guard let value = $0 else { throw CitizenSDKError(.integrity, "set active account returned no profile") }
            return value
        }
    }

    /// 普通清除不追加授权；“签名并删除”在Core内先完成真实授权签名。 / Ordinary clearing does not add authorization; "Sign and Delete" completes the real authorization signature in Core first.
    public func deleteWallet() throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core
 return try (core.begin(accept: { citizensdk_delete_wallet(core.handle, $0) }, decode: Read.walletState)) }
    public func signAndDeleteWallet() throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core
 return try (core.begin(accept: { citizensdk_sign_and_delete_wallet(core.handle, $0) }, decode: Read.walletState)) }

    public func reconcileWalletCleanup() throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        let core=self.core

        let cleanup = try core.reconcileWalletCleanup()
        let result = CitizenSDKOperation<CitizenWalletProfile?>(operationID: cleanup.operationID, cancel: cleanup.cancel)
        cleanup.observe { [core] outcome in
            switch outcome {
            case .success:
                do { try core.walletProfile().observe { result.complete($0) } }
                catch { result.complete(.failure(error)) }
            case let .failure(error): result.complete(.failure(error))
            }
        }
        return result
    }

    /// 签名是独立公开模块，不要求开启钱包管理或轻节点。 / The signature is an independent public module, which does not require opening wallet management or light nodes.


    public func qrParse(_ text: String) throws -> CitizenQRDocument {
        let core=self.core

let input = Data((text).utf8)
        let canonical = try core.withView(input) { view in
            try core.qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_parse(core.handle, view, 0, output, capacity, required)
            }
        }
        return try (CitizenQRDocument(coreJSON: core.qrString(canonical)))
    }
    public func qrEncodeDocument(_ content: CitizenQRContent) throws -> CitizenQRDocument {
        let core=self.core

let input = Data((content.inputJSON).utf8)
        guard input.count <= 65_536 else { throw CitizenSDKError(.invalidArgument, "QR content exceeds boundary") }
        let output = try core.withView(input) { view in
            try core.qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_encode_document(core.handle, view, output, capacity, required)
            }
        }
        return try (CitizenQRDocument(coreJSON: core.qrString(output)))
    }
    @_spi(CitizenSDKFlutter) public func qrEncodeDocument(inputJSON: String) throws -> CitizenQRDocument {
        let core=self.core

        let input=Data(inputJSON.utf8)
        guard input.count<=65_536 else {throw CitizenSDKError(.invalidArgument,"QR content exceeds boundary")}
        let output=try core.withView(input){view in try core.qrOutput(maximum:65_536){citizensdk_qr_encode_document(core.handle,view,$0,$1,$2)}}
        return try CitizenQRDocument(coreJSON:core.qrString(output))
    }
    public func qrPrepareAccountAuthorization(action: UInt32, payload: Data, accountID: String) throws -> CitizenQRAuthorization {
        let core=self.core

let account = Data((accountID).utf8)
        guard (payload).count <= 1920, account.count <= 1024 else { throw CitizenSDKError(.invalidArgument, "Authorization input exceeds boundary") }
        let output = try Core.withViews([(payload), account]) { views in
            try core.qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_prepare_account_authorization(core.handle, (action), views[0], views[1], output, capacity, required)
            }
        }
        return try (CitizenQRAuthorization(coreJSON: core.qrString(output)))
    }

    public func qrCreateSignRequest(action: UInt16, signerAccountID: Data,
                                    reviewPayload: Data, ttlSeconds: UInt64 = 120) throws -> String {
        let core=self.core

var account = try core.cAccount((signerAccountID))
        let output = try withUnsafePointer(to: &account) { account in
            try core.withView((reviewPayload)) { payloadView in
                try core.qrOutput(maximum: 65_536) { output, capacity, required in
                    citizensdk_qr_create_sign_request(core.handle, (action), account, payloadView,
                                                       (ttlSeconds), output, capacity, required)
                }
            }
        }
        return try (core.qrString(output))
    }

    /// 同实例非消费验签；不会提交交易或改变目录。 / The same instance does not consume signature verification; will not submit transactions or change the catalog.
    public func qrValidateSignResponse(sessionID: String, response: String) throws {
        let core=self.core

        try (core.callLock.withLock {
            try core.requireOpen()
            try core.withView(Data((sessionID).utf8)) { session in
                try core.withView(Data((response).utf8)) { text in
                    try Checks.requireOK(
                        citizensdk_qr_validate_sign_response(core.handle, session, text),
                        "QR response preflight failed")
                }
            }
        })
    }

    public func qrConsumeSignResponse(_ text: String) throws -> Data {
        let core=self.core

        return try core.withView(Data(text.utf8)) { view in
            try core.qrOutput(maximum: 5261) { output, capacity, required in
                citizensdk_qr_consume_sign_response_bytes(core.handle, view, output, capacity, required)
            }
        }
    }

    public func qrCancelSignRequest(_ requestID: String) throws -> Bool {
        let core=self.core

        return try (core.callLock.withLock {
            try core.requireOpen()
            var cancelled: UInt8 = 0
            try core.withView(Data((requestID).utf8)) { view in
                try Checks.requireOK(
                    citizensdk_qr_cancel_sign_request(core.handle, view, &cancelled),
                    "QR request cancellation failed"
                )
            }
            guard cancelled <= 1 else { throw CitizenSDKError(.integrity, "Core returned invalid QR cancellation state") }
            return cancelled == 1
        })
    }

    public func qrEncodeAccountID(_ accountID: Data) throws -> String {
        let core=self.core

var account = try core.cAccount((accountID))
        let output = try withUnsafePointer(to: &account) { account in
            try core.qrOutput(maximum: 2_331) { output, capacity, required in
                citizensdk_qr_encode_account_id(core.handle, account, output, capacity, required)
            }
        }
        return try (core.qrString(output))
    }

    public func qrDecodeLuminance(_ data: Data, width: UInt32, height: UInt32,
                                  rowStride: UInt32) throws -> CitizenQRDocument {
        let core=self.core

guard let first = try core.qrDecodeLuminanceAll(data, width: width, height: height, rowStride: rowStride, firstOnly: true).first else {
            throw CitizenSDKError(.notFound, "image contains no QR code")
        }
        return first
    }

    public func qrEncode(_ text: String, scale: UInt32 = 4) throws -> CitizenQRImage {
        let core=self.core

        return try (core.callLock.withLock {
            try core.requireQRModule()
            let input = Data((text).utf8)
            var width: UInt32 = 0
            var height: UInt32 = 0
            var required = 0
            let first = input.withUnsafeBytes { bytes in
                citizensdk_qr_image_encode_text(bytes.bindMemory(to: UInt8.self).baseAddress,
                    input.count, (scale), nil, 0, &width, &height, &required)
            }
            guard first == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL, required > 0,
                  required <= 16 * 1_024 * 1_024 else {
                throw core.qrImageError(first, "ZXing-C++ QR encode failed")
            }
            var output = Data(count: required)
            let capacity = output.count
            let second = input.withUnsafeBytes { bytes in
                output.withUnsafeMutableBytes { destination in
                    citizensdk_qr_image_encode_text(bytes.bindMemory(to: UInt8.self).baseAddress,
                        input.count, (scale), destination.bindMemory(to: UInt8.self).baseAddress,
                        capacity, &width, &height, &required)
                }
            }
            guard second == CITIZENSDK_QR_IMAGE_OK, required == capacity,
                  UInt64(width) * UInt64(height) == UInt64(output.count) else {
                throw core.qrImageError(second, "ZXing-C++ QR encode failed")
            }
            return CitizenQRImage(width: width, height: height, luminance: output)
        })
    }

    /// ImageIO仅解编码图片像素，所有码识别、协议与用途判断复用SDK唯一链路。 / ImageIO only de-encodes picture pixels, and all code recognition, protocol and use judgment reuse SDK unique links.
    public func decodeImage(_ encodedImage: Data, purpose: CitizenQRScanPurpose) throws -> [CitizenQRScanResult] {
        let core=self.core

        guard !encodedImage.isEmpty, encodedImage.count <= 16 * 1024 * 1024 else { throw CitizenSDKError(.invalidArgument, "encoded image size is invalid") }
        try core.requireQRModule()
        guard let source = CGImageSourceCreateWithData(encodedImage as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let rawWidth = properties[kCGImagePropertyPixelWidth] as? NSNumber,
              let rawHeight = properties[kCGImagePropertyPixelHeight] as? NSNumber,
              (1...4096).contains(rawWidth.intValue), (1...4096).contains(rawHeight.intValue),
              let image = CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCache: false] as CFDictionary),
              (1...4096).contains(image.width), (1...4096).contains(image.height) else {
            throw CitizenSDKError(.decode, "encoded image dimensions are invalid")
        }
        var pixels = Data(count: image.width * image.height * 4)
        var luminance = Data(count: image.width * image.height)
        defer { pixels.resetBytes(in: 0..<pixels.count); luminance.resetBytes(in: 0..<luminance.count) }
        try pixels.withUnsafeMutableBytes { bytes in
            guard let context = CGContext(data: bytes.baseAddress, width: image.width, height: image.height,
                bitsPerComponent: 8, bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue) else {
                throw CitizenSDKError(.unavailable, "image pixel buffer is unavailable")
            }
            context.draw(image, in: CGRect(x: 0, y: 0, width: CGFloat(image.width), height: CGFloat(image.height)))
        }
        luminance.withUnsafeMutableBytes { (outputBytes: UnsafeMutableRawBufferPointer) in
            let output = outputBytes.bindMemory(to: UInt8.self)
            pixels.withUnsafeBytes { (inputBytes: UnsafeRawBufferPointer) in
                let input = inputBytes.bindMemory(to: UInt8.self)
                for index in 0..<output.count {
                    let pixelOffset = index * 4
                    let red = Int(input[pixelOffset]) * 77
                    let green = Int(input[pixelOffset + 1]) * 150
                    let blue = Int(input[pixelOffset + 2]) * 29
                    let weightedLuminance = red + green + blue
                    output[index] = UInt8(weightedLuminance >> 8)
                }
            }
        }
        do {
            return try core.qrDecodeLuminanceAll(luminance, width: UInt32(image.width), height: UInt32(image.height), rowStride: UInt32(image.width))
                .map { try CitizenQRScanResult(document: $0, purpose: purpose) }
        } catch let error as CitizenSDKError where error.code == .notFound { return [] }
    }

    public func signQrRequest(_ review:CitizenQRReview)throws->CitizenSDKOperation<CitizenQRSigned> {
        let core=self.core
        let operation=try review.withResult(owner:core){result in
            try core.begin(accept:{citizensdk_sign_qr_request(core.handle,result,$0)},decode:{
                let value=try CitizenQRDocument(coreJSON:Read.qr($0,kind:20))
                guard value.kind==2,let request=value.signRequest,!request.isEmpty,request.utf8.count<=65_536 else {throw CitizenSDKError(.integrity,"Core QR签名结果缺少原请求关联")}
                return value
            })
        }
        return operation.map{ document in CitizenQRSigned(document:document) }
    }
    public func resetQrScan() throws {try core.callLock.withLock {
        try core.requireOpen();try Checks.requireOK(citizensdk_qr_reset_scan(core.handle),"QR scan reset failed")
    }}
    public func qrEncoder(_ text:String) throws -> CitizenQRTransport {try makeQrTransport(text)}
    public func qrDecoder() throws -> CitizenQRTransport {try makeQrTransport(nil)}
    private func makeQrTransport(_ text:String?) throws -> CitizenQRTransport {
        try requireResourceAdmission();try core.requireQRModule()
        let resource=try CitizenQRTransport(text:text){[weak self] value in
            guard let self else{return};self.stateLock.lock();self.qrTransports.removeValue(forKey:ObjectIdentifier(value));self.stateLock.unlock()
        }
        stateLock.lock();let accepting = !closed && !resourcesClosing
        if accepting {qrTransports[ObjectIdentifier(resource)]=resource};stateLock.unlock()
        guard accepting else {resource.close();throw CitizenSDKError(.cancelled,"SDK resources are closing")}
        return resource
    }

    public func reviewQrRequest(_ text: String) throws -> CitizenSDKOperation<CitizenQRReview> {
        let core=self.core

        return try resourceOperation {
        try core.reviewQrSignRequest(text).map { [self] review in
            review.onRelease { [weak self] value in
                guard let self else { return }
                self.stateLock.lock(); defer { self.stateLock.unlock() }
                self.qrReviews.removeValue(forKey: ObjectIdentifier(value))
            }
            self.stateLock.lock()
            let accepting = !self.closed && !self.resourcesClosing
            if accepting { self.qrReviews[ObjectIdentifier(review)] = review }
            self.stateLock.unlock()
            guard accepting else { try review.release(); throw CitizenSDKError(.cancelled, "SDK is closed") }
            return review
        }
        }
    }

    /// 显式私钥查看只返回资源；警告、确认、显示与清屏仍由宿主原UI负责。 / The explicit private key view only returns resources; the host's original UI is still responsible for warning, confirmation, display and clearing.
    @MainActor
    public func openPrivateKey(accountID: Data) async throws -> CitizenSDKPrivateKey {
        let ticket = try CloseGate.shared.reserve(self)
        defer { CloseGate.shared.finish(self, token: ticket) }
        let resource = try CitizenSDKPrivateKey(owner: core,
            accountID: InputLimits.accountID(accountID)) { [weak self] resource in
                self?.removePrivateKey(resource)
            }
        guard registerPrivateKey(resource) else {
            resource.requestClose()
            throw CitizenSDKError(.cancelled, "SDK is closing resources")
        }
        CloseGate.shared.finish(self, token: ticket)
        do { try await resource.waitUntilReady(); return resource }
        catch { try? await resource.close(); throw error }
    }

    private func registerPrivateKey(_ resource: CitizenSDKPrivateKey) -> Bool {
        stateLock.lock(); defer { stateLock.unlock() }
        guard !closed && !resourcesClosing else { return false }
        privateKeys[ObjectIdentifier(resource)] = resource
        return true
    }
    private func removePrivateKey(_ resource: CitizenSDKPrivateKey) {
        stateLock.lock(); defer { stateLock.unlock() }
        privateKeys.removeValue(forKey: ObjectIdentifier(resource))
    }
    private func ownedPrivateKeys() -> [CitizenSDKPrivateKey] {
        stateLock.lock(); defer { stateLock.unlock() }
        return Array(privateKeys.values)
    }

    /// 将一个应用程序编码的不透明RuntimeCall绑定到精确的链状态，无需签名。 / Binds one application-encoded opaque RuntimeCall to exact chain state without signing.
    public func prepareTransaction(sourceAccountID: Data,
                                   callData: Data) async throws -> CitizenPreparedTransaction {
        let core=self.core

        guard (1...1_024 * 1_024).contains(callData.count) else {
            throw CitizenSDKError(.invalidArgument, "callData must contain 1...1 MiB bytes")
        }
var sourceAccount = try core.cAccount((InputLimits.accountID(sourceAccountID, label: "sourceAccountID")))
        return try await (withUnsafePointer(to: &sourceAccount) { sourcePointer in
            try core.withView((callData)) { view in
                try core.begin(
                    accept: { citizensdk_prepare_transaction(core.handle, sourcePointer, view, $0) },
                    decode: { result in
                        let (nativeHandle, value) = try Read.preparedTransaction(result)
                        core.routerLock.lock()
                        let existing = core.preparedTransactionHandles.updateValue(
                            nativeHandle, forKey: value.preparationID)
                        core.routerLock.unlock()
                        guard existing == nil else {
                            _ = citizensdk_prepared_transaction_release(core.handle, nativeHandle)
                            throw CitizenSDKError(.integrity, "Core returned a duplicate preparation identity")
                        }
                        return value
                    }
                )
            }
        }).value()
    }

    public func cancelPreparedTransaction(preparationID: String) throws {
        let core=self.core

        guard preparationID.range(
            of: #"^0x[0-9a-f]{32}$"#,
            options: .regularExpression
        ) != nil else {
            throw CitizenSDKError(.invalidArgument, "preparationID is invalid")
        }
        try (core.callLock.withLock {
            try core.requireOpen()
            core.routerLock.lock()
            let prepared = core.preparedTransactionHandles.removeValue(forKey: (preparationID))
            core.routerLock.unlock()
            guard let prepared else {
                throw CitizenSDKError(.notFound, "Transaction preparation was not found")
            }
            let status = citizensdk_prepared_transaction_release(core.handle, prepared)
            guard status == CITIZENSDK_OK else {
                core.routerLock.lock()
                core.preparedTransactionHandles[(preparationID)] = prepared
                core.routerLock.unlock()
                try Checks.requireOK(status, "prepared transaction release failed")
                return
            }
        })
    }

    public func executePreparedTransaction(preparationID: String) async throws
        -> CitizenTransactionExecution {
        let core=self.core

        return try await core.executePreparedTransaction(preparationID).value()
    }

    public func consumePreparedTransactionQrResponse(executionID: String, response: String)
        async throws -> CitizenTransactionExecutionCompleted {
        guard (1...65_536).contains(response.utf8.count) else {
            throw CitizenSDKError(.invalidArgument, "response must contain 1...65536 UTF-8 bytes")
        }
        let value = try await core
            .consumePreparedTransactionQrResponse(executionID, response: response).value()
        guard case let .completed(completed) = value else {
            throw CitizenSDKError(.integrity, "Core did not return a terminal transaction execution")
        }
        return completed
    }

    public func cancelPreparedTransactionExecution(executionID: String) throws {
        let core=self.core

        try core.cancelPreparedTransactionExecution(executionID)
    }

    /// 读取本地仅执行历史记录。 没有推断出帐户或业务过滤。 / Reads the local execution-only history. No account or business filtering is inferred.
    public func getTransactionHistory(beforeExecutionID:String?=nil,limit:UInt32=100) async throws->CitizenTransactionHistoryPage {
        let core=self.core
        guard (1...100).contains(limit) else {throw CitizenSDKError(.invalidArgument,"limit must be in 1...100")}
        let operation:CitizenSDKOperation<CitizenTransactionHistoryPage>
        if let beforeExecutionID {
            var identifier=try core.cExecutionID(beforeExecutionID)
            operation=try withUnsafePointer(to:&identifier){pointer in
                try core.begin(accept:{citizensdk_get_transaction_history(core.handle,pointer,limit,$0)},decode:Read.transactionHistoryPage)
            }
        } else {
            operation=try core.begin(accept:{citizensdk_get_transaction_history(core.handle,nil,limit,$0)},decode:Read.transactionHistoryPage)
        }
        return try await operation.value()
    }

    /// 推进一批有界的非终端SDK提交的交易。 / Advances a bounded batch of non-terminal SDK-submitted transactions.
    public func syncTransactionHistory() async throws -> CitizenTransactionHistoryPage {
        let core=self.core

        return try await (core.begin(
            accept: { citizensdk_sync_transaction_history(core.handle, $0) },
            decode: Read.transactionHistoryPage
        )).value()
    }

    /// 只销毁已达到检查点安全状态的 Core。运行实例必须先完成 `stop`；已受理请求及自有资源尚存时返回 BUSY。
    /// Destroys only checkpoint-safe Core state. A running instance must first
    /// complete `stop`; accepted requests and owned resources fail BUSY.
    public func close() throws {
        stateLock.lock()
        if closed { stateLock.unlock(); return }
        let state = lifecycleValue
        stateLock.unlock()
        switch state {
        case .created, .stopped, .startFailed: break
        case .disposed: return
        case .running:
            throw CitizenSDKError(.invalidState, "A running CitizenSDK must complete stop before close")
        case .starting, .importingState:
            throw CitizenSDKError(.busy, "CitizenSDK lifecycle transition is still running")
        }
        try finishClose()
    }

    private func finishClose() throws {
        let core=self.core

        let registry = CloseGate.shared
        guard let reservation = try registry.beginClose(self) else {
            commitClosedFacade(reservation: nil)
            return
        }
        do {
            let keys = ownedPrivateKeys()
            let captures = ownedCaptures()
            keys.forEach { $0.requestClose() }
            captures.forEach { $0.requestClose() }
            guard keys.isEmpty && captures.isEmpty else { throw CitizenSDKError(.busy, "private key resources are still draining") }
            try releasePreparedResources()
            try core.close()
        } catch {
            let requiresSupervisor = registry.failClose(
                self, reservation: reservation, teardownStarted: core.teardownStarted
            )
            if requiresSupervisor { enqueueForSupervisedClose() }
            throw error
        }
        commitClosedFacade(reservation: reservation)
    }

    /// 仅由分离监督器使用。与仅恢复 Core 不同，此处保留外观对象并尊重活动资源所有权；Core 运行中时，先执行正常检查点持久化停止，再关闭。
    /// Used only by the detach supervisor. Unlike Core-only recovery this
    /// retains the facade, respects active resource ownership, and runs a
    /// normal checkpointing stop before close when the Core is running.
    @_spi(CitizenSDKFlutter)
    public func supervisedClose() async throws {
        let core=self.core

        // 恢复不得读取 `lifecycleValue`：Core 可能已完成停止，而生命周期事件尚未到达此外观对象。Core 查询权威 C 生命周期，并继续尚未结束的 ABI 拆卸。
        // Recovery must not consult `lifecycleValue`: the Core can complete a
        // stop before its lifecycle event reaches this facade. Core queries
        // the authoritative C lifecycle and resumes any partial ABI teardown.
        let registry = CloseGate.shared
        guard let reservation = try registry.beginClose(self, origin: .supervised) else {
            commitClosedFacade(reservation: nil)
            return
        }
        do {
            for resource in ownedPrivateKeys() { try await resource.close() }
            for resource in ownedCaptures() { try await resource.close() }
            try releasePreparedResources()
            try await core.supervisedClose()
        } catch {
            // 此方法已在生命周期主管下执行，因此甚至 拆分前的失败在演员重试之间保持关闭。
            // This method already runs under the lifecycle supervisor, so even
            // a pre-teardown failure stays closing between actor retries.
            _ = registry.failClose(
                self, reservation: reservation, teardownStarted: core.teardownStarted
            )
            throw error
        }
        commitClosedFacade(reservation: reservation)
    }

    /// 官方Flutter适配器SPI；不是面向应用程序的API的一部分。 / Official Flutter adapter SPI; not part of the application-facing API.
    @_spi(CitizenSDKFlutter)
    public func enqueueForSupervisedClose() {
        Task { await Supervisor.shared.adopt(self) }
    }

    /// 只有在成功销毁核心后才承诺公开处置。 足够的 帼立门也进行并发显式/收机完成提交 登记墓碑正好一次。
    /// Commits public disposal only after successful Core destruction. The
    /// idempotent gate also makes concurrent explicit/reaper completion commit
    /// the registry tombstone exactly once.
    private func commitClosedFacade(
        reservation: CloseGate.CloseReservation?
    ) {
        // 不持有 `stateLock`，先发布已销毁墓碑，阻止外观对象释放提交期间任何钱包 UI 进入。
        // Publish the destroyed tombstone first, without holding `stateLock`,
        // so no wallet UI can enter while facade disposal is being committed.
        CloseGate.shared.commitClosed(self, reservation: reservation)
        stateLock.lock()
        let didCommit = !closed
        if didCommit {
            lifecycleValue = .disposed
            closed = true
            eventHandler = nil
        }
        stateLock.unlock()
    }

    public func validatePassword(_ password: String) throws -> CitizenWalletInputValidation {
        return try Core.validateWalletInput(password, kind: 1, wordCount: 0)
    }
    public func validateMnemonic(_ mnemonic: String, wordCount: UInt32) throws -> CitizenWalletInputValidation {
        return try Core.validateWalletInput(mnemonic, kind: 2, wordCount: wordCount)
    }
    public func wordSuggestions(_ prefix: String) throws -> [String] { return try Core.walletWordSuggestions(prefix) }

    public func prepareCreation(wordCount: UInt32, password: String = "") throws -> CitizenSDKOperation<CitizenSDKPreparedWallet> {
        let core=self.core

        return try resourceOperation {
        try withWalletInputs(mnemonic: "", password: password) { _, password in
            try ((password).withUnsafeBytes { bytes in
            var view = citizensdk_bytes_view_t()
            view.data = bytes.bindMemory(to: UInt8.self).baseAddress
            view.len = UInt64(bytes.count)
            return try core.begin(accept: { citizensdk_prepare_wallet_creation(core.handle, (wordCount), view, $0) }, decode: { result in
                let prepared = try Read.preparedWallet(result)
                core.routerLock.lock(); core.preparedHandles.insert(prepared); core.routerLock.unlock()
                return prepared
            })
        }).map { [self, core] handle in
                let resource = CitizenSDKPreparedWallet(core: core, handle: handle) { [weak self] value in
                    guard let self else { return }
                    self.stateLock.lock(); defer { self.stateLock.unlock() }
                    self.preparedWallets.removeValue(forKey: ObjectIdentifier(value))
                }
                self.stateLock.lock()
                let accepting = !self.closed && !self.resourcesClosing
                if accepting { self.preparedWallets[ObjectIdentifier(resource)] = resource }
                self.stateLock.unlock()
                guard accepting else { try resource.release(); throw CitizenSDKError(.cancelled, "SDK is closed") }
                return resource
            }
        }
        }
    }

    public func importWallet(mnemonic: String, password: String = "") throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

        return try withWalletInputs(mnemonic: mnemonic, password: password) { mnemonic, password in
            try (core.withSensitiveViews((mnemonic), (password)) { mnemonicView, passwordView in
            try core.begin(accept: { citizensdk_import_wallet(core.handle, mnemonicView, passwordView, $0) },
                      decode: Read.profile)
        }).map {
                guard let value = $0 else { throw CitizenSDKError(.integrity, "wallet import returned no profile") }
                return value
            }
        }
    }

    public func addAccounts(mnemonic: String, password: String = "", indices: [UInt32], derivation: CitizenAccountDerivation = .automatic) throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

        let indices = try InputLimits.additionalIndices(indices)
        return try withWalletInputs(mnemonic: mnemonic, password: password) { mnemonic, password in
            try (core.withSensitiveViews((mnemonic), (password)) { mnemonicView, passwordView in
            try (indices).withUnsafeBufferPointer { values in
                try core.begin(accept: {
                    citizensdk_add_wallet_accounts_with_algorithm(core.handle, mnemonicView, passwordView,
                                                   values.baseAddress, UInt32(values.count), derivation.rawValue, $0)
                }, decode: { result in
                    guard let profile = try Read.profile(result) else {
                        throw CitizenSDKError(.integrity, "add accounts returned no profile")
                    }
                    return profile
                })
            }
        })
        }
    }

    /// 下一编号由Core同一次身份校验和提交决定，宿主不能先读max+1再提交。 / The next number is decided by Core's identity checksum submission, and the host cannot read max+1 before submitting.
    public func addNextAccount(mnemonic: String, password: String = "", derivation: CitizenAccountDerivation = .automatic) throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

        return try withWalletInputs(mnemonic: mnemonic, password: password) { mnemonic, password in
            try (core.withSensitiveViews((mnemonic), (password)) { mnemonicView, passwordView in
            try core.begin(accept: { citizensdk_add_next_wallet_account_with_algorithm(core.handle, mnemonicView, passwordView, derivation.rawValue, $0) }, decode: { result in
                guard let profile = try Read.profile(result) else { throw CitizenSDKError(.integrity, "add next account returned no profile") }
                return profile
            })
        })
        }
    }

    private func withWalletInputs<T>(mnemonic: String, password: String,
        _ body: (SensitiveBytes, SensitiveBytes) throws -> T) throws -> T {
        func buffer(_ value: String) throws -> SensitiveBytes {
            guard value.utf8.count <= 1_024 else { throw CitizenSDKError(.invalidArgument, "wallet input exceeds 1024 bytes") }
            var copy = Data(value.utf8)
            defer { copy.resetBytes(in: 0..<copy.count) }
            return SensitiveBytes(data: copy)
        }
        let phrase = try buffer(mnemonic)
        defer { phrase.clear() }
        let password = try buffer(password)
        defer { password.clear() }
        return try body(phrase, password)
    }

    private func releasePreparedResources() throws {
        stateLock.lock()
        let owned = Array(preparedWallets.values)
        let reviews = Array(qrReviews.values)
        let transports = Array(qrTransports.values)
        let inspections = Array(walletInspections.values)
        stateLock.unlock()
        try owned.forEach { try $0.release() }
        try reviews.forEach { try $0.release() }
        transports.forEach { $0.close() }
        try inspections.forEach { try $0.release() }
    }

    /// 接纳至资源登记之间持有短生命周期票据；不是UI窗口所有权，不禁止同实例其它资源。 / Hold a short lifecycle bill between the acceptance and resource registration; it is not the ownership of the UI window, and other resources of the same instance are not prohibited.
    private func resourceOperation<T: Sendable>(_ create: () throws -> CitizenSDKOperation<T>) throws -> CitizenSDKOperation<T> {
        try requireResourceAdmission()
        let ticket = try CloseGate.shared.reserve(self)
        do {
            let operation = try create()
            operation.observe { [self] _ in CloseGate.shared.finish(self, token: ticket) }
            return operation
        } catch {
            CloseGate.shared.finish(self, token: ticket)
            throw error
        }
    }

    public func parseForPurpose(_ text: String, purpose: CitizenQRScanPurpose) throws -> CitizenQRScanResult {
        let core=self.core

        return try CitizenQRScanResult(document: core.qrParse(text), purpose: purpose)
    }

    public func openCapture(purpose: CitizenQRScanPurpose, listener: CitizenSDKQrCapture.Listener) async throws -> CitizenSDKQrCapture {
        let resource = try createCapture(purpose: purpose, listener: listener)
        do { try await resource.start(); return resource }
        catch { try? await resource.close(); throw error }
    }

    private func createCapture(purpose: CitizenQRScanPurpose, listener: CitizenSDKQrCapture.Listener) throws -> CitizenSDKQrCapture {
        let core=self.core

        try requireResourceAdmission()
        let ticket = try CloseGate.shared.reserve(self)
        defer { CloseGate.shared.finish(self, token: ticket) }
        try (core.callLock.withLock {
            try core.requireOpen()
            guard core.selectedModules.contains(.qr) else {
                throw CitizenSDKError(.unsupported, "CitizenSDK QR module is not enabled")
            }
        })
        let resource = CitizenSDKQrCapture(core: core, purpose: purpose, listener: listener) { [weak self] value in
            guard let self else { return }
            self.stateLock.lock(); defer { self.stateLock.unlock() }
            self.qrCaptures.removeValue(forKey: ObjectIdentifier(value))
        }
        stateLock.lock()
        let accepting = !closed && !resourcesClosing
        if accepting { qrCaptures[ObjectIdentifier(resource)] = resource }
        stateLock.unlock()
        guard accepting else { resource.requestClose(); throw CitizenSDKError(.cancelled, "SDK is closing resources") }
        return resource
    }
    private func ownedCaptures() -> [CitizenSDKQrCapture] {
        stateLock.lock(); defer { stateLock.unlock() }
        return Array(qrCaptures.values)
    }

    private func requireResourceAdmission() throws {
        stateLock.lock(); defer { stateLock.unlock() }
        guard !closed && !resourcesClosing else { throw CitizenSDKError(.cancelled, "SDK is closing resources") }
    }

    /// Flutter关闭先撤销已交付和仍在打开的资源，再等待其真实任务，避免权限等待死锁。 / Flutter closes the delivered and still open resources, and then waits for its real task to avoid permission waiting for deadlock.
    @_spi(CitizenSDKFlutter)
    public func requestResourceClose() {
        stateLock.lock()
        resourcesClosing = true
        let keys = Array(privateKeys.values), captures = Array(qrCaptures.values)
        stateLock.unlock()
        keys.forEach { $0.requestClose() }
        captures.forEach { $0.requestClose() }
    }

    private func receive(_ event: CitizenSDKEvent) {
        stateLock.lock()
        if case let .lifecycleChanged(_, lifecycle) = event { lifecycleValue = lifecycle }
        let handler = eventHandler
        stateLock.unlock()
        if case .walletChanged = event { ownedPrivateKeys().forEach { $0.requestClose() } }
        handler?(event)
    }
    public func sign(accountID: Data, message: Data) throws -> CitizenSDKOperation<CitizenSignature> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try (withUnsafePointer(to: &account) { pointer in
            try core.withView((InputLimits.signingPayload(message))) { view in
                try core.begin(accept: { citizensdk_sign_wallet_payload(core.handle, pointer, view, $0) }, decode: Read.signature)
            }
        })
    }

    public func beginSigning(_ intent: CitizenSigningIntent) throws -> CitizenSDKOperation<CitizenSigningOutcome> {
        let core=self.core

var account = try core.cAccount((intent).accountID)
        return try (withUnsafePointer(to: &account) { accountPointer in
            try Core.withViews([(intent).payload, (intent).domain]) { views in
                try core.begin(accept: {
                    citizensdk_begin_signing(
                        core.handle, accountPointer, views[0], (intent).transform.rawValue,
                        views[1], (intent).externalSignerTransport?.rawValue ?? 0,
                        (intent).opaqueAction, (intent).ttlSeconds, $0)
                }, decode: Read.signingOutcome)
            }
        })
    }

    public func consumeExternalSignature(sessionID: String,
                                         response: String) throws -> CitizenSDKOperation<CitizenSigningOutcome> {
        let core=self.core

        try Self.validateExternal(sessionID: sessionID, response: response)
        return try (Core.withViews([Data((sessionID).utf8), Data((response).utf8)]) { views in
            try core.begin(accept: {
                citizensdk_consume_external_signature(core.handle, views[0], views[1], $0)
            }, decode: Read.signingOutcome)
        })
    }

    public func cancelSigning(sessionID: String) throws -> Bool {
        let core=self.core

        guard (1...128).contains(sessionID.utf8.count) else {
            throw CitizenSDKError(.invalidArgument, "external signing sessionID is invalid")
        }
        return try (core.callLock.withLock {
            try core.requireOpen()
            var cancelled: UInt8 = 0
            try core.withView(Data((sessionID).utf8)) { view in
                try Checks.requireOK(
                    citizensdk_cancel_signing_session(core.handle, view, &cancelled),
                    "Signing session cancellation failed")
            }
            guard cancelled <= 1 else {
                throw CitizenSDKError(.integrity, "Core returned invalid signing cancellation state")
            }
            return cancelled == 1
        })
    }

    internal static func validateExternal(sessionID: String, response: String) throws {
        guard (1...128).contains(sessionID.utf8.count),
              (1...65_536).contains(response.utf8.count) else {
            throw CitizenSDKError(.invalidArgument, "external signing response is invalid")
        }
    }

    public static func verify(accountID: Data, signature: Data, message: Data) throws -> Bool {
        return try Core.verify(accountID: InputLimits.accountID(accountID),
                                    signature: signature,
                                    message: InputLimits.signingPayload(message))
    }
    public static func encodePayload(_ payload: CitizenSigningPayload) throws -> Data {
        return try Core.encodePayload(kind: payload.kind, fieldsJSON: payload.fieldsJSON, payload: payload.payloadBytes)
    }
    @_spi(CitizenSDKFlutter) public static func encodePayload(kind: UInt32, fieldsJSON: String, payload: Data) throws -> Data {
        return try Core.encodePayload(kind: kind, fieldsJSON: fieldsJSON, payload: payload)
    }

}

/// 本地签名始终经核心账户归属检查与设备金库授权；公开验签不创建钱包或访问金库。 / The local signature has always been authorized by the core account attribution check and the device vault; the public signature verification does not create a wallet or access the vault.


/** 原关闭预约状态机的非UI部分：允许多个资源接纳票据，部分teardown失败保持只准关闭重试。 / The non-UI part of the original closed appointment status machine: multiple resources are allowed to accept bills, and some teardown failures are only allowed to close and try again. */
internal final class CloseGate: @unchecked Sendable {
    enum Status { case open, owned, closing, closed }
    struct CloseReservation: Equatable, Sendable {
        let token: UUID
        let retryCommitted: Bool
    }
    enum CloseOrigin { case explicit, supervised }
    private enum State { case open(Set<UUID>), closing(CloseReservation?), closed }
    static let shared = CloseGate()
    private let lock = NSLock()
    private var states: [ObjectIdentifier: State] = [:]

    func registerOpen(_ sdk: AnyObject) {
        lock.lock(); defer { lock.unlock() }
        precondition(states[ObjectIdentifier(sdk)] == nil)
        states[ObjectIdentifier(sdk)] = .open([])
    }
    func reserve(_ sdk: AnyObject) throws -> UUID {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        guard case var .open(tickets) = states[key] else {
            if case .closing = states[key] { throw CitizenSDKError(.busy, "SDK is closing") }
            throw CitizenSDKError(.invalidState, "SDK is closed or unregistered")
        }
        let token = UUID(); tickets.insert(token); states[key] = .open(tickets)
        return token
    }
    func finish(_ sdk: AnyObject, token: UUID) {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        if case var .open(tickets) = states[key] { tickets.remove(token); states[key] = .open(tickets) }
    }
    func beginClose(_ sdk: AnyObject, origin: CloseOrigin = .explicit) throws -> CloseReservation? {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        switch states[key] {
        case let .open(tickets):
            guard tickets.isEmpty else { throw CitizenSDKError(.busy, "resource admission has not settled") }
            let reservation = CloseReservation(token: UUID(), retryCommitted: origin == .supervised)
            states[key] = .closing(reservation)
            return reservation
        case .closing(nil):
            let reservation = CloseReservation(token: UUID(), retryCommitted: true)
            states[key] = .closing(reservation)
            return reservation
        case .closing: throw CitizenSDKError(.busy, "another close attempt is active")
        case .closed: return nil
        case nil: throw CitizenSDKError(.invalidState, "SDK is not registered")
        }
    }
    @discardableResult
    func failClose(_ sdk: AnyObject, reservation: CloseReservation, teardownStarted: Bool) -> Bool {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        guard case let .closing(current?) = states[key], current == reservation else { return false }
        states[key] = teardownStarted || reservation.retryCommitted ? .closing(nil) : .open([])
        return teardownStarted && !reservation.retryCommitted
    }
    func commitClosed(_ sdk: AnyObject, reservation: CloseReservation?) {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        if case .closed = states[key] { return }
        guard let reservation, case let .closing(current?) = states[key], current == reservation else {
            preconditionFailure("close reservation changed before Core destruction")
        }
        states[key] = .closed
    }
    func forget(_ sdk: AnyObject) { lock.lock(); states.removeValue(forKey: ObjectIdentifier(sdk)); lock.unlock() }
    func status(_ sdk: AnyObject) -> Status? {
        lock.lock(); defer { lock.unlock() }
        switch states[ObjectIdentifier(sdk)] {
        case let .open(tickets): return tickets.isEmpty ? .open : .owned
        case .closing: return .closing
        case .closed: return .closed
        case nil: return nil
        }
    }
}
