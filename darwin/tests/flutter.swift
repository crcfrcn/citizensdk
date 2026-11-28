// 归并同功能SDK测试，保留原XCTest类、断言与生命周期。

// 验证Apple Flutter调用形状、类型和非法参数拒绝。

import Foundation
import XCTest
@testable import CitizenSDK
@testable import CitizenSDKFlutter
#if os(iOS)
import Flutter
#else
import FlutterMacOS
#endif
final class CodecTests:XCTestCase {
 func testResourceInputsHaveOneExactShape()throws{
  guard case let .open(modules)=try Codec.decode(method:"open",arguments:[2,32,false])else{return XCTFail()};XCTAssertEqual(modules,.qr)
  let account="0x"+String(repeating:"01",count:32)
  guard case let .account(_,s,n,bytes)=try Codec.decode(method:"openPrivateKey",arguments:[2,"sdk",1,account])else{return XCTFail()};XCTAssertEqual(s,"sdk");XCTAssertEqual(n,1);XCTAssertEqual(bytes,Data(repeating:1,count:32))
  for method in ["close","readDiagnostics"]{_ = try Codec.decode(method:method,arguments:[2,"sdk",2])}
  for method in ["revealPrivateKey","closePrivateKey","closeQrCapture","pauseQrCapture","resumeQrCapture"]{_ = try Codec.decode(method:method,arguments:[2,"sdk",3,"resource"])}
 }
 func testResourceDecoderRejectsWrongTypesAndBounds(){
  for args:[Any?] in [[2,"sdk",true],[2,"sdk",1.0],[2,"sdk",1.5],[2,"sdk",0]]{XCTAssertThrowsError(try Codec.decode(method:"close",arguments:args))}
  XCTAssertThrowsError(try Codec.decode(method:"openPrivateKey",arguments:[2,"sdk",1,17]))
  XCTAssertThrowsError(try Codec.decode(method:"openQrCapture",arguments:[2,"sdk",1,6]))
  XCTAssertThrowsError(try Codec.decode(method:"setQrCaptureTorch",arguments:[2,"sdk",1,"resource",1]))
  XCTAssertThrowsError(try Codec.decode(method:"revealPrivateKey",arguments:[2,"sdk",1,"resource",Data([1])]))
 }
 func testOrdinaryRequestsAreRejectedAtTheResourceBoundary(){for method in ["getWalletState","cancelOperation"]{XCTAssertThrowsError(try Codec.decode(method:method,arguments:[2,"sdk",1])){XCTAssertEqual(($0 as? Codec.ContractFailure)?.code,.unsupported)}}}
}

// 验证Flutter插件主线程隔离、同步入口及卸载后的事件撤销。


/// Mirrors Flutter's generated macOS registrant shape. A top-level Swift 5
/// function is nonisolated without using the Swift 6.1-only declaration
/// spelling. Its body is the compile-time regression gate: an actor-isolated
/// `register(with:)` cannot be called from this synchronous context.
private func registrantProbe(
    _ registrar: FlutterPluginRegistrar
) {
    CitizenSdkPlugin.register(with: registrar)
}

@MainActor
final class PluginTests: XCTestCase {
    func testReplyCompletesOnceBeforeReentrantCallback() {
        var values: [String] = []
        var reply: Reply?
        reply = Reply { value in
            values.append(value as? String ?? "invalid")
            reply?.complete("reentrant")
        }
        reply?.complete("first")
        reply?.complete("duplicate")
        XCTAssertEqual(values, ["first"])
        reply = nil
    }

    // Flutter的同步调用和卸载从非隔离协议入口进入，不能改成异步或依赖隔离遵循降级。
    func testGeneratedCallbackProbesKeepSynchronousFunctionShape() {
        withExtendedLifetime(callbackProbe) {
            XCTAssertTrue(Thread.isMainThread)
        }
    }

    func testDetachedEpochInvalidationRejectsListenerBeforeActorCleanup() async {
        let binding = Binding()
        // 模拟非主线程销毁先撤销事件资格；尚未进行主线程通道收尾时也必须拒绝监听。
        await Task.detached { binding.invalidateEventEpochForDetach() }.value
        let failure = binding.sessions.onListen(withArguments: [2]) { _ in
            XCTFail("销毁后的事件不得交付")
        }
        XCTAssertEqual(failure?.code, "citizensdk.unavailable")
        XCTAssertTrue(binding.beginDetach())
        XCTAssertFalse(binding.beginDetach())
    }

    func testGeneratedRegistrantProbeKeepsSynchronousFunctionShape() {
        // Assigning the generated-code-shaped probe to this exact function
        // type prevents an accidental async or actor-isolated public register
        // contract from compiling, without invoking a fabricated registrar.
        let probe: (FlutterPluginRegistrar) -> Void = registrantProbe
        withExtendedLifetime(probe) {
            XCTAssertTrue(Thread.isMainThread)
        }
    }
}

private func callbackProbe(
    _ plugin: CitizenSdkPlugin,
    _ call: FlutterMethodCall,
    _ result: @escaping FlutterResult,
    _ registrar: FlutterPluginRegistrar
) {
    plugin.handle(call, result: result)
    plugin.detachFromEngine(for: registrar)
}

// 验证Apple Flutter秘密资源仅通过受控接口跨界。

final class SecretTests:XCTestCase {
 func testFailureEnvelopeContainsOnlyStablePublicFields(){let error=Codec.error(.authenticationCancelled,"Cancelled",session:"sdk",sequence:1,method:"openPrivateKey");XCTAssertEqual(error.count,7);XCTAssertEqual(error[3] as? Int64,10);XCTAssertEqual(error[4] as? Int64,3);XCTAssertEqual(error[5] as? String,"openPrivateKey")}
 func testResourceIdentifiersDoNotAcceptPointersOrPayloads(){for value:Any in [1,Data(repeating:1,count:32),["handle":1]]{XCTAssertThrowsError(try Codec.decode(method:"revealPrivateKey",arguments:[2,"sdk",1,value]))}}
}

