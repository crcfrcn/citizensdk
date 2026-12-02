// 管理Apple Flutter资源会话、事件订阅和纹理，以及卸载时的关闭协调。 / Manage Apple Flutter resource sessions, event subscriptions and textures, and shutdown coordination when uninstalling.

@_spi(CitizenSDKFlutter) import CitizenSDK
import CoreFoundation
import Foundation
import CoreVideo

#if os(iOS)
import Flutter
#elseif os(macOS)
import FlutterMacOS
#endif

/// 仅登记真实系统资源会话；Dart借用同一Core句柄，普通业务不经过本路由。 / Only register real system resource sessions; Dart borrows the same Core handle, and ordinary services do not go through this route.
@MainActor
internal final class Sessions: NSObject, @preconcurrency FlutterStreamHandler {
    @MainActor fileprivate final class Session {
        nonisolated let sdk: CitizenSdk
        var diagnostics: [[Any]] = []
        var diagnosticFile: URL?
        var diagnosticSignatures: [String: String] = [:]
        var nextEvent: Int64 = 1
        var closing = false
        var outstanding: [UUID: Task<Void, Never>] = [:]
        var privateKeys: [String: CitizenSDKPrivateKey] = [:]
        var captures: [String: CaptureBinding] = [:]
        init(_ sdk: CitizenSdk) { self.sdk = sdk }
    }

    private struct ClosePreparation {
        let session: Session
        let outstanding: [Task<Void, Never>]
    }

    private nonisolated let sessions = Registry()
    private var textures: FlutterTextureRegistry?
    func setTextureRegistry(_ textures: FlutterTextureRegistry) { self.textures = textures }

    // iOS 引擎从 0 分配纹理编号；macOS 注册器则以 0 表示失败。 / The iOS engine assigns the texture number from 0; the macOS registrar uses 0 to indicate failure.
    static func isCaptureTextureIDValid(_ id: Int64) -> Bool {
        #if os(iOS)
        return id >= 0
        #else
        return id != 0
        #endif
    }

