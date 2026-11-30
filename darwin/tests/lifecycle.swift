// 归并同功能SDK测试，保留原XCTest类、断言与生命周期。 / The SDK test is the same function, and the original XCTest class, assertions and lifecycle are retained.

// 验证Apple实例及回调的存活、重入、排空和关闭协调。 / Verify Apple instance/callback liveness, reentrancy, draining, and closure coordination.

import XCTest
@testable import CitizenSDK

private actor RetryProbe {
    private var attempts = 0
    func attempt(succeedAt: Int) -> Bool {
        attempts += 1
        return attempts == succeedAt
    }
    func count() -> Int { attempts }
}

private final class LifetimeProbe {
    private let onDeinit: () -> Void
    init(onDeinit: @escaping () -> Void) { self.onDeinit = onDeinit }
    deinit { onDeinit() }
}

private final class LockedFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    func set() { lock.lock(); value = true; lock.unlock() }
    func get() -> Bool { lock.lock(); defer { lock.unlock() }; return value }
}

/// XCTest的预期被故意放在一个记录的后面 在他们越过Dispatch的`@Sendable`闭合边界之前，可发送中继。
/// XCTest expectations are intentionally kept behind one documented
/// Sendable relay before they cross Dispatch's `@Sendable` closure boundary.
private final class ExpectationRelay: @unchecked Sendable {
    private let expectation: XCTestExpectation
    init(_ expectation: XCTestExpectation) { self.expectation = expectation }
    func fulfill() { expectation.fulfill() }
}

private final class LockProbe: @unchecked Sendable {
    let value = NSRecursiveLock()
}

final class LifecycleTests: XCTestCase {
    func testHistoryEventPreservesSequenceWithoutSnapshotOrResultOwnership() throws {
        XCTAssertEqual(CitizenSDKEvent.historyChanged(sequence: 7), .historyChanged(sequence: 7))
        XCTAssertNotEqual(CitizenSDKEvent.historyChanged(sequence: 7), .historyChanged(sequence: 8))
        let finalized = try CitizenBlockRef(
            hash: Data(repeating: 3, count: 32), number: 9, finality: .finalized)
        XCTAssertEqual(
            CitizenSDKEvent.finalizedBlockChanged(sequence: 8, finalized: finalized),
            .finalizedBlockChanged(sequence: 8, finalized: finalized))
    }
    private enum ProbeFailure: Error { case lifecycle, install }

    func testOpenLifecycleFailureRunsCleanupAndPreservesError() {
        var cleanups = 0
        XCTAssertThrowsError(try CitizenSdk.finalizeOpen(
            lifecycle: { throw ProbeFailure.lifecycle },
            install: { _ in XCTFail("install must not run") },
            cleanup: { cleanups += 1 }
        )) { XCTAssertTrue($0 is ProbeFailure) }
        XCTAssertEqual(cleanups, 1)
    }

    func testOpenListenerInstallFailureRunsCleanup() {
        var cleanups = 0
        XCTAssertThrowsError(try CitizenSdk.finalizeOpen(
            lifecycle: { .created },
            install: { _ -> Int in throw ProbeFailure.install },
            cleanup: { cleanups += 1 }
        ))
        XCTAssertEqual(cleanups, 1)
    }

    func testSuccessfulOpenFinalizationDoesNotCleanup() throws {
        var cleanups = 0
        let value: Int = try CitizenSdk.finalizeOpen(
            lifecycle: { .created }, install: { _ in 9 }, cleanup: { cleanups += 1 }
        )
        XCTAssertEqual(value, 9)
        XCTAssertEqual(cleanups, 0)
    }

    func testPreparedReleaseFailurePreventsDestroyAndCanRetry() throws {
        var firstAttempt = true
        var destroyed = 0
        func closeAttempt() throws {
            try Core.releasePreparedBeforeDestroy(
                [7],
                release: { _ in
                    if firstAttempt { firstAttempt = false; throw ProbeFailure.install }
                },
                destroy: { destroyed += 1 }
            )
        }

        XCTAssertThrowsError(try closeAttempt())
        XCTAssertEqual(destroyed, 0)
        XCTAssertNoThrow(try closeAttempt())
        XCTAssertEqual(destroyed, 1)
    }

