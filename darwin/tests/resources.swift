// 归并同功能SDK测试，保留原XCTest类、断言与生命周期。 / The SDK test is the same function, and the original XCTest class, assertions and lifecycle are retained.

// 验证Apple钱包准备、恢复与异步操作的资源生命周期。 / Verify the resource lifecycle of Apple wallet preparation, recovery and asynchronous operation.

import XCTest
@testable import CitizenSDK

private final class RegistryProbe: @unchecked Sendable { }

final class WalletTests: XCTestCase {
    func testIndependentResourceTicketsDoNotRecreateOneWindowSlot() throws {
        let registry = CloseGate()
        let sdk = RegistryProbe()
        registry.registerOpen(sdk)
        let first = try registry.reserve(sdk), second = try registry.reserve(sdk)
        XCTAssertNotEqual(first, second)
        registry.finish(sdk, token: first)
        XCTAssertEqual(registry.status(sdk), .owned)
        XCTAssertThrowsError(try registry.beginClose(sdk))
        registry.finish(sdk, token: second)
        XCTAssertEqual(registry.status(sdk), .open)
        registry.forget(sdk)
    }

    func testWalletAndCloseAdmissionAreOneAtomicStateMachine() throws {
        let registry = CloseGate()
        let sdk = RegistryProbe()
        registry.registerOpen(sdk)
        XCTAssertEqual(registry.status(sdk), .open)

        let wallet = try registry.reserve(sdk)
        XCTAssertEqual(registry.status(sdk), .owned)
        registry.finish(sdk, token: UUID())
        XCTAssertEqual(registry.status(sdk), .owned, "a stale resource token must not release ownership")
        XCTAssertThrowsError(try registry.beginClose(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
        }
        registry.finish(sdk, token: wallet)

        let close = try XCTUnwrap(registry.beginClose(sdk))
        XCTAssertEqual(registry.status(sdk), .closing)
        XCTAssertThrowsError(try registry.beginClose(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
        }
        XCTAssertThrowsError(try registry.reserve(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
        }
        registry.commitClosed(sdk, reservation: close)
        XCTAssertEqual(registry.status(sdk), .closed)
        XCTAssertNil(try registry.beginClose(sdk))
        XCTAssertThrowsError(try registry.reserve(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .invalidState)
        }

        registry.forget(sdk)
        XCTAssertNil(registry.status(sdk))
    }

    func testCloseFailureRollsBackOnlyBeforeABITeardownStarts() throws {
        let registry = CloseGate()
        let sdk = RegistryProbe()
        registry.registerOpen(sdk)

        let preTeardown = try XCTUnwrap(registry.beginClose(sdk))
        XCTAssertFalse(registry.failClose(sdk, reservation: preTeardown, teardownStarted: false))
        XCTAssertEqual(registry.status(sdk), .open)
        let wallet = try registry.reserve(sdk)
        registry.finish(sdk, token: wallet)

        let partialTeardown = try XCTUnwrap(registry.beginClose(sdk))
        XCTAssertFalse(registry.failClose(sdk, reservation: preTeardown, teardownStarted: false),
                       "a stale close token must not alter a newer attempt")
        XCTAssertEqual(registry.status(sdk), .closing)
        XCTAssertTrue(registry.failClose(sdk, reservation: partialTeardown, teardownStarted: true))
        XCTAssertEqual(registry.status(sdk), .closing)
        XCTAssertThrowsError(try registry.reserve(sdk))

        let retry = try XCTUnwrap(registry.beginClose(sdk))
        XCTAssertFalse(registry.failClose(sdk, reservation: retry, teardownStarted: false),
                       "a retry inherited from persistent closing must stay fail-closed")
        XCTAssertEqual(registry.status(sdk), .closing)
        let finalRetry = try XCTUnwrap(registry.beginClose(sdk))
        registry.commitClosed(sdk, reservation: finalRetry)
        XCTAssertEqual(registry.status(sdk), .closed)
    }

    func testSupervisedPreTeardownFailureStaysClosingBetweenRetries() throws {
        let registry = CloseGate()
        let sdk = RegistryProbe()
        registry.registerOpen(sdk)

        let supervised = try XCTUnwrap(registry.beginClose(sdk, origin: .supervised))
        XCTAssertFalse(registry.failClose(sdk, reservation: supervised, teardownStarted: false),
                       "the existing supervisor owns retry; no second handoff is needed")
        XCTAssertEqual(registry.status(sdk), .closing)
        XCTAssertThrowsError(try registry.reserve(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
        }

        let retry = try XCTUnwrap(registry.beginClose(sdk, origin: .supervised))
        registry.commitClosed(sdk, reservation: retry)
        XCTAssertEqual(registry.status(sdk), .closed)
    }

    func testConcurrentWalletReserveCannotEnterClosePreflightWindow() throws {
        let registry = CloseGate()
        let sdk = RegistryProbe()
        registry.registerOpen(sdk)
        let closeReserved = DispatchSemaphore(value: 0)
        let permitFailure = DispatchSemaphore(value: 0)
        let closeFinished = DispatchSemaphore(value: 0)

        DispatchQueue.global(qos: .userInitiated).async {
            let reservation = try? registry.beginClose(sdk)
            closeReserved.signal()
            permitFailure.wait()
            if let reservation {
                _ = registry.failClose(sdk, reservation: reservation, teardownStarted: false)
            }
            closeFinished.signal()
        }

        XCTAssertEqual(closeReserved.wait(timeout: .now() + 1), .success)
        XCTAssertEqual(registry.status(sdk), .closing)
        XCTAssertThrowsError(try registry.beginClose(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
        }
        XCTAssertThrowsError(try registry.reserve(sdk)) { error in
            XCTAssertEqual((error as? CitizenSDKError)?.code, .busy)
        }
        permitFailure.signal()
        XCTAssertEqual(closeFinished.wait(timeout: .now() + 1), .success)
        XCTAssertEqual(registry.status(sdk), .open)

        let wallet = try registry.reserve(sdk)
        registry.finish(sdk, token: wallet)
        XCTAssertEqual(registry.status(sdk), .open)
    }
}

// 以合成字节验证敏感缓冲区借用、复制和清零。 / Verify the borrowing, copying and zeroing of sensitive buffers with synthetic bytes.

import Foundation

final class BytesTests: XCTestCase {
    func testPrivateAuthorizationBindsOnlyThisViewAndRejectsLateOrUnrelatedOperations() {
        let display = PrivateKeyReceiver()
        display.bind(7)
        var registered: [UInt64] = []
        display.bindAuthenticationRegistry { registered.append($0); return 0 }
        XCTAssertEqual(display.authorizing(viewID: 8, hostOperationID: 19), CitizenSDKErrorCode.integrity.rawValue)
        XCTAssertEqual(display.authorizing(viewID: 7, hostOperationID: 0), CitizenSDKErrorCode.integrity.rawValue)
        XCTAssertNil(display.authenticationID)
        XCTAssertEqual(display.authorizing(viewID: 7, hostOperationID: 19), 0)
        XCTAssertEqual(display.authenticationID, 19)
        XCTAssertEqual(registered, [19])
        XCTAssertEqual(display.authorizing(viewID: 7, hostOperationID: 20), CitizenSDKErrorCode.integrity.rawValue)
        display.clear()
        XCTAssertEqual(display.authorizing(viewID: 7, hostOperationID: 21), CitizenSDKErrorCode.cancelled.rawValue)
        XCTAssertEqual(registered, [19], "late or unrelated authentication must never register")
    }

    func testPrivateViewBufferHasBoundedHexRenderingAndRejectsLateDisplay() throws {
        let display = PrivateKeyReceiver()
        display.bind(7)
        // 仅构造公开合成字节验证显示边界，不创建或读取钱包/真实密钥。 / Only construct the public composite byte verification display boundary, do not create or read the wallet/real key.
        let source = (0..<32).map(UInt8.init)
        // XCTest断言所在借用闭包可抛错；经try传回测试运行器，不吞掉失败或延长指针寿命。 / The borrowed closure where XCTest assertions is located can throw errors; it is sent back to the test runner through try, which does not swallow failure or extend the pointer life.
        try source.withUnsafeBufferPointer { bytes in
            let borrowed = citizensdk_bytes_view_t(data: bytes.baseAddress, len: 32)
            XCTAssertEqual(display.receive(viewID: 8, bytes: borrowed), CitizenSDKErrorCode.cancelled.rawValue)
            XCTAssertEqual(display.receive(viewID: 7, bytes: borrowed), 0)
            XCTAssertEqual(display.receive(viewID: 7, bytes: borrowed), CitizenSDKErrorCode.cancelled.rawValue)
            XCTAssertEqual(try? display.copyBytes(), Data(source))
            display.clear()
            XCTAssertTrue(display.isClearedForTesting)
            XCTAssertEqual(display.receive(viewID: 7, bytes: borrowed), CitizenSDKErrorCode.cancelled.rawValue)
            XCTAssertThrowsError(try display.copyBytes())
        }
    }

    func testPrivateViewBufferRejectsMalformedLengthBeforeReadingAndHandlesEarlySettlement() {
        let display = PrivateKeyReceiver()
        display.settled(viewID: 9, code: CitizenSDKErrorCode.notFound.rawValue)
        display.bind(9)
        let notified = expectation(description: "early no-secret settlement")
        display.listen { code in
            XCTAssertEqual(code, CitizenSDKErrorCode.notFound.rawValue)
            notified.fulfill()
        }
        XCTAssertEqual(display.receive(viewID: 9, bytes: .init(data: nil, len: 32)), CitizenSDKErrorCode.integrity.rawValue)
        wait(for: [notified], timeout: 1)
        display.clear()
        XCTAssertTrue(display.isClearedForTesting)
    }

    func testControlledBufferCopiesAndClearsBeforeTerminalCallback() {
        let first = SensitiveBytes(data: Data([1, 2, 3]))
        let second = SensitiveBytes(data: Data([4, 5, 6]))
        XCTAssertEqual(first.copyData(), Data([1, 2, 3]))
        XCTAssertFalse(first.isClearedForTesting)

        first.clear(); second.clear()
        XCTAssertTrue(first.isClearedForTesting && second.isClearedForTesting)
    }

    func testSensitiveTextRejectsOversizedUtf8() {
        XCTAssertEqual(try? Core.validateWalletInput(String(repeating: "a", count: 1_025), kind: 1, wordCount: 0).reason, .inputTooLong)
    }
}

// 恢复前的识别不能完成恢复验收；状态只在锁内读写。 / The identification before recovery cannot complete the recovery acceptance; the status can only be read and written in the lock.
private final class CapturePhase: @unchecked Sendable {
    private let lock=NSLock()
    private var resumed=false, preview=false, scanned=false
    func resume() { lock.lock(); resumed=true; lock.unlock() }
    func acceptPreview() -> Bool {
        lock.lock(); defer { lock.unlock() }
        guard !preview else { return false }; preview=true; return true
    }
    func acceptScan() -> Bool {
        lock.lock(); defer { lock.unlock() }
        guard resumed && !scanned else { return false }; scanned=true; return true
    }
}

// 同一显式硬件组使用SDK实际采集管线；对端展示公开测试账户的二维码。 / The same explicit hardware group uses the SDK to actually collect the pipeline; the QR code of the public test account is displayed at the other end.
extension HardwareTests {
    func testPhysicalCameraPauseResumeScanAndDrain() async throws {
        XCTAssertEqual(ProcessInfo.processInfo.environment["CITIZENSDK_HARDWARE"],"true")
        let sdk=try CitizenSdk.open(modules:.qr)
        defer { try? sdk.close() }
        let expected=try sdk.qrEncodeAccountID(Data(repeating:7,count:32))
        let scanned=expectation(description:"恢复后跨设备识别公开测试账户")
        let phase=CapturePhase()
        let preview=expectation(description:"真实相机预览")
        let closed=expectation(description:"关闭后排空采集")
        closed.assertForOverFulfill=true
        let capture=try await sdk.openCapture(purpose:.accountTarget,listener:.init(
            result:{ value in XCTAssertEqual(value.document.canonicalText,expected); if phase.acceptScan() { scanned.fulfill() } },
            error:{ failure in XCTFail("真实相机失败：\(failure.code)") },
            frame:{ value in XCTAssertGreaterThan(value.width,0); XCTAssertGreaterThan(value.height,0); if phase.acceptPreview() { preview.fulfill() } },
            closed:{ closed.fulfill() }))
        do {
            await fulfillment(of:[preview],timeout:30)
            try await capture.pause()
            try await capture.resume()
            phase.resume()
            await fulfillment(of:[scanned],timeout:120)
            try await capture.close()
            await fulfillment(of:[closed],timeout:10)
            XCTAssertNil(capture.copyPixelBuffer())
        } catch { try? await capture.close(); throw error }
    }
}