    /// 纹理只借SDK持有的CF帧，不创建UIView/NSView或相机预览窗口。 / The texture only borrows the CF frame held by the SDK, and does not create UIView/NSView or camera preview windows.
    fileprivate final class CaptureTexture: NSObject, FlutterTexture, @unchecked Sendable {
        private let gate = NSLock()
        private var capture: CitizenSDKQrCapture?
        func bind(_ value: CitizenSDKQrCapture?) { gate.lock(); capture = value; gate.unlock() }
        func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
            gate.lock(); let value = capture; gate.unlock()
            return value?.copyPixelBuffer().map { Unmanaged.passRetained($0) }
        }
    }
    @MainActor fileprivate final class CaptureBinding {
        let capture: CitizenSDKQrCapture
        let texture: CaptureTexture
        let textureID: Int64
        var released = false
        var preview: CitizenQRPreview?
        init(_ capture: CitizenSDKQrCapture, _ texture: CaptureTexture, _ textureID: Int64) {
            self.capture = capture; self.texture = texture; self.textureID = textureID
            preview = capture.preview
        }
    }
    private var sink: FlutterEventSink?
    private let subscriptionEpoch = SubscriptionEpoch()
    private var detached = false


    override init() {super.init()}

    /// 必须在参数解码之前调用；关闭检查留在宿主，序号判断只调用同一Core。 / It must be called before parameter decoding; turn off the check and stay on the host, and the serial number judgment only calls the same Core.
    func acceptRequestSequence(_ request: Codec.Request) throws {
        guard !detached, !subscriptionEpoch.isInvalidated,
              let id = request.sessionID, let sequence = request.sequence,
              let session = sessions[id] else {
            throw CitizenSDKError(.notFound, "CitizenSDK session was not found")
        }
        guard !session.closing else { throw CitizenSDKError(.invalidState, "CitizenSDK session is closing") }
        try session.sdk.acceptRequestSequence(sequence)
    }

    func dispatch(_ request: Codec.Request, result: @escaping FlutterResult) {
        guard !detached, !subscriptionEpoch.isInvalidated else {
            fail(result, .unavailable, "CitizenSDK Flutter engine is detached", request)
            return
        }
        if case let .open(modules,country,data,root) = request { open(modules,country,data,root,result); return }
        if case let .checkNetwork(country,modules) = request {
            do {let network=try CitizenSdk.prepareNetwork(countryCode:country,modules:modules);success(result,session:"",sequence:0,value:[FlutterStandardTypedData(bytes:network.configurationData)])}
            catch {fail(result,error,request)}
            return
        }
        guard let sessionID = request.sessionID, let session = sessions[sessionID] else {
            fail(result, .notFound, "CitizenSDK session was not found", request)
            return
        }
        guard !session.closing else {
            fail(result, .invalidState, "CitizenSDK session is closing", request)
            return
        }
        route(session, request: request, result: result)
    }

    func closeAll() async {
        // 等待任何操作之前，先为每个会话准备收尾；否则某个慢会话可能阻止后续会话在引擎分离时收到取消信号。
        // Prepare every session before awaiting any operation. Otherwise one
        // slow session could prevent later sessions from even receiving their
        // cancellation signal during engine detach.
        sessions.values.forEach {$0.sdk.detachFfi()}
        let prepared = Array(sessions.values).map(prepareForClose)
        await cancelAndDrain(
            prepared.flatMap(\.outstanding),
            cancel: { $0.cancel() },
            wait: { await $0.value }
        )
        await closeSessions(
            prepared,
            close: { try await self.finishSupervisedClose($0.session) },
            recover: { preparation in
                // 插件分离不得遗弃仍存活的回调或宿主 context。 / Plugin detach must not abandon a live callback/host context.
                // SDK保有未终结资源，完成检查点停止及Core销毁后才归还所有权。 / SDK retains unfinished resources, and the ownership is returned after the checkpoint is stopped and the Core is destroyed.
                let session = preparation.session
                session.sdk.enqueueForSupervisedClose()
                sessions.removeValue(forKey: session.sdk.sessionID)
            }
        )
    }

    /// 永久拒绝此 Flutter 引擎捕获的回调。此方法刻意为 nonisolated，使引擎分离可在 messenger 开始释放之前同步使回调 epoch 失效。
    /// Permanently rejects callbacks captured by this Flutter engine. This is
    /// deliberately nonisolated so engine detach can invalidate callback epochs
    /// synchronously before its messenger starts deallocating.
    nonisolated func invalidateEventEpochForDetach() {
        subscriptionEpoch.invalidate()
        sessions.values.forEach {$0.sdk.detachFfi()}
    }

    /// 在 main actor 上丢弃引擎拥有的 sink。epoch 已同步失效，因此即使 actor 切换尚未完成，已排队原生回调也无法到达该 sink。
    /// Drops the engine-owned sink on the main actor. The epoch has already
    /// been invalidated synchronously, so no queued native callback can reach
    /// the sink while this actor hop is pending.
    func detachEventSink() {
        detached = true
        sink = nil
    }

    func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
        guard !detached, !subscriptionEpoch.isInvalidated else {
            return FlutterError(code: "citizensdk.unavailable",
                                message: "CitizenSDK Flutter engine is detached",
                                details: Codec.error(.unavailable,
                                    "CitizenSDK Flutter engine is detached", session: nil, sequence: nil, method: "open"))
        }
        guard let tuple = arguments as? [Any?], tuple.count == 1,
              Self.exactProtocolVersion(tuple[0]) else {
            return FlutterError(code: "citizensdk.invalidArgument",
                                message: "CitizenSDK event subscription tuple is invalid",
                                details: Codec.error(.invalidArgument,
                                    "CitizenSDK event subscription tuple is invalid", session: nil, sequence: nil, method: "open"))
        }
        guard sink == nil else {
            return FlutterError(code: "citizensdk.busy", message: "CitizenSDK event subscription is already active",
                                details: Codec.error(.busy,
                                    "CitizenSDK event subscription is already active", session: nil, sequence: nil, method: "open"))
        }
        do { _ = try subscriptionEpoch.advance() }
        catch {
            return FlutterError(code: "citizensdk.integrity", message: "CitizenSDK event generation is exhausted",
                                details: Codec.error(.integrity,
                                    "CitizenSDK event generation is exhausted", session: nil, sequence: nil, method: "open"))
        }
        sink = events
        return nil
    }

    func onCancel(withArguments arguments: Any?) -> FlutterError? {
        if detached || subscriptionEpoch.isInvalidated {
            sink = nil
            return nil
        }
        do { _ = try subscriptionEpoch.advance() }
        catch {
            return FlutterError(code: "citizensdk.integrity", message: "CitizenSDK event generation is exhausted",
                                details: Codec.error(.integrity,
                                    "CitizenSDK event generation is exhausted", session: nil, sequence: nil, method: "open"))
        }
        sink = nil
        return nil
    }

    private func open(_ modules: CitizenSDKModules,_ country:String,_ data:Data,_ root:String?, _ result: @escaping FlutterResult) {
        do {
            let needsNetwork=modules.contains(.chain)||modules.contains(.wallet)||modules.contains(.signing)
            let network=needsNetwork ? try CitizenNetwork(countryCode:country,data:data,modules:modules):nil
            if !needsNetwork && (!country.isEmpty || !data.isEmpty) {throw CitizenSDKError(.invalidArgument,"QR-only network input")}
            let sdk = try CitizenSdk.open(modules: modules,network:network,storageRoot:root.map{URL(fileURLWithPath:$0,isDirectory:true)})
            let session = Session(sdk)
            attachDiagnostics(session)
            sessions[sdk.sessionID] = session
            success(result, session: sdk.sessionID, sequence: 0,
                    value: [Codec.lifecycle(sdk.lifecycle), Int64(1), String(try sdk.ffiHandle())])

        } catch {
            fail(result, error, .open(modules: modules,countryCode:country,data:data,storageRoot:root))
        }
    }

    private static let diagnosticMethods: Set<String> = ["open", "start", "stop", "getSyncStatus", "getWalletState", "inspectWallets", "releaseWalletInspection", "cancelOperation"]
    private static let diagnosticPoints: Set<String> = ["NONE", "ADMISSION", "LOCAL_READ", "RESULT_READY", "RESTORE", "BEGIN", "PUBLISH_BEGIN", "PROVIDER_START", "REFRESH", "COMPLETE", "SERVICES", "PUBLISH_COMPLETE"]
    private func validDiagnostic(_ row: [Any]) -> Bool {
        guard row.count == 6, let method = row[0] as? String, Self.diagnosticMethods.contains(method),
              let phase = row[1] as? String, ["ADMISSION", "BEGIN", "DECODE", "COMPLETE"].contains(phase),
              let code = row[2] as? NSNumber, let stage = row[3] as? NSNumber,
              let point = row[4] as? String, Self.diagnosticPoints.contains(point),
              let elapsed = row[5] as? NSNumber else { return false }
        return CFGetTypeID(code) != CFBooleanGetTypeID() && CFGetTypeID(stage) != CFBooleanGetTypeID() &&
            CFGetTypeID(elapsed) != CFBooleanGetTypeID() &&
            code.doubleValue == Double(code.intValue) && (0...22).contains(code.intValue) &&
            stage.doubleValue == Double(stage.intValue) && (0...8).contains(stage.intValue) &&
            elapsed.doubleValue == Double(elapsed.int64Value) && (0...86400000).contains(elapsed.int64Value)
    }
    nonisolated static func diagnosticName(_ scope: String) -> String? {
        guard !scope.isEmpty else {return nil}
        if scope.hasPrefix("citizenchain-cn-") && scope.hasSuffix("/legacy") {return "diagnostics.json"}
        return "diagnostics-" + scope.replacingOccurrences(of:"/",with:"_") + ".json"
    }
    private func attachDiagnostics(_ session: Session) {
        do {
            guard let name = Self.diagnosticName(session.sdk.storageScope),
                  let identity = Bundle.main.bundleIdentifier,
                  identity.range(of: "^[A-Za-z0-9.-]+$", options: .regularExpression) != nil else { return }
            let base = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                appropriateFor: nil, create: true)
            let directory = base.appendingPathComponent(identity).appendingPathComponent("citizensdk")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700])
            guard directory.resolvingSymlinksInPath().standardizedFileURL == directory.standardizedFileURL else { return }
            let file = directory.appendingPathComponent(name)
            guard file.resolvingSymlinksInPath().standardizedFileURL == file.standardizedFileURL else { return }
            session.diagnosticFile = file
            if let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= 65536,
               let data = try? Data(contentsOf: file), let rows = try? JSONSerialization.jsonObject(with: data) as? [[Any]],
               rows.count <= 128, rows.allSatisfy(validDiagnostic) { session.diagnostics = rows }
        } catch { /* 诊断失效不能阻止SDK打开。 / The diagnosis failure cannot prevent the SDK from opening. */ }
    }

    /// 诊断仅使用固定事实，不保存错误message、session或请求内容。 / Diagnosis only uses fixed facts and does not save the wrong message, session or request content.
    private func diagnose(_ session: Session, _ method: String, _ phase: String,
                          _ error: CitizenSDKError? = nil) {
        guard Self.diagnosticMethods.contains(method) else { return }
        let prefix = method == "start" ? "CitizenSDK start panicked at " : "CitizenSDK request panicked at "
        let points = Self.diagnosticPoints.filter { $0 != "NONE" }
        let point = error?.code == .panic ? points.first(where: { error?.message == prefix + $0 }) ?? "NONE" : "NONE"
        let key = method + "/" + phase
        let signature = "\(error?.code.rawValue ?? 0)/\(error?.stage.rawValue ?? 0)/\(point)"
        if error == nil && session.diagnosticSignatures[key] == signature { return }
        session.diagnosticSignatures[key] = signature
        session.diagnostics.append([method, phase, Int(error?.code.rawValue ?? 0),
            Int(error?.stage.rawValue ?? 0), point, 0])
        if session.diagnostics.count > 128 { session.diagnostics.removeFirst() }
        if let file = session.diagnosticFile {
            do {
                guard file.resolvingSymlinksInPath().standardizedFileURL == file.standardizedFileURL else { return }
                let data = try JSONSerialization.data(withJSONObject: session.diagnostics)
                guard data.count <= 65536 else { return }
                try data.write(to: file, options: .atomic)
                try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
                var location = file; var values = URLResourceValues(); values.isExcludedFromBackup = true
                try location.setResourceValues(values)
            } catch { /* 只写固定事实，不转发原始文件或异常。 / Only write fixed facts, do not forward the original file or abnormality. */ }
        }
    }

    private func acceptDiagnostic(_ session:Session,_ row:[Any])throws{
      guard validDiagnostic(row)else{throw CitizenSDKError(.invalidArgument,"Invalid diagnostic row")}
      session.diagnostics.append(row);if session.diagnostics.count>128{session.diagnostics.removeFirst()}
      if let file=session.diagnosticFile{do{guard file.resolvingSymlinksInPath().standardizedFileURL==file.standardizedFileURL else{return};let data=try JSONSerialization.data(withJSONObject:session.diagnostics);guard data.count<=65536 else{return};try data.write(to:file,options:.atomic);try FileManager.default.setAttributes([.posixPermissions:0o600],ofItemAtPath:file.path)}catch{/* 诊断故障不改变原请求结果。 / Diagnosing the fault does not change the result of the original request. */}}
    }
    private func route(_ session:Session,request:Codec.Request,result:@escaping FlutterResult){
      switch request {
       case let .empty(method,_,_):
        if method=="close"{close(session,request,result)}else{success(result,request,[session.diagnostics])}
       case let .account(_,_,_,account):run(session,request,result){[self,session] in
        let resource=try await session.sdk.openPrivateKey(accountID:account)
        guard !session.closing else{try await resource.close();throw CitizenSDKError(.cancelled,"session is closing")}
        let id=UUID().uuidString;session.privateKeys[id]=resource
        Task{@MainActor [weak self,weak session] in do{try await resource.closed}catch{};guard let self,let session else{return};self.emit(session,type:"privateKeyClosed",payload:[id])};return[id]
       }
       case let .resource(method,_,_,id):resource(session,request,result,method:method,id:id)
       case let .walletPrompt(_, _, addAccounts, authorize, cancel):
        do {
            try session.sdk.setWalletPrompt(addAccounts: addAccounts, authorize: authorize, cancel: cancel)
            success(result, request, [])
        } catch { fail(result, error, request) }
       case let .qr(method,_,_,fields):
        if method=="openQrCapture"{openCapture(session,request,result,purpose:CitizenQRScanPurpose(rawValue:UInt8(fields[0] as! Int64))!)}
        else if method=="setQrCaptureTorch"{run(session,request,result){guard let value=session.captures[fields[0] as! String]else{throw CitizenSDKError(.notFound,"capture unavailable")};try await value.capture.setTorch(fields[1] as! Bool);return[]}}
        else{run(session,request,result){[try session.sdk.decodeImage(fields[0] as! Data,purpose:CitizenQRScanPurpose(rawValue:UInt8(fields[1] as! Int64))!).map{$0.document.coreJSON}]}}
       case let .diagnostic(_,row):do{try acceptDiagnostic(session,row);success(result,session:session.sdk.sessionID,sequence:0,value:[])}catch{fail(result,error,request)}
       case .open,.checkNetwork:fail(result,.invalidState,"Invalid resource route",request)
      }
    }

    private func openCapture(_ session: Session, _ request: Codec.Request,
                             _ result: @escaping FlutterResult, purpose: CitizenQRScanPurpose) {
        guard let textures else { fail(result, .unavailable, "texture registry is unavailable", request); return }
        let id = UUID().uuidString
        // 接纳中的请求保有session；长期采集监听只弱引用session/self。 / The request in acceptance retains session; long-term collection and monitoring only weakly refers to session/self.
        run(session, request, result) { [weak self, session] in
            guard let self else { throw CitizenSDKError(.cancelled, "engine is detached") }
            // run已通过接纳检查后才注册；尚未开始便取消的请求不遗留空纹理。 / Run has been registered after passing the acceptance check; requests that have not been canceled before they have started leave blank textures.
            let texture = CaptureTexture()
            let textureID = textures.register(texture)
            guard Self.isCaptureTextureIDValid(textureID) else {
                throw CitizenSDKError(.unavailable, "texture registration failed")
            }
            let listener = CitizenSDKQrCapture.Listener(
                result: { [weak self, weak session] value in
                    Task { @MainActor in
                        guard let self, let session, session.captures[id] != nil else { return }
                        self.emit(session, type: "qrCaptureResult", payload: [id, Int64(value.purpose.rawValue), value.document.coreJSON])
                    }
                }, error: { [weak self, weak session] error in
                    Task { @MainActor in
                        guard let self, let session, session.captures[id] != nil else { return }
                        self.emit(session, type: "qrCaptureError", payload: [id, Int64(error.code.rawValue), Codec.errorName(error.code), Int64(error.stage.rawValue)])
                    }
                }, frame: { [weak self, weak session] preview in
                    Task { @MainActor in
                        guard let self, let session, let binding = session.captures[id], !binding.released else { return }
                        self.textures?.textureFrameAvailable(binding.textureID)
                        if binding.preview != preview {
                            binding.preview = preview
                            self.emit(session, type: "qrCapturePreview", payload: [id, Int64(preview.width), Int64(preview.height), Int64(preview.rotationDegrees)])
                        }
                    }
                }, closed: { [weak self, weak session] in
                    Task { @MainActor in
                        guard let self, let session, session.captures[id] != nil else { return }
                        self.releaseCapture(session, id: id, remove: false)
                        self.emit(session, type: "qrCaptureClosed", payload: [id])
                    }
                }, progress: { [weak self, weak session] progress in
                    Task { @MainActor in
                        guard let self,let session,session.captures[id] != nil else{return}
                        self.emit(session,type:"qrCaptureProgress",payload:[id,Int64(progress)])
                    }
                })
            var owned: CitizenSDKQrCapture?
            do {
                let resource = try await session.sdk.openCapture(purpose: purpose, listener: listener)
                owned = resource
                if session.closing {
                    try await resource.close()
                    throw CitizenSDKError(.cancelled, "session is closing")
                }
                try await resource.pause()
                guard let preview = resource.preview else { try await resource.close(); throw CitizenSDKError(.integrity, "capture has no preview facts") }
                texture.bind(resource)
                session.captures[id] = CaptureBinding(resource, texture, textureID)
                return [id, textureID, Int64(preview.width), Int64(preview.height), Int64(preview.rotationDegrees)]
            } catch {
                if let owned { try? await owned.close() }
                texture.bind(nil)
                textures.unregisterTexture(textureID)
                throw error
            }
        }
    }

    private func releaseCapture(_ session: Session, id: String, remove: Bool = true) {
        guard let binding = session.captures[id] else { return }
        if !binding.released {
            binding.released = true
            binding.texture.bind(nil)
            textures?.unregisterTexture(binding.textureID)
        }
        if remove { session.captures.removeValue(forKey: id) }
    }

    private func resource(_ session: Session, _ request: Codec.Request, _ result: @escaping FlutterResult, method: String, id: String) {
        do {
            switch method {
            case "respondCredential", "cancelCredential":
                throw CitizenSDKError(.invalidState, "No active credential challenge")
            case "revealPrivateKey", "closePrivateKey":
                guard let resource = session.privateKeys[id] else { throw CitizenSDKError(.notFound, "private key is not owned by this session") }
                run(session, request, result) {
                    if method == "closePrivateKey" { try await resource.close(); session.privateKeys.removeValue(forKey: id); return [] }
                    var bytes = try await resource.reveal()
                    defer { bytes.resetBytes(in: 0..<bytes.count) }
                    return [FlutterStandardTypedData(bytes: bytes)]
                }
            case "closeQrCapture", "pauseQrCapture", "resumeQrCapture":
                guard let binding = session.captures[id] else { throw CitizenSDKError(.notFound, "capture is not owned by this session") }
                run(session, request, result) {
                    if method == "closeQrCapture" { try await binding.capture.close(); self.releaseCapture(session, id: id); return [] }
                    if method == "pauseQrCapture" { try await binding.capture.pause() } else { try await binding.capture.resume() }
                    return []
                }
            default: fail(result, .unsupported, "unsupported resource method", request)
            }
        } catch { fail(result, error, request) }
    }

    // Flutter 编码值只在 MainActor 内传递；异步操作不把 Any 结果跨执行器发送。 / Flutter encoded values are only passed within MainActor; asynchronous operations do not send Any results across the actuator.
    private func run(_ session: Session, _ request: Codec.Request,
                     _ result: @escaping FlutterResult,
                     accepted: Bool = false, operation: @escaping @MainActor () async throws -> [Any?]) {
        diagnose(session, request.method, "BEGIN")
        let id = UUID()
        let context = Codec.Request.empty(method: request.method, session: request.sessionID!, sequence: request.sequence!)
        let task = Task { [weak self, weak session] in
            guard let self, let session else { return }
            let outcome: Result<[Any?], Error>
            do {
                if !accepted && (session.closing || Task.isCancelled) { throw CitizenSDKError(.cancelled, "request was cancelled before native admission") }
                outcome = .success(try await operation())
            }
            catch { outcome = .failure(error) }
            // 调用 FlutterResult 前先移除所有权；用户测试代码或 Dart messenger 可能同步重入 `close`。
            // Remove ownership before invoking FlutterResult: user test code or
            // the Dart messenger may synchronously reenter `close`.
            _ = takeOutstanding(id, from: &session.outstanding)
            // 引擎分离会撤销回复通道，但任务仍须结束，让 Core 能够关闭；不得调用过期结果回调。
            // Engine detach revokes the reply channel. The task must still
            // finish so Core can close, but it must not invoke a stale result.
            guard !self.detached, !self.subscriptionEpoch.isInvalidated else { return }
            switch outcome {
            case let .success(value):
                self.diagnose(session, context.method, "COMPLETE")
                self.success(result, context, value)
            case let .failure(error):
                self.diagnose(session, context.method, "COMPLETE", error as? CitizenSDKError ?? CitizenSDKError(.internalFailure, "host failure"))
                self.fail(result, error, context)
            }
        }
        session.outstanding[id] = task
    }

    private func close(_ session: Session, _ request: Codec.Request,
                       _ result: @escaping FlutterResult) {
        guard !session.closing else { fail(result, .busy, "CitizenSDK close is already running", request); return }
        session.closing = true
        Task { [weak self, weak session] in
            guard let self, let session else { return }
            do {
                try await self.supervisedClose(session)
                guard !self.detached, !self.subscriptionEpoch.isInvalidated else { return }
                self.success(result, request, ["disposed"])
            } catch {
                if self.detached || self.subscriptionEpoch.isInvalidated {
                    session.sdk.enqueueForSupervisedClose()
                    self.sessions.removeValue(forKey: session.sdk.sessionID)
                    return
                }
                session.closing = false
                self.fail(result, error, request)
            }
        }
    }

    private func supervisedClose(_ session: Session) async throws {
        let prepared = prepareForClose(session)
        await cancelAndDrain(
            prepared.outstanding,
            cancel: { $0.cancel() },
            wait: { await $0.value }
        )
        try await finishSupervisedClose(session)
    }

    private func prepareForClose(_ session: Session) -> ClosePreparation {
        session.closing = true
        session.sdk.requestResourceClose()
        return ClosePreparation(session: session, outstanding: Array(session.outstanding.values))
    }

    private func finishSupervisedClose(_ session: Session) async throws {
        // SDK缓存事件不能代替Core真实生命周期；关闭读取实际状态， / SDK cache events cannot replace Core real lifecycle; turn off reading the actual state,
        // 运行中的Core先保存检查点，部分销毁继续沿原拥有者完成。 / The running Core saves the checkpoint first, and the partial destruction continues to be completed by the original owner.
        try await session.sdk.supervisedClose()
        for id in Array(session.captures.keys) { releaseCapture(session, id: id) }
        session.privateKeys.removeAll()
        sessions.removeValue(forKey: session.sdk.sessionID)
    }

    private func emit(_ session: Session, type: String, payload: [Any?], expectedGeneration: UInt64? = nil) {
        guard !detached, subscriptionEpoch.accepts(expectedGeneration),
              let sink, session.nextEvent < Int64.max else { return }
        let sequence = session.nextEvent; session.nextEvent += 1
        do {
            sink(try Codec.event(session: session.sdk.sessionID, sequence: sequence, type: type, payload: payload))
        } catch {
            // 编码失败必须沿原通道反馈，不能丢失进度后伪装成正常等待。
            // Surface encoding failure through the existing channel instead of silently losing events.
            sink(FlutterError(code: Codec.errorName(.integrity), message: "Invalid CitizenSDK resource event",
                details: Codec.error(.integrity, "Invalid CitizenSDK resource event",
                    session: session.sdk.sessionID, sequence: nil, method: "openQrCapture")))
        }
    }

    private func success(_ result: @escaping FlutterResult, _ request: Codec.Request,
                         _ value: [Any?]) {
        success(result, session: request.sessionID!, sequence: request.sequence!, value: value)
    }
    private func success(_ result: @escaping FlutterResult, session: String, sequence: Int64, value: [Any?]) {
        result(Codec.response(session: session, sequence: sequence, value: value))
    }

    private func fail(_ result: @escaping FlutterResult, _ error: Error,
                      _ request: Codec.Request) {
        if let contract = error as? Codec.ContractFailure {
            fail(result, contract.code, contract.message, request, session: contract.session,
                 sequence: contract.sequence, stage: contract.stage)
        } else if let sdk = error as? CitizenSDKError {
            fail(result, sdk.code, sdk.message, request, stage: sdk.stage)
        } else if error is CancellationError {
            fail(result, .cancelled, "CitizenSDK operation cancelled", request)
        } else {
            fail(result, .internalFailure, "CitizenSDK host failure", request)
        }
    }
    private func fail(_ result: @escaping FlutterResult, _ code: CitizenSDKErrorCode, _ message: String,
                      _ request: Codec.Request, session: String? = nil, sequence: Int64? = nil,
                      stage: CitizenSDKFailureStage? = nil) {
        result(FlutterError(code: "citizensdk.\(Codec.errorName(code))", message: message,
                            details: Codec.error(code, message,
                                session: session ?? request.sessionID, sequence: sequence ?? request.sequence,
                                method: request.method, stage: stage)))
    }

    internal static func exactProtocolVersion(_ raw: Any?) -> Bool {
        guard let number = raw as? NSNumber,
              CFGetTypeID(number) != CFBooleanGetTypeID(),
              !CFNumberIsFloatType(number) else { return false }
        return number.int64Value == Codec.version
    }
}