    func testSuccessfulABITeardownCommitsEveryStageAndReleasesOnce() throws {
        let coordinator = Teardown()
        var calls: [String] = []
        var releases = 0
        try coordinator.perform(
            unsubscribe: { calls.append("unsubscribe") },
            clearCallback: { calls.append("clear") },
            destroy: { calls.append("destroy") },
            didDestroy: { releases += 1 }
        )
        XCTAssertEqual(calls, ["unsubscribe", "clear", "destroy"])
        XCTAssertEqual(coordinator.snapshot.phase, .closed)
        XCTAssertEqual(releases, 1)

        try coordinator.perform(
            unsubscribe: { XCTFail("closed coordinator unsubscribed twice") },
            clearCallback: { XCTFail("closed coordinator cleared twice") },
            destroy: { XCTFail("closed coordinator destroyed twice") },
            didDestroy: { releases += 1 }
        )
        XCTAssertEqual(releases, 1)
    }

    func testUnsubscribeFailureDoesNotGuessCommitAndBlocksNewWork() throws {
        let coordinator = Teardown()
        var attempts = 0
        var clearCount = 0
        var destroyCount = 0
        XCTAssertThrowsError(try coordinator.perform(
            unsubscribe: {
                attempts += 1
                if attempts == 1 { throw ProbeFailure.install }
            },
            clearCallback: { clearCount += 1 },
            destroy: { destroyCount += 1 },
            didDestroy: { }
        ))
        XCTAssertEqual(coordinator.snapshot.phase, .live)
        XCTAssertTrue(coordinator.snapshot.teardownStarted)
        XCTAssertThrowsError(try coordinator.requireOperational())
        XCTAssertEqual(clearCount, 0)
        XCTAssertEqual(destroyCount, 0)

        try coordinator.perform(
            unsubscribe: { attempts += 1 },
            clearCallback: { clearCount += 1 },
            destroy: { destroyCount += 1 },
            didDestroy: { }
        )
        XCTAssertEqual(attempts, 2)
        XCTAssertEqual(clearCount, 1)
        XCTAssertEqual(destroyCount, 1)
    }

    func testCallbackClearFailureRetriesFromMonitorStopped() throws {
        let coordinator = Teardown()
        var unsubscribeCount = 0
        var clearCount = 0
        var destroyCount = 0
        XCTAssertThrowsError(try coordinator.perform(
            unsubscribe: { unsubscribeCount += 1 },
            clearCallback: { clearCount += 1; throw ProbeFailure.install },
            destroy: { destroyCount += 1 },
            didDestroy: { }
        ))
        XCTAssertEqual(coordinator.snapshot.phase, .monitorStopped)
        XCTAssertEqual(destroyCount, 0)

        try coordinator.perform(
            unsubscribe: { unsubscribeCount += 1 },
            clearCallback: { clearCount += 1 },
            destroy: { destroyCount += 1 },
            didDestroy: { }
        )
        XCTAssertEqual(unsubscribeCount, 1)
        XCTAssertEqual(clearCount, 2)
        XCTAssertEqual(destroyCount, 1)
    }

    func testEveryDestroyFailureRetriesDestroyOnly() throws {
        for failure in [CitizenSDKError(.busy, "busy"), CitizenSDKError(.storage, "teardown") ] {
            let coordinator = Teardown()
            var unsubscribeCount = 0
            var clearCount = 0
            var destroyCount = 0
            XCTAssertThrowsError(try coordinator.perform(
                unsubscribe: { unsubscribeCount += 1 },
                clearCallback: { clearCount += 1 },
                destroy: { destroyCount += 1; throw failure },
                didDestroy: { }
            ))
            XCTAssertEqual(coordinator.snapshot.phase, .destroyOnly)

            try coordinator.perform(
                unsubscribe: { unsubscribeCount += 1 },
                clearCallback: { clearCount += 1 },
                destroy: { destroyCount += 1 },
                didDestroy: { }
            )
            XCTAssertEqual(unsubscribeCount, 1)
            XCTAssertEqual(clearCount, 1)
            XCTAssertEqual(destroyCount, 2)
            XCTAssertEqual(coordinator.snapshot.phase, .closed)
        }
    }