// 验证Flutter会话、纹理编号及资源关闭与订阅代次。



@MainActor
final class SessionsTests: XCTestCase {
    private enum ProbeFailure: Error { case install, close }

    func testCaptureTextureIDsFollowDarwinRegistryContracts() {
        // iOS 首个真实注册编号是 0；macOS 仅把 0 作为失败哨兵。
        #if os(iOS)
        XCTAssertTrue(Sessions.isCaptureTextureIDValid(0))
        XCTAssertFalse(Sessions.isCaptureTextureIDValid(-1))
        #else
        XCTAssertFalse(Sessions.isCaptureTextureIDValid(0))
        #endif
        XCTAssertTrue(Sessions.isCaptureTextureIDValid(1))
    }

    func testProtocolVersionRejectsBoolAndFloatingNumbers() {
        XCTAssertTrue(Sessions.exactProtocolVersion(NSNumber(value: 2)))
        XCTAssertFalse(Sessions.exactProtocolVersion(NSNumber(value: true)))
        XCTAssertFalse(Sessions.exactProtocolVersion(NSNumber(value: 2.0)))
    }

    func testSubscriptionEpochRejectsStaleGenerationAndOverflow() throws {
        let epoch = SubscriptionEpoch()
        let first = try epoch.advance()
        let queuedGeneration = epoch.snapshot()
        let replacement = try epoch.advance()
        XCTAssertEqual(first, queuedGeneration)
        XCTAssertNotEqual(queuedGeneration, replacement)
        XCTAssertTrue(epoch.accepts(replacement))

        let exhausted = SubscriptionEpoch(UInt64.max)
        XCTAssertThrowsError(try exhausted.advance())
    }

    func testDetachPermanentlyInvalidatesCurrentAndFutureEventGenerations() throws {
        let epoch = SubscriptionEpoch()
        let queuedGeneration = try epoch.advance()
        XCTAssertTrue(epoch.accepts(queuedGeneration))
        XCTAssertTrue(epoch.accepts(nil))

        epoch.invalidate()
        XCTAssertTrue(epoch.isInvalidated)
        XCTAssertFalse(epoch.accepts(queuedGeneration))
        XCTAssertFalse(epoch.accepts(nil))
        XCTAssertThrowsError(try epoch.advance())
    }

    func testRepeatedDetachRevokesHandlersAndEpochExactlyOnceInOrder() {
        let coordinator = DetachCoordinator()
        var order: [String] = []
        let first = coordinator.begin(
            revokeMethodHandler: { order.append("method") },
            revokeEventHandler: { order.append("event") },
            invalidateEventEpoch: { order.append("epoch") }
        )
        let second = coordinator.begin(
            revokeMethodHandler: { order.append("duplicate-method") },
            revokeEventHandler: { order.append("duplicate-event") },
            invalidateEventEpoch: { order.append("duplicate-epoch") }
        )

        XCTAssertTrue(first)
        XCTAssertFalse(second)
        XCTAssertEqual(order, ["method", "event", "epoch"])
    }

    func testDetachCancelsEveryOutstandingOperationBeforeAwaitingAnyCompletion() async {
        var order: [String] = []
        await cancelAndDrain(
            [1, 2, 3],
            cancel: { order.append("cancel-\($0)") },
            wait: { order.append("wait-\($0)") }
        )
        XCTAssertEqual(order, [
            "cancel-1", "cancel-2", "cancel-3",
            "wait-1", "wait-2", "wait-3",
        ])
    }

    func testDetachClosesEverySessionAndSupervisesOnlyFailures() async {
        var closed: [Int] = []
        var supervised: [Int] = []
        await closeSessions(
            [1, 2, 3],
            close: { value in
                closed.append(value)
                if value == 2 { throw ProbeFailure.close }
            },
            recover: { supervised.append($0) }
        )
        XCTAssertEqual(closed, [1, 2, 3])
        XCTAssertEqual(supervised, [2])
    }

    func testOutstandingOwnershipIsRemovedBeforeReentrantDelivery() {
        let id = UUID()
        var outstanding = [id: "operation"]
        XCTAssertEqual(takeOutstanding(id, from: &outstanding), "operation")
        var closeObservedCurrentOperation = true
        closeObservedCurrentOperation = outstanding[id] != nil
        XCTAssertFalse(closeObservedCurrentOperation)
    }

    func testFlutterOpenInstallFailureCleansUpAndPreservesError() {
        var cleanup = 0
        XCTAssertThrowsError(try finalizeOpen(
            9,
            install: { _ in throw ProbeFailure.install },
            cleanup: { _ in cleanup += 1 }
        )) { XCTAssertTrue($0 is ProbeFailure) }
        XCTAssertEqual(cleanup, 1)
    }

    func testFlutterOpenCleanupTransfersFailedCloseToSupervisor() {
        var closes = 0
        var supervises = 0
        closeOrSupervise(
            close: {
                closes += 1
                throw CitizenSDKError(.busy, "fixture")
            },
            supervise: { supervises += 1 }
        )
        XCTAssertEqual(closes, 1)
        XCTAssertEqual(supervises, 1)

        closeOrSupervise(
            close: { closes += 1 },
            supervise: { supervises += 1 }
        )
        XCTAssertEqual(closes, 2)
        XCTAssertEqual(supervises, 1)
    }
}
