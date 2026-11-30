// 注册Apple Flutter方法、事件和纹理通道，将资源操作接入同一SDK。 / Register Apple Flutter methods, events and texture channels, and connect resource operations to the same SDK.

#if os(iOS)
@preconcurrency import Flutter
import UIKit
#elseif os(macOS)
import AppKit
@preconcurrency import FlutterMacOS
#endif

import CitizenSDK

/// v3仅注册数据通道与宿主纹理，不提供SDK业务界面。 / V3 only registers data channels and host textures, and does not provide SDK business interface.
@MainActor
public final class CitizenSdkPlugin: NSObject, FlutterPlugin {
    // 主线程资源集中由独立隔离对象持有，销毁时不传递非Sendable通道。 / The main thread resource set is held by an independent isolated object, and non-Sendable channels are not passed when destroyed.
    private let binding = Binding()
    private var sessions: Sessions { binding.sessions }

    /// Flutter's generated iOS/macOS registrants expose a synchronous,
    /// nonisolated function. Engine registration is nevertheless a main-actor
    /// operation because messenger/channel/delegate objects are UI-thread
    /// confined. `assumeIsolated` preserves synchronous completion and traps a
    /// host that violates Flutter's main-thread registration contract; using an
    /// asynchronous Task here would return before handlers were installed.
    public nonisolated static func register(with registrar: FlutterPluginRegistrar) {
        MainActor.assumeIsolated {
            registerOnMainActor(with: registrar)
        }
    }

    private static func registerOnMainActor(with registrar: FlutterPluginRegistrar) {
        #if os(iOS)
        let messenger = registrar.messenger()
        #elseif os(macOS)
        let messenger = registrar.messenger
        #endif
        let instance = CitizenSdkPlugin()
        #if os(iOS)
        instance.sessions.setTextureRegistry(registrar.textures())
        #elseif os(macOS)
        instance.sessions.setTextureRegistry(registrar.textures)
        #endif
        let method = FlutterMethodChannel(name: Codec.methodChannel, binaryMessenger: messenger)
        let events = FlutterEventChannel(name: Codec.eventChannel, binaryMessenger: messenger)
        instance.binding.methodChannel = method
        instance.binding.eventChannel = events
        registrar.addMethodCallDelegate(instance, channel: method)
        events.setStreamHandler(instance.sessions)
        // iOS 只对已发布登记的实例调用 detachFromEngine(for:)。FlutterMacOS 也会保留已发布值直到引擎关闭；当前 macOS 宿主可以调用同一个显式拆卸入口。
        // iOS invokes detachFromEngine(for:) only for published instances.
        // FlutterMacOS also retains the published value until engine shutdown;
        // current macOS hosts may call the same explicit teardown entry point.
        registrar.publish(instance)
    }