/// 在跳到之前，在本地回调时间捕获的线程安全纪元 Flutter主演。 旧的排队事件永远无法针对替换水槽。
/// Thread-safe epoch captured at native callback time, before hopping to the
/// Flutter main actor. Old queued events can never target a replacement sink.
internal final class SubscriptionEpoch: @unchecked Sendable {
    private let lock = NSLock()
    private var value: UInt64
    private var invalidated = false
    init(_ value: UInt64 = 0) { self.value = value }
    func snapshot() -> UInt64 { lock.lock(); defer { lock.unlock() }; return value }
    var isInvalidated: Bool { lock.lock(); defer { lock.unlock() }; return invalidated }
    func advance() throws -> UInt64 {
        lock.lock(); defer { lock.unlock() }
        guard !invalidated else { throw CitizenSDKError(.invalidState, "event generation is invalidated") }
        guard value < UInt64.max else { throw CitizenSDKError(.integrity, "event generation is exhausted") }
        value += 1
        return value
    }
    func invalidate() {
        lock.lock(); defer { lock.unlock() }
        invalidated = true
    }
    func accepts(_ expected: UInt64?) -> Bool {
        lock.lock(); defer { lock.unlock() }
        return !invalidated && (expected == nil || expected == value)
    }
}

/// 恰好启动一次插件分离，并固定同步拆卸顺序。handler 撤销先于 epoch 失效发生，此时引擎 messenger 仍有效；会话关闭另行调度。
/// Starts a plugin detach exactly once and fixes the synchronous teardown
/// order. Handler revocation happens before epoch invalidation, while the
/// engine messenger is still valid. Session closure is scheduled separately.
internal final class DetachCoordinator: @unchecked Sendable {
    private let lock = NSLock()
    private var started = false

