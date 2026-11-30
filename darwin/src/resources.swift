// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 关联真实异步操作的公开标识、完成值和取消能力。 / The public identification, completion value and cancellation ability associated with real asynchronous operations.

import Foundation

/// 原生公开操作的非秘密编号；与Core request_id独立，全进程单调且不回绕。 / The non-secret number of the native public operation; independent of Core request_id, the whole process is monotonous and does not go back.
internal final class OperationIdentifiers: @unchecked Sendable {
    static let shared = OperationIdentifiers()
    private let lock = NSLock()
    private var next: UInt64
    internal init(next: UInt64 = 1) { self.next = next }
    internal func allocate() throws -> String {
        lock.lock()
        defer { lock.unlock() }
        guard next != 0 else { throw CitizenSDKError(.unavailable, "operation identity space exhausted") }
        let value = next
        next = value == UInt64.max ? 0 : value + 1
        return String(value)
    }
}

/// 一个真实接纳操作的结果与取消关联；内部就绪锁存器的ID不进入公开通道。 / The result of a real acceptance operation is associated with the cancellation; the ID of the internally ready lock does not enter the public channel.
public final class CitizenSDKOperation<Value: Sendable>: @unchecked Sendable {
    public let operationID: String
    private let lock = NSLock()
    private var outcome: Result<Value, Error>?
    private var waiters: [(Result<Value, Error>) -> Void] = []
    private let cancelAction: () throws -> Bool

    internal init(operationID: String = UUID().uuidString, cancel: @escaping () throws -> Bool) {
        self.operationID = operationID
        self.cancelAction = cancel
    }

    public func value() async throws -> Value {
        try await withCheckedThrowingContinuation { continuation in
            observe { result in
                switch result {
                case let .success(value): continuation.resume(returning: value)
                case let .failure(error): continuation.resume(throwing: error)
                }
            }
        }
    }

    @discardableResult
    public func cancel() throws -> Bool { try cancelAction() }

    /// 只变换完成值，关联标识和取消仍属于同一真实Core操作。 / Only transform the completion value, and the association identification and cancellation are still the same real Core operation.
    internal func map<Output: Sendable>(_ transform: @escaping (Value) throws -> Output) -> CitizenSDKOperation<Output> {
        let output = CitizenSDKOperation<Output>(operationID: operationID, cancel: cancel)
        observe { result in output.complete(result.flatMap { value in Result { try transform(value) } }) }
        return output
    }

    internal func observe(_ observer: @escaping (Result<Value, Error>) -> Void) {
        lock.lock()
        if let outcome {
            lock.unlock()
            observer(outcome)
        } else {
            waiters.append(observer)
            lock.unlock()
        }
    }

    internal func complete(_ result: Result<Value, Error>) {
        lock.lock()
        guard outcome == nil else { lock.unlock(); return }
        outcome = result
        let callbacks = waiters
        waiters.removeAll(keepingCapacity: false)
        lock.unlock()
        callbacks.forEach { $0(result) }
    }
}

// 管理Apple一次性钱包准备资源的提交、消费和释放。 / Manage the submission, consumption and release of Apple disposable wallet preparation resources.


/// 无窗口的一次性准备资源；接纳失败可重试，接纳后的异步失败不恢复提交资格。 / One-time preparation resources without windows; acceptance failure can be retryed, and asynchronous failure after acceptance will not restore the submission qualification.
public final class CitizenSDKPreparedWallet: @unchecked Sendable, CustomStringConvertible {
    public var description: String { "CitizenSDKPreparedWallet(<redacted>)" }
    private enum State { case open, committing, committed, releasing, released }
    private let lock = NSLock()
    private let core: Core
    private let handle: UInt64
    private var state: State = .open
    private var phrases: [CitizenSDKRecoveryPhrase] = []
    private let released: ((CitizenSDKPreparedWallet) -> Void)?

    init(core: Core, handle: UInt64, released: ((CitizenSDKPreparedWallet) -> Void)? = nil) {
        self.core = core
        self.handle = handle
        self.released = released
    }

    public func recoveryPhrase() throws -> CitizenSDKRecoveryPhrase {
        try lock.withLock {
            guard state == .open else { throw CitizenSDKError(.invalidState, "prepared wallet is already consumed") }
            let phrase = CitizenSDKRecoveryPhrase(buffer: try core.copyPreparedMnemonic(handle))
            phrases.append(phrase)
            return phrase
        }
    }