    func testCallbackOrSubscribeSetupFailureConvergesThroughSameMachine() {
        for setupPoint in ["callbackInstall", "capabilitySubscribe"] {
            var calls: [String] = []
            XCTAssertThrowsError(try Core.bindOrRecover(
                bind: { calls.append(setupPoint); throw ProbeFailure.install },
                close: { calls.append("close") },
                supervise: { calls.append("supervise") }
            )) { XCTAssertTrue($0 is ProbeFailure) }
            XCTAssertEqual(calls, [setupPoint, "close"])
        }
    }

    func testBindingFailureCloseFailureTransfersToSupervisor() {
        var calls: [String] = []
        XCTAssertThrowsError(try Core.bindOrRecover(
            bind: { calls.append("bind"); throw ProbeFailure.install },
            close: { calls.append("close"); throw CitizenSDKError(.busy, "fixture") },
            supervise: { calls.append("supervise") }
        )) { XCTAssertTrue($0 is ProbeFailure) }
        XCTAssertEqual(calls, ["bind", "close", "supervise"])
    }

    func testABIRetainLeaseSurvivesFailureAndReleasesAfterDestroyOnly() throws {
        var deinits = 0
        var owner: LifetimeProbe? = LifetimeProbe { deinits += 1 }
        weak let weakOwner = owner
        let lease = RetainLease(owner!)
        owner = nil
        XCTAssertNotNil(weakOwner)
        XCTAssertTrue(lease.isArmed)

        let coordinator = Teardown()
        XCTAssertThrowsError(try coordinator.perform(
            unsubscribe: { }, clearCallback: { },
            destroy: { throw CitizenSDKError(.busy, "fixture") },
            didDestroy: { lease.releaseAfterSuccessfulDestroy() }
        ))
        XCTAssertNotNil(weakOwner)
        XCTAssertEqual(deinits, 0)

        try coordinator.perform(
            unsubscribe: { XCTFail("must be destroy-only") },
            clearCallback: { XCTFail("must be destroy-only") },
            destroy: { },
            didDestroy: { lease.releaseAfterSuccessfulDestroy() }
        )
        XCTAssertNil(weakOwner)
        XCTAssertEqual(deinits, 1)
        XCTAssertFalse(lease.isArmed)
        lease.releaseAfterSuccessfulDestroy()
        XCTAssertEqual(deinits, 1)
    }

    func testEveryTeardownStageFailureKeepsBorrowedContextUntilRecovery() throws {
        enum Stage: CaseIterable { case unsubscribe, clearCallback, destroy }

        for failedStage in Stage.allCases {
            var deinits = 0
            var owner: LifetimeProbe? = LifetimeProbe { deinits += 1 }
            weak let weakOwner = owner
            let lease = RetainLease(owner!)
            owner = nil
            let coordinator = Teardown()
            var injectFailure = true

            func failOnce(_ stage: Stage) throws {
                if failedStage == stage, injectFailure {
                    injectFailure = false
                    throw ProbeFailure.install
                }
            }

            func attempt() throws {
                try coordinator.perform(
                    unsubscribe: { try failOnce(.unsubscribe) },
                    clearCallback: { try failOnce(.clearCallback) },
                    destroy: { try failOnce(.destroy) },
                    didDestroy: { lease.releaseAfterSuccessfulDestroy() }
                )
            }

            XCTAssertThrowsError(try attempt())
            XCTAssertNotNil(weakOwner)
            XCTAssertTrue(lease.isArmed)
            XCTAssertEqual(deinits, 0)
            XCTAssertNoThrow(try attempt())
            XCTAssertNil(weakOwner)
            XCTAssertFalse(lease.isArmed)
            XCTAssertEqual(deinits, 1)
        }
    }

