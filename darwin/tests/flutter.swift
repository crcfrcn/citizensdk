// 归并同功能SDK测试，保留原XCTest类、断言与生命周期。 / The SDK test is the same function, and the original XCTest class, assertions and lifecycle are retained.

// 验证Apple Flutter调用形状、类型和非法参数拒绝。 / Verify the rejection of Apple Flutter call shapes, types and illegal parameters.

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
 private func resourceArguments(_ arguments:[Any?])->Any?{
  let codec=FlutterStandardMessageCodec.sharedInstance()
  return codec.decode(codec.encode(arguments)!)
 }
 func testOpenPreservesNullAndStringStorageRootsThroughStandardCodec()throws{
  for root:String? in [nil,"/tmp/citizensdk-codec-test"]{
   let arguments=resourceArguments([3,Int(CitizenSDKModules.full.rawValue),false,"CN",FlutterStandardTypedData(bytes:Data([1])),root])
   // 真实Flutter数组把Dart空值表示为NSNull，不能用直接传入Swift nil代替。
   if root==nil{XCTAssertTrue((arguments as? [Any])?[5] is NSNull)}
   guard case let .open(modules,country,bytes,storageRoot)=try Codec.decode(method:"open",arguments:arguments)else{return XCTFail()}
   XCTAssertEqual(modules,.full);XCTAssertEqual(country,"CN");XCTAssertEqual(bytes,Data([1]));XCTAssertEqual(storageRoot,root)
  }
 }
 func testStandardCodecStillRejectsInvalidRequiredFieldsAndStorageRoots(){
  for root:Any in [true,17,1.5,Data([1]),["path"]]{
   XCTAssertThrowsError(try Codec.decode(method:"open",arguments:resourceArguments([3,32,false,"",FlutterStandardTypedData(bytes:Data()),root])))
  }
  for mask:Any? in [nil,true,1.5,0]{
   XCTAssertThrowsError(try Codec.decode(method:"open",arguments:resourceArguments([3,mask,false,"",FlutterStandardTypedData(bytes:Data()),nil])))
  }
  for index in [0,2,3,4]{
   var arguments:[Any?]=[3,32,false,"",FlutterStandardTypedData(bytes:Data()),nil];arguments[index]=nil
   XCTAssertThrowsError(try Codec.decode(method:"open",arguments:resourceArguments(arguments)))
  }
 }
 func testCredentialNullSurvivesStandardCodec()throws{
  let decoded=try Codec.decode(method:"respondCredential",arguments:resourceArguments([3,"sdk",1,"7",nil]))
  guard case let .resource(method,session,sequence,id)=decoded else{return XCTFail()}
  XCTAssertEqual(method,"respondCredential");XCTAssertEqual(session,"sdk");XCTAssertEqual(sequence,1);XCTAssertEqual(id,"7")
 }
 func testCaptureProgressKeepsExactEnvelopeAndRejectsInvalidFacts()throws{
  for progress in [0,1,37,99,100]{
   let event=try Codec.event(session:"sdk",sequence:1,type:"qrCaptureProgress",payload:["camera",progress])
   XCTAssertEqual(event[3] as? String,"qrCaptureProgress")
   XCTAssertEqual((event[4] as? [Any?])?[1] as? Int,progress)
  }
  for payload:[Any?] in [["camera",-1],["camera",101],["camera",1.0],["camera",true],["camera"],["camera",1,"extra"]]{
   XCTAssertThrowsError(try Codec.event(session:"sdk",sequence:1,type:"qrCaptureProgress",payload:payload))
  }
  XCTAssertThrowsError(try Codec.event(session:"sdk",sequence:0,type:"qrCaptureProgress",payload:["camera",0]))
  XCTAssertThrowsError(try Codec.event(session:"sdk",sequence:1,type:"unknown",payload:[]))
 }
 func testResourceInputsHaveOneExactShape()throws{
  guard case let .open(modules,_,_,_) = try Codec.decode(method:"open",arguments:resourceArguments([3,32,false,"",FlutterStandardTypedData(bytes:Data()),nil]))else{return XCTFail()};XCTAssertEqual(modules,.qr)
  let account="0x"+String(repeating:"01",count:32)
  guard case let .account(_,s,n,bytes)=try Codec.decode(method:"openPrivateKey",arguments:[3,"sdk",1,account])else{return XCTFail()};XCTAssertEqual(s,"sdk");XCTAssertEqual(n,1);XCTAssertEqual(bytes,Data(repeating:1,count:32))
  for method in ["close","readDiagnostics"]{_ = try Codec.decode(method:method,arguments:[3,"sdk",2])}
  for method in ["revealPrivateKey","closePrivateKey","closeQrCapture","pauseQrCapture","resumeQrCapture"]{_ = try Codec.decode(method:method,arguments:[3,"sdk",3,"resource"])}
 }
 func testResourceDecoderRejectsWrongTypesAndBounds(){
  for args:[Any?] in [[3,"sdk",true],[3,"sdk",1.0],[3,"sdk",1.5],[3,"sdk",0]]{XCTAssertThrowsError(try Codec.decode(method:"close",arguments:args))}
  XCTAssertThrowsError(try Codec.decode(method:"openPrivateKey",arguments:[3,"sdk",1,17]))
  XCTAssertThrowsError(try Codec.decode(method:"openQrCapture",arguments:[3,"sdk",1,6]))
  XCTAssertThrowsError(try Codec.decode(method:"setQrCaptureTorch",arguments:[3,"sdk",1,"resource",1]))
  XCTAssertThrowsError(try Codec.decode(method:"revealPrivateKey",arguments:[3,"sdk",1,"resource",Data([1])]))
 }
 func testWalletPromptIsScopedAndCarriesDisplayTextOnly() throws {
  let fields: [Any] = [3, "sdk", 5, "Vérification", "Ajouter les comptes", "Autoriser", "Annuler"]
  let decoded = try Codec.decode(method: "setWalletPrompt", arguments: fields)
  guard case let .walletPrompt(session, sequence, addAccounts, authorize, cancel) = decoded else {
    return XCTFail("Expected wallet prompt")
  }
  XCTAssertEqual(session, "sdk"); XCTAssertEqual(sequence, 5)
  XCTAssertEqual(addAccounts, "Ajouter les comptes"); XCTAssertEqual(authorize, "Autoriser")
  XCTAssertEqual(cancel, "Annuler")
  for text in ["", "x\ny", String(repeating: "a", count: 513)] {
    XCTAssertThrowsError(try Codec.decode(method: "setWalletPrompt", arguments: Array(fields.dropLast()) + [text]))
  }
 }
 func testOrdinaryRequestsAreRejectedAtTheResourceBoundary(){for method in ["getWalletState","cancelOperation"]{XCTAssertThrowsError(try Codec.decode(method:method,arguments:[3,"sdk",1])){XCTAssertEqual(($0 as? Codec.ContractFailure)?.code,.unsupported)}}}
}