    /// 只同步完成接纳；实际提交结果与取消都沿原Operation路由。 / Only the acceptance is completed synchronously; the actual submission result and cancellation are routed along the original Operation.
    public func commit() throws -> CitizenSDKOperation<CitizenWalletProfile> {
        try lock.withLock {
            guard state == .open else { throw CitizenSDKError(.invalidState, "prepared wallet is already consumed") }
            state = .committing
        }
        do {
            let operation = try core.commitPrepared(handle)
            // 一旦受理即消耗独立的 Core 准备句柄，即使随后持久钱包变更报告错误也不例外。
            // Acceptance consumes the independent Core prepared handle even if
            // its later durable wallet mutation reports an error.
            lock.withLock { state = .committed }
            return operation.map { value in
                guard let value else { throw CitizenSDKError(.integrity, "wallet commit returned no profile") }
                return value
            }
        } catch {
            lock.withLock { if state == .committing { state = .open } }
            throw error
        }
    }

    public func release() throws {
        let shouldRelease = try lock.withLock { () -> Bool in
            switch state {
            case .open: state = .releasing; return true
            case .committing, .releasing:
                throw CitizenSDKError(.busy, "prepared wallet cleanup is already running")
            case .committed, .released: return false
            }
        }
        if shouldRelease {
            do {
                try core.releasePrepared(handle)
                lock.withLock { state = .released }
            } catch {
                lock.withLock { state = .open }
                throw error
            }
        }
        let owned = lock.withLock { let owned = phrases; phrases.removeAll(); return owned }
        owned.forEach { $0.release() }
        released?(self)
    }

    deinit { try? release() }
}

private extension NSLock {
    func withLock<T>(_ body: () throws -> T) rethrows -> T {
        lock(); defer { unlock() }
        return try body()
    }
}

// 管理恢复词备份副本和私钥一次性交付的敏感资源。 / Manage the sensitive resources of recovery word backup copy and private key one-time delivery.


/// SDK控制的短时备份副本；不承诺清零宿主自行创建的Data或String副本。 / Short-term backup copies controlled by SDK; do not promise to clear the Data or String copies created by the host itself.
public final class CitizenSDKRecoveryPhrase: @unchecked Sendable, CustomStringConvertible {
    public var description: String { "CitizenSDKRecoveryPhrase(<redacted>)" }
    private let lock = NSLock()
    private let buffer: SensitiveBytes
    private var closed = false
    init(buffer: SensitiveBytes) { self.buffer = buffer }

    public var bytes: Data {
        get throws {
            lock.lock(); defer { lock.unlock() }
            guard !closed else { throw CitizenSDKError(.invalidState, "recovery phrase is released") }
            return buffer.copyData()
        }
    }

    public func release() {
        lock.lock(); defer { lock.unlock() }
        if !closed { closed = true; buffer.clear() }
    }
    deinit { release() }
}

/// 工作线程只在短锁内复制 32 字节；不等待主线程、不反调 Core，也不构造秘密 String。 / The working thread only copies 32 bytes in the short lock; does not wait for the main thread, does not reverse Core, and does not construct secret String.
internal final class PrivateKeyReceiver: @unchecked Sendable {
    private let lock = NSLock()
    private var value = [UInt8](repeating: 0, count: 32)
    private var viewID: UInt64 = 0
    private var hostOperationID: UInt64?
    private var registerAuthentication: ((UInt64) -> Int32)?
    private var closed = false
    private var populated = false
    private var lastCode: Int32?
    private var listener: (@Sendable (Int32) -> Void)?

    func bind(_ id: UInt64) {
        lock.lock(); defer { lock.unlock() }
        precondition(!closed && id != 0 && (viewID == 0 || viewID == id))
        viewID = id
    }

    func listen(_ value: @escaping @Sendable (Int32) -> Void) {
        lock.lock(); listener = value; let code = lastCode; lock.unlock()
        if let code { value(code) }
    }

    func bindAuthenticationRegistry(_ register: @escaping (UInt64) -> Int32) {
        lock.lock(); defer { lock.unlock() }
        registerAuthentication = register
    }

    /// 只登记本查看真实 unwrap 的身份；其它请求或重复关联不能获得焦点豁免。 / Only register this to view the identity of the real unwrap; other requests or duplicate associations cannot be exempted from focus.
    func authorizing(viewID id: UInt64, hostOperationID operationID: UInt64) -> Int32 {
        lock.lock(); defer { lock.unlock() }
        guard !closed else { return CitizenSDKErrorCode.cancelled.rawValue }
        guard id != 0, id == viewID, operationID != 0, hostOperationID == nil else {
            return CitizenSDKErrorCode.integrity.rawValue
        }
        guard let registerAuthentication else { return CitizenSDKErrorCode.integrity.rawValue }
        let code = registerAuthentication(operationID)
        guard code == 0 else { return code }
        hostOperationID = operationID
        return 0
    }