    func begin(
        revokeMethodHandler: () -> Void,
        revokeEventHandler: () -> Void,
        invalidateEventEpoch: () -> Void
    ) -> Bool {
        lock.lock()
        guard !started else { lock.unlock(); return false }
        started = true
        lock.unlock()
        revokeMethodHandler()
        revokeEventHandler()
        invalidateEventEpoch()
        return true
    }
}

/// 关闭快照中的全部 Flutter 会话；某个会话失败不能跳过后续会话，失败路径将所有权交由 Core 监督回收。
/// Closes every snapshotted Flutter session. One failing session cannot skip
/// later sessions; the failure path transfers ownership to Core supervision.
@MainActor
internal func closeSessions<Value>(
    _ values: [Value],
    close: @MainActor (Value) async throws -> Void,
    recover: @MainActor (Value) -> Void
) async {
    for value in values {
        do { try await close(value) }
        catch { recover(value) }
    }
}

/// 等待任何一个操作之前，先向全部操作发出取消，避免第一个慢操作让后续会话或钱包 UI 尚未收到取消信号就一直存活。
/// Cancels every operation before awaiting any one of them. This prevents the
/// first slow operation from keeping later sessions or wallet UI alive without
/// having received their cancellation signal.
@MainActor
internal func cancelAndDrain<Value>(
    _ values: [Value],
    cancel: @MainActor (Value) -> Void,
    wait: @MainActor (Value) async -> Void
) async {
    values.forEach(cancel)
    for value in values { await wait(value) }
}