// 验证Flutter插件主线程隔离、同步入口及卸载后的事件撤销。 / Verify the main thread isolation of the Flutter plug-in, synchronize the entrance and the event cancellation after uninstalling.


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

    // Flutter的同步调用和卸载从非隔离协议入口进入，不能改成异步或依赖隔离遵循降级。 / Flutter's synchronous calls and uninstalls are entered from the non-isolated protocol entrance, and cannot be changed to asynchronous or dependent isolation to follow the downgrade.
    func testGeneratedCallbackProbesKeepSynchronousFunctionShape() {
        withExtendedLifetime(callbackProbe) {
            XCTAssertTrue(Thread.isMainThread)
        }
    }

    func testDetachedEpochInvalidationRejectsListenerBeforeActorCleanup() async {
        let binding = Binding()
        // 模拟非主线程销毁先撤销事件资格；尚未进行主线程通道收尾时也必须拒绝监听。 / Simulate the destruction of non-main thread to cancel the event qualification first; you must also refuse to listen when the main thread channel has not been closed.
        await Task.detached { binding.invalidateEventEpochForDetach() }.value
        let failure = binding.sessions.onListen(withArguments: [3]) { _ in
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

// 验证Apple Flutter秘密资源仅通过受控接口跨界。 / Verify that Apple Flutter's secret resources can only cross the border through the controlled interface.

final class SecretTests:XCTestCase {
 func testFailureEnvelopeContainsOnlyStablePublicFields(){let error=Codec.error(.authenticationCancelled,"Cancelled",session:"sdk",sequence:1,method:"openPrivateKey");XCTAssertEqual(error.count,7);XCTAssertEqual(error[3] as? Int64,10);XCTAssertEqual(error[4] as? Int64,3);XCTAssertEqual(error[5] as? String,"openPrivateKey")}
 func testResourceIdentifiersDoNotAcceptPointersOrPayloads(){for value:Any in [1,Data(repeating:1,count:32),["handle":1]]{XCTAssertThrowsError(try Codec.decode(method:"revealPrivateKey",arguments:[3,"sdk",1,value]))}}
}

// 验证Flutter会话、纹理编号及资源关闭与订阅代次。 / Verify the Flutter session, texture number and resource closure and subscription generation.



@MainActor
final class SessionsTests: XCTestCase {
    private enum ProbeFailure: Error { case install, close }

    func testCaptureTextureIDsFollowDarwinRegistryContracts() {
        // iOS 首个真实注册编号是 0；macOS 仅把 0 作为失败哨兵。 / The first real registration number of iOS is 0; macOS only takes 0 as a failure sentry.
        #if os(iOS)
        XCTAssertTrue(Sessions.isCaptureTextureIDValid(0))
        XCTAssertFalse(Sessions.isCaptureTextureIDValid(-1))
        #else
        XCTAssertFalse(Sessions.isCaptureTextureIDValid(0))
        #endif
        XCTAssertTrue(Sessions.isCaptureTextureIDValid(1))
    }

    func testDiagnosticFilesKeepLegacyAndSeparateNetworkSpaces() {
        let cn = "citizenchain-cn-" + String(repeating:"1",count:64)
        let xa = "citizenchain-xa-" + String(repeating:"2",count:64) + "/" + String(repeating:"a",count:32)
        let xb = "citizenchain-xb-" + String(repeating:"3",count:64) + "/" + String(repeating:"a",count:32)
        XCTAssertNil(Sessions.diagnosticName(""))
        XCTAssertEqual(Sessions.diagnosticName(cn + "/legacy"),"diagnostics.json")
        XCTAssertNotEqual(Sessions.diagnosticName(xa),Sessions.diagnosticName(xb))
        XCTAssertNotEqual(Sessions.diagnosticName(xa),Sessions.diagnosticName(String(xa.dropLast(32)) + String(repeating:"b",count:32)))
    }

    func testProtocolVersionRejectsBoolAndFloatingNumbers() {
        XCTAssertTrue(Sessions.exactProtocolVersion(NSNumber(value: 3)))
        XCTAssertFalse(Sessions.exactProtocolVersion(NSNumber(value: true)))
        XCTAssertFalse(Sessions.exactProtocolVersion(NSNumber(value: 3.0)))
        XCTAssertFalse(Sessions.exactProtocolVersion(NSNumber(value: 2)))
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