    var authenticationID: UInt64? {
        lock.lock(); defer { lock.unlock() }
        return hostOperationID
    }

    func receive(viewID id: UInt64, bytes: citizensdk_bytes_view_t) -> Int32 {
        guard bytes.len == 32, let source = bytes.data else { return CitizenSDKErrorCode.integrity.rawValue }
        lock.lock()
        guard !closed, !populated, id != 0, viewID == id else {
            lock.unlock()
            return CitizenSDKErrorCode.cancelled.rawValue
        }
        for index in 0..<32 { value[index] = source[index] }
        populated = true
        lock.unlock()
        return 0
    }

    func settled(viewID id: UInt64, code: Int32) {
        lock.lock()
        guard !closed, id != 0, viewID == 0 || viewID == id else { lock.unlock(); return }
        // 早到通知先绑定同一编号；后续不能把它交给另一资源。 / If the notice arrives early, bind the same number first; it cannot be handed over to another resource in the future.
        if viewID == 0 { viewID = id }
        lastCode = code
        let callback = listener
        lock.unlock()
        callback?(code)
    }

    func copyBytes() throws -> Data {
        lock.lock(); defer { lock.unlock() }
        guard !closed, populated else { throw CitizenSDKError(.invalidState, "private key resource is closed") }
        return Data(value)
    }

    func clear() {
        lock.lock(); defer { lock.unlock() }
        closed = true; populated = false
        for index in value.indices { value[index] = 0 }
    }

    var isClearedForTesting: Bool {
        lock.lock(); defer { lock.unlock() }
        return closed && value.allSatisfy { $0 == 0 }
    }

    deinit { clear() }
}

/// 无窗口私钥资源。阶段通知不结束请求；close必须等待实际认证及Core回调排空。 / Windowless private-key resource. Phase notifications do not finish the request; close must await actual authentication and Core callback draining.
@MainActor
public final class CitizenSDKPrivateKey {
    private let owner: Core
    private let receiver = PrivateKeyReceiver()
    private let secretID: UInt64
    private let core: CitizenSDKOperation<Void>
    private let ready = CitizenSDKOperation<Void>(cancel: { false })
    private let revealed = CitizenSDKOperation<Void>(cancel: { false })
    private var stage = 0
    private var ending = false
    private var completed = false
    private var security: ScreenSecurity?
    private let ended: @Sendable (CitizenSDKPrivateKey) -> Void

    internal init(owner: Core, accountID: Data,
                  ended: @escaping @Sendable (CitizenSDKPrivateKey) -> Void) throws {
        self.owner = owner
        self.ended = ended
        (secretID, core) = try owner.openPrivateKeyView(accountID: accountID, buffer: receiver)
        receiver.bind(secretID)
        receiver.listen { [weak self] code in
            // Core借用回调不执行用户续体或反调Core。 / Core borrows callbacks that do not perform user continuation or reverse Core.
            Task { @MainActor [weak self] in self?.settled(code) }
        }
        core.observe { [self] result in
            // 结果观察者跨执行器后仍明确保有同一资源，终态只在MainActor收口。 / As a result, the observer clearly retains the same resource after crossing the actuator, and the final state is only closed in MainActor.
            Task { @MainActor [self] in self.finalize(result) }
        }
        security = ScreenSecurity { [weak self] change in
            guard let self else { return }
            if change == .inactive, let id = self.receiver.authenticationID,
               self.owner.isPrivateKeyAuthenticationActive(id) { return }
            self.requestClose()
        }
    }

    internal func waitUntilReady() async throws { try await ready.value() }

    public func reveal() async throws -> Data {
        guard !ending, stage == 1 else { throw CitizenSDKError(.invalidState, "private key is not ready or already revealed") }
        stage = 2
        do {
            try owner.revealPrivateKeyView(secretID)
            try await revealed.value()
            guard !ending, security?.allowsDelivery == true else {
                requestClose()
                throw CitizenSDKError(.cancelled, "private key delivery was revoked")
            }
            return try receiver.copyBytes()
        } catch {
            requestClose()
            throw error
        }
    }

    public var closed: Void {
        get async throws {
            do { try await core.value(); finalize(.success(())) }
            catch {
                finalize(.failure(error))
                // 打开/查看阶段交付业务错误；此请求已经真实结束，关闭不能重复抛认证错误。 / Open/view stage delivery business error; this request has really ended, and the authentication error cannot be repeated when closed.
            }
        }
    }