/// 生产流程在调用 FlutterResult 前执行此移除，所以重入 close 绝不会观察或等待正在向它交付的操作。
/// Production uses this removal before invoking FlutterResult, so a reentrant
/// close can never observe or await the operation that is delivering it.
@MainActor
internal func takeOutstanding<Value>(
    _ id: UUID,
    from values: inout [UUID: Value]
) -> Value? {
    values.removeValue(forKey: id)
}

/// 安装 Flutter 事件所有权；若失败，先关闭刚打开的 SDK，再传播原始安装错误。
/// Installs Flutter event ownership or closes the freshly-opened SDK before
/// propagating the original installation error.
@MainActor
internal func finalizeOpen<Value>(
    _ value: Value,
    install: (Value) throws -> Void,
    cleanup: (Value) -> Void
) throws -> Value {
    do { try install(value); return value }
    catch { cleanup(value); throw error }
}

/// 监听器安装失败仍保有真实ABI回调与Host；同步关闭未完成时交后台继续排空。 / Listener-installation failure still retains the actual ABI callback and Host; if synchronous closure cannot finish, continue draining in the background.
@MainActor
internal func closeOrSupervise(
    close: () throws -> Void,
    supervise: () -> Void
) {
    do { try close() }
    catch { supervise() }
}

// 唯一平台session容器；锁只保护容器，绝不持锁调用Core或等待认证。 / The only platform session container; the lock only protects the container, and never holds the lock to call Core or wait for authentication.
private final class Registry:@unchecked Sendable {
 private let lock=NSLock();private var records:[String:Sessions.Session]=[:]
 subscript(id:String)->Sessions.Session?{get{lock.lock();defer{lock.unlock()};return records[id]}set{lock.lock();defer{lock.unlock()};records[id]=newValue}}
 var values:[Sessions.Session]{lock.lock();defer{lock.unlock()};return Array(records.values)}
 @discardableResult func removeValue(forKey id:String)->Sessions.Session?{lock.lock();defer{lock.unlock()};return records.removeValue(forKey:id)}
}