    func testSuccessfulDestroyDropsHostWhileClosedFacadeOwnerRemainsAlive() throws {
        var hostDeinits = 0
        var ownerDeinits = 0
        var host: LifetimeProbe? = LifetimeProbe { hostDeinits += 1 }
        var facadeOwner: LifetimeProbe? = LifetimeProbe { ownerDeinits += 1 }
        weak let weakHost = host
        weak let weakOwner = facadeOwner
        let resources = BorrowedResources(host: host!, owner: facadeOwner!)
        host = nil

        let coordinator = Teardown()
        XCTAssertThrowsError(try coordinator.perform(
            unsubscribe: { },
            clearCallback: { },
            destroy: { throw CitizenSDKError(.busy, "fixture") },
            didDestroy: { resources.releaseAfterSuccessfulDestroy() }
        ))
        XCTAssertNotNil(weakHost)
        XCTAssertNotNil(weakOwner)
        XCTAssertTrue(resources.hasHost)
        XCTAssertTrue(resources.isOwnerLeaseArmed)

        try coordinator.perform(
            unsubscribe: { XCTFail("destroy retry must not unsubscribe") },
            clearCallback: { XCTFail("destroy retry must not clear callback") },
            destroy: { },
            didDestroy: { resources.releaseAfterSuccessfulDestroy() }
        )
        XCTAssertNil(weakHost)
        XCTAssertEqual(hostDeinits, 1)
        XCTAssertNotNil(weakOwner, "a still-live closed facade owner is intentionally retained by the caller")
        XCTAssertFalse(resources.hasHost)
        XCTAssertFalse(resources.isOwnerLeaseArmed)

        resources.releaseAfterSuccessfulDestroy()
        XCTAssertEqual(hostDeinits, 1)
        facadeOwner = nil
        XCTAssertNil(weakOwner)
        XCTAssertEqual(ownerDeinits, 1)
    }

    func testBindingFailureAndFailedCleanupRetainUntilSupervisorRetry() throws {
        var deinits = 0
        var owner: LifetimeProbe? = LifetimeProbe { deinits += 1 }
        weak let weakOwner = owner
        let lease = RetainLease(owner!)
        owner = nil
        let coordinator = Teardown()
        var destroyAttempts = 0
        var supervised = 0

        XCTAssertThrowsError(try Core.bindOrRecover(
            bind: { throw ProbeFailure.install },
            close: {
                try coordinator.perform(
                    unsubscribe: { },
                    clearCallback: { },
                    destroy: {
                        destroyAttempts += 1
                        throw CitizenSDKError(.busy, "fixture")
                    },
                    didDestroy: { lease.releaseAfterSuccessfulDestroy() }
                )
            },
            supervise: { supervised += 1 }
        )) { XCTAssertTrue($0 is ProbeFailure) }
        XCTAssertEqual(supervised, 1)
        XCTAssertNotNil(weakOwner)
        XCTAssertEqual(deinits, 0)

        try coordinator.perform(
            unsubscribe: { XCTFail("recovery must already be destroy-only") },
            clearCallback: { XCTFail("recovery must already be destroy-only") },
            destroy: { destroyAttempts += 1 },
            didDestroy: { lease.releaseAfterSuccessfulDestroy() }
        )
        XCTAssertEqual(destroyAttempts, 2)
        XCTAssertNil(weakOwner)
        XCTAssertEqual(deinits, 1)
    }

    func testSupervisedRetryEventuallyRecovers() async {
        let probe = RetryProbe()
        let recovered = await SupervisedRetry.run(
            maximumAttempts: 4,
            initialDelayNanoseconds: 0
        ) { await probe.attempt(succeedAt: 3) }
        XCTAssertTrue(recovered)
        let attempts = await probe.count()
        XCTAssertEqual(attempts, 3)
    }

    func testSupervisedCloseUsesCoreLifecycleInsteadOfDelayedFacadeCache() throws {
        // 公共事件缓存可能仍然在Core之后说正在运行 完成停止。 恢复必须改用注入的C生命周期。
        // The public event cache may still say running after Core has already
        // completed stop. Recovery must use the injected C lifecycle instead.
        let delayedFacadeCache = CitizenSDKLifecycle.running
        var coreQueries = 0
        let action = try Core.supervisedCloseAction(
            teardownStarted: false,
            lifecycle: {
                coreQueries += 1
                return .stopped
            }
        )
        XCTAssertEqual(delayedFacadeCache, .running)
        XCTAssertEqual(coreQueries, 1)
        XCTAssertEqual(action, .close)
    }