    // Flutter同步入口先核验主线程隔离；协议遵循不以preconcurrency遮盖继承协议警告。 / Flutter synchronous entrance first checks the main thread isolation; the protocol follows the inheritance protocol warning that does not cover up with preconcurrency.
    public nonisolated func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
        let reply = Reply(result)
        MainActor.assumeIsolated {
            handleOnMainActor(call, result: { reply.complete($0) })
        }
    }

    private func handleOnMainActor(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
        var envelope: Codec.Request?
        do {
            // 参数失败不能使发送/接收序号失步；外壳接纳归SDK唯一Core实现。 / Parameter failure cannot cause the sending/receiving serial number to be out of step; the shell acceptance belongs to the SDK's unique Core implementation.
            envelope = try Codec.envelope(method: call.method, arguments: call.arguments)
            if let envelope { try sessions.acceptRequestSequence(envelope) }
            sessions.dispatch(try Codec.decode(method: call.method, arguments: call.arguments), result: result)
        } catch let failure as Codec.ContractFailure {
            result(FlutterError(
                code: "citizensdk.\(Codec.errorName(failure.code))",
                message: failure.message,
                details: Codec.error(failure.code, failure.message,
                                                      session: failure.session ?? envelope?.sessionID, sequence: failure.sequence ?? envelope?.sequence,
                                                      method: call.method, stage: failure.stage)
            ))
        } catch let error as CitizenSDKError {
            result(FlutterError(code: "citizensdk.\(Codec.errorName(error.code))",
                                message: "CitizenSDK request admission failed",
                                details: Codec.error(error.code, "CitizenSDK request admission failed",
                                    session: envelope?.sessionID, sequence: envelope?.sequence,
                                    method: call.method, stage: error.stage)))
        } catch {
            result(FlutterError(code: "citizensdk.internal", message: "CitizenSDK Flutter request decoding failed",
                                details: Codec.error(.internalFailure,
                                    "CitizenSDK Flutter request decoding failed", session: nil, sequence: nil,
                                    method: call.method)))
        }
    }

    /// 官方 iOS 引擎分离回调与 Darwin 共用的显式拆卸入口。FlutterMacOS 当前未在 registrar 协议声明此回调，但发布实例后，原生宿主可在关闭前访问同一个幂等入口。
    /// Official iOS engine-detach callback and the shared explicit Darwin
    /// teardown entry point. FlutterMacOS currently does not declare this
    /// callback in its registrar protocol, but publishing the instance gives a
    /// native host access to this same idempotent entry point before shutdown.
    public nonisolated func detachFromEngine(for registrar: FlutterPluginRegistrar) {
        MainActor.assumeIsolated { _ = binding.beginDetach() }
    }

    deinit {
        // 事件代际立即失效；仅发送天然Sendable的MainActor资源所有者，不捕获正在销毁的self。 / The event generation is immediately invalid; only send the owner of the natural Sendable MainActor resource, and do not capture the self that is being destroyed.
        // 真正通道撤销及会话关闭在主线程执行，显式卸载与销毁共用同一幂等边界。 / Actual channel revocation and session closure run on the main thread; explicit unloading and destruction share the same idempotent boundary.
        let owned = binding
        owned.invalidateEventEpochForDetach()
        Task { @MainActor in _ = owned.beginDetach() }
    }
}

// 此对象只能在主线程操作Flutter通道；销毁的异步收尾延长它的生命周期直到撤销完毕。 / This object can only operate the Flutter channel in the main thread; the asynchronous finishing of destruction extends its lifecycle until the undo is completed.
@MainActor
internal final class Binding {
    let sessions = Sessions()
    private let detachCoordinator = DetachCoordinator()
    var methodChannel: FlutterMethodChannel?
    var eventChannel: FlutterEventChannel?

    nonisolated func invalidateEventEpochForDetach() {
        sessions.invalidateEventEpochForDetach()
    }

    @discardableResult
    func beginDetach() -> Bool {
        let method = methodChannel
        let events = eventChannel
        let sdkSessions = sessions
        guard detachCoordinator.begin(
            revokeMethodHandler: { method?.setMethodCallHandler(nil) },
            revokeEventHandler: { events?.setStreamHandler(nil) },
            invalidateEventEpoch: { sdkSessions.invalidateEventEpochForDetach() }
        ) else { return false }

        methodChannel = nil
        eventChannel = nil
        Task { @MainActor in
            sdkSessions.detachEventSink()
            await sdkSessions.closeAll()
        }
        return true
    }
}

// Flutter的Objective-C结果块没有Sendable标注。只在已核验的主线程接纳， / Flutter's Objective-C result block has no Sendable annotation. Only accepted in the verified main thread,
// 唯一可调用入口由MainActor隔离，锁保护一次性取出并在回调前清空所有权。 / The only callable entrance is isolated by MainActor, and the lock protection is removed at one time and the ownership is emptied before the callback.
// unchecked仅用于这个封闭互操作对象，不暴露原始块或允许后台调用。 / Unchecked is only used for this closed interoperability object and does not expose the original block or allow background calls.
internal final class Reply: @unchecked Sendable {
    private let lock = NSLock()
    private var callback: FlutterResult?

    init(_ callback: @escaping FlutterResult) {
        MainActor.assumeIsolated {}
        self.callback = callback
    }

    @MainActor
    func complete(_ value: Any?) {
        lock.lock()
        let owned = callback
        callback = nil
        lock.unlock()
        owned?(value)
    }
}