    public func close() async throws {
        ending = true
        receiver.clear()
        if let operationID = receiver.authenticationID { owner.cancelPrivateKeyAuthentication(operationID) }
        while !completed {
            do {
                try owner.cancelPrivateKeyView(secretID)
                try owner.finishPrivateKeyView(secretID)
                break
            } catch {
                // 控制失败不伪造终态，保留所有权直到真实请求结束；不丢弃授权Future。 / Control failure does not forge the end state, retains ownership until the end of the real request; does not discard the authorization Future.
                if completed { break }
                try await Task.sleep(nanoseconds: 100_000_000)
            }
        }
        try await closed
    }

    internal nonisolated func requestClose() {
        Task { @MainActor [self] in try? await self.close() }
    }

    private func settled(_ code: Int32) {
        guard !ending else { return }
        guard code == 0 else {
            let error = CitizenSDKError(.checked(code), "private key authorization failed")
            ready.complete(.failure(error)); revealed.complete(.failure(error))
            requestClose()
            return
        }
        if stage == 0 { stage = 1; ready.complete(.success(())) }
        else if stage == 2 {
            guard security?.allowsDelivery == true else { requestClose(); return }
            stage = 3
            revealed.complete(.success(()))
        }
    }

    private func finalize(_ result: Result<Void, Error>) {
        guard !completed else { return }
        completed = true; ending = true; receiver.clear()
        security?.finish(); security = nil
        let error: Error
        switch result {
        case .success: error = CitizenSDKError(.cancelled, "private key resource is closed")
        case let .failure(value): error = value
        }
        ready.complete(.failure(error)); revealed.complete(.failure(error))
        ended(self)
    }

}

// 分配并管理可清零的Apple敏感字节缓冲区。 / Allocate and manage zeroable Apple sensitive byte buffers.


/// 在解分配前归零的固定终身可变字节。 / Fixed-lifetime mutable bytes that are zeroed before deallocation.
internal final class SensitiveBytes {
    private let pointer: UnsafeMutableRawPointer
    let count: Int
    private var cleared = false

    init(bytes: UnsafeRawBufferPointer) {
        count = bytes.count
        pointer = .allocate(byteCount: max(1, count), alignment: 16)
        if count > 0, let base = bytes.baseAddress { pointer.copyMemory(from: base, byteCount: count) }
    }

    init(data: Data) {
        // 数据支持的指针仅在withUnsafeBytes内有效。 返回 关闭的指针和之后的委托创建了一个 悬空的源窗口，因此在数据仍然拥有它时进行分配和复制。
        // A Data-backed pointer is valid only inside withUnsafeBytes. Returning
        // that pointer from the closure and delegating afterwards creates a
        // dangling source window, so allocate and copy while Data still owns it.
        let byteCount = data.count
        let storage = UnsafeMutableRawPointer.allocate(
            byteCount: max(1, byteCount),
            alignment: 16
        )
        data.withUnsafeBytes { source in
            if byteCount > 0, let base = source.baseAddress {
                storage.copyMemory(from: base, byteCount: byteCount)
            }
        }
        count = byteCount
        pointer = storage
    }

    init(count: Int) {
        self.count = count
        pointer = .allocate(byteCount: max(1, count), alignment: 16)
        pointer.initializeMemory(as: UInt8.self, repeating: 0, count: count)
    }

    func withUnsafeBytes<T>(_ body: (UnsafeRawBufferPointer) throws -> T) rethrows -> T {
        precondition(!cleared)
        return try body(UnsafeRawBufferPointer(start: pointer, count: count))
    }

    func withUnsafeMutableBytes<T>(_ body: (UnsafeMutableRawBufferPointer) throws -> T) rethrows -> T {
        precondition(!cleared)
        return try body(UnsafeMutableRawBufferPointer(start: pointer, count: count))
    }

    func copyData() -> Data { withUnsafeBytes { Data($0) } }

    /// 源内部测试仅使用此来证明终端回调的发生 在被控制的缓冲区被清除后。
    /// Source-internal tests use this only to prove terminal callbacks occur
    /// after controlled buffers have been cleared.
    internal var isClearedForTesting: Bool { cleared }

    func clear() {
        guard !cleared else { return }
        pointer.initializeMemory(as: UInt8.self, repeating: 0, count: count)
        cleared = true
    }

    deinit {
        clear()
        pointer.deallocate()
    }
}