    func testSupervisedCloseQueryFailureDoesNotEnterTeardown() {
        XCTAssertThrowsError(try Core.supervisedCloseAction(
            teardownStarted: false,
            lifecycle: { throw ProbeFailure.lifecycle }
        )) { XCTAssertTrue($0 is ProbeFailure) }
    }

    func testSupervisedCloseLifecyclePolicyIsFailClosed() throws {
        XCTAssertEqual(try Core.supervisedCloseAction(
            teardownStarted: false, lifecycle: { .running }
        ), .stopThenClose)
        for lifecycle in [CitizenSDKLifecycle.created, .stopped, .startFailed, .disposed] {
            XCTAssertEqual(try Core.supervisedCloseAction(
                teardownStarted: false, lifecycle: { lifecycle }
            ), .close)
        }
        for lifecycle in [CitizenSDKLifecycle.starting, .importingState] {
            XCTAssertThrowsError(try Core.supervisedCloseAction(
                teardownStarted: false, lifecycle: { lifecycle }
            )) { error in
                XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
            }
        }
    }

    func testPartialTeardownNeverQueriesLifecycleAgain() throws {
        var queried = false
        let action = try Core.supervisedCloseAction(
            teardownStarted: true,
            lifecycle: {
                queried = true
                return .running
            }
        )
        XCTAssertFalse(queried)
        XCTAssertEqual(action, .close)
    }

    func testAuthoritativeCloseGateRejectsDelayedRunningLifecycle() {
        let delayedFacadeCache = CitizenSDKLifecycle.created
        XCTAssertEqual(delayedFacadeCache, .created)
        XCTAssertThrowsError(try Core.requireCheckpointSafeForClose(.running)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .invalidState)
        }
        for lifecycle in [CitizenSDKLifecycle.starting, .importingState] {
            XCTAssertThrowsError(try Core.requireCheckpointSafeForClose(lifecycle)) { error in
                XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
            }
        }
        for lifecycle in [CitizenSDKLifecycle.created, .stopped, .startFailed] {
            XCTAssertNoThrow(try Core.requireCheckpointSafeForClose(lifecycle))
        }
        XCTAssertThrowsError(try Core.requireCheckpointSafeForClose(.disposed))
    }

    func testPartialTeardownCloseGateNeverQueriesCoreLifecycle() throws {
        let lock = NSRecursiveLock()
        var queried = false
        var bodyRan = false
        try Core.withCheckpointSafeCloseGate(
            lock: lock,
            checkpointRequired: { false },
            lifecycle: { queried = true; return .running },
            body: { bodyRan = true }
        )
        XCTAssertFalse(queried)
        XCTAssertTrue(bodyRan)
    }

    func testConcurrentStartCannotCrossAuthoritativeCloseGate() {
        let lock = LockProbe()
        let closeAdmitted = DispatchSemaphore(value: 0)
        let releaseClose = DispatchSemaphore(value: 0)
        let closeFinished = DispatchSemaphore(value: 0)
        let startAttempting = DispatchSemaphore(value: 0)
        let startEntered = DispatchSemaphore(value: 0)

        DispatchQueue.global(qos: .userInitiated).async {
            _ = try? Core.withCheckpointSafeCloseGate(
                lock: lock.value,
                checkpointRequired: { true },
                lifecycle: { .created },
                body: {
                    closeAdmitted.signal()
                    releaseClose.wait()
                }
            )
            closeFinished.signal()
        }
        XCTAssertEqual(closeAdmitted.wait(timeout: .now() + 1), .success)

        DispatchQueue.global(qos: .userInitiated).async {
            startAttempting.signal()
            lock.value.lock()
            startEntered.signal()
            lock.value.unlock()
        }
        XCTAssertEqual(startAttempting.wait(timeout: .now() + 1), .success)
        XCTAssertEqual(startEntered.wait(timeout: .now() + 0.05), .timedOut,
                       "start admission entered while close still owned callLock")

        releaseClose.signal()
        XCTAssertEqual(closeFinished.wait(timeout: .now() + 1), .success)
        XCTAssertEqual(startEntered.wait(timeout: .now() + 1), .success)
    }

    func testDeferredStateCallbackReturnsBeforeBlockedCoreQuery() {
        let queue = DispatchQueue(label: "citizensdk.test.deferred-event")
        let gate = DeferredEventGate(queue: queue)
        let simulatedCallLock = NSLock()
        let claimed = expectation(description: "deferred query claimed")
        let completed = expectation(description: "deferred query completed")
        let drained = expectation(description: "deferred delivery drained")
        let claimedRelay = ExpectationRelay(claimed)
        let completedRelay = ExpectationRelay(completed)
        let drainedRelay = ExpectationRelay(drained)
        simulatedCallLock.lock()

        XCTAssertTrue(gate.enqueue {
            claimedRelay.fulfill()
            simulatedCallLock.lock()
            simulatedCallLock.unlock()
            completedRelay.fulfill()
        })
        // 串行围栏在门包装机的`defer`之后运行，而不仅仅是 测试工作信号`completed`后。
        // The serial fence runs after the gate wrapper's `defer`, not merely
        // after the test work signals `completed`.
        queue.async { drainedRelay.fulfill() }
        wait(for: [claimed], timeout: 1)
        XCTAssertEqual(gate.snapshot, .init(accepting: true, pending: 1, active: 1))
        XCTAssertFalse(gate.beginTeardownIfNoActiveDelivery())

        simulatedCallLock.unlock()
        wait(for: [completed, drained], timeout: 1)
        XCTAssertEqual(gate.snapshot, .init(accepting: true, pending: 0, active: 0))
        XCTAssertTrue(gate.beginTeardownIfNoActiveDelivery())
    }

    func testTeardownSuppressesQueuedAndFutureStateQueriesWithoutUnderflow() {
        let queue = DispatchQueue(label: "citizensdk.test.suppressed-event")
        queue.suspend()
        let gate = DeferredEventGate(queue: queue)
        let queried = LockedFlag()
        let drained = expectation(description: "deferred queue drained")
        let drainedRelay = ExpectationRelay(drained)

        XCTAssertTrue(gate.enqueue { queried.set() })
        XCTAssertEqual(gate.snapshot, .init(accepting: true, pending: 1, active: 0))
        XCTAssertTrue(gate.beginTeardownIfNoActiveDelivery())
        XCTAssertFalse(gate.enqueue { queried.set() })
        queue.async { drainedRelay.fulfill() }
        queue.resume()
        wait(for: [drained], timeout: 1)

        XCTAssertFalse(queried.get())
        XCTAssertEqual(gate.snapshot, .init(accepting: false, pending: 0, active: 0))
        XCTAssertTrue(gate.beginTeardownIfNoActiveDelivery())
    }
}

// 验证Apple宿主异步操作的身份、取消和真实完成所有权。 / Verify the identity, cancellation and true completion of the ownership of the Apple host's asynchronous operation.


final class HostTests: XCTestCase {
    func testOperationCompletesObserversExactlyOnce() {
        var cancellations = 0
        var values: [Int] = []
        let operation = CitizenSDKOperation<Int> {
            cancellations += 1
            return true
        }
        operation.observe { if case let .success(value) = $0 { values.append(value) } }
        operation.complete(.success(7))
        operation.complete(.success(8))
        operation.observe { if case let .success(value) = $0 { values.append(value) } }

        XCTAssertEqual(values, [7, 7])
        XCTAssertTrue(try operation.cancel())
        XCTAssertEqual(cancellations, 1)
    }

    func testAcceptedVaultOwnerFinishesAndClearsExactlyOnce() {
        let pointer = UnsafeMutableRawPointer.allocate(byteCount: 32, alignment: 16)
        defer { pointer.deallocate() }
        pointer.initializeMemory(as: UInt8.self, repeating: 0xaa, count: 32)
        var releases = 0
        var completions: [CitizenSDKErrorCode] = []
        let owner = AcceptedVaultOperation(
            output: UnsafeMutableRawBufferPointer(start: pointer, count: 32),
            releasePending: { releases += 1 },
            completion: { completions.append($0) }
        )

        owner.finish(.authenticationCancelled)
        owner.finish(.ok)

        XCTAssertEqual(releases, 1)
        XCTAssertEqual(completions, [.authenticationCancelled])
        let bytes = UnsafeRawBufferPointer(start: pointer, count: 32)
        XCTAssertTrue(bytes.allSatisfy { $0 == 0 })
    }
}

