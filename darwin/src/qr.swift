// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 投影Core二维码文档、审阅和签名结果，管理公开受控资源。 / Project Core QR code documents, review and signature results, and manage public and controlled resources.

import Foundation
internal import CitizenSDKInternal


private func codecHex(_ value: Data) -> String {
    "0x" + value.map { String(format: "%02x", $0) }.joined()
}
private func codecJSON(_ fields: [String: Any]) throws -> String {
    let data = try JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys])
    guard let json = String(data: data, encoding: .utf8) else { throw CitizenSDKError(.invalidArgument, "Encoding fields are not UTF8") }
    return json
}

/// 只投影规范输入字段；不在Swift实现QR短键、Base64、SCALE或密码学计算。 / Only project the input field of the specification; do not realize QR short key, Base64, SCALE or cryptographic calculation in Swift.
public struct CitizenQRContent: Sendable, CustomStringConvertible {
    internal let inputJSON: String
    internal init(fields: [String: Any]) throws { inputJSON = try codecJSON(fields) }
    public var description: String { "CitizenQRContent" }
    public static func signRequest(action: UInt16, signerAccountID: String?, reviewPayload: Data, expiresAt: UInt64,
                                   requestID: String? = nil, requestIDPrefix: String = "") throws -> Self {
        try Self(fields: ["kind": 1, "request_id": requestID as Any? ?? NSNull(), "request_id_prefix": requestIDPrefix,
            "expires_at": String(expiresAt), "action": action, "signer_account_id": signerAccountID as Any? ?? NSNull(),
            "review_payload": codecHex(reviewPayload)])
    }
    public static func signResponse(requestID: String, expiresAt: UInt64, signerAccountID: String, signature: Data,
                                    currentAccountID: String? = nil, currentAccountSignature: Data? = nil) throws -> Self {
        try Self(fields: ["kind": 2, "request_id": requestID, "expires_at": String(expiresAt),
            "signer_account_id": signerAccountID, "signature": codecHex(signature),
            "current_account_id": currentAccountID as Any? ?? NSNull(),
            "current_account_signature": currentAccountSignature.map(codecHex) as Any? ?? NSNull()])
    }
    public static func userContact(cidNumber: String, accountID: String) throws -> Self {
        try Self(fields: ["kind": 3, "cid_number": cidNumber, "account_id": accountID])
    }
    public static func userTransfer(requestID: String, expiresAt: UInt64, accountID: String,
                                    amount: String, symbol: String, memo: String, bankCIDNumber: String) throws -> Self {
        try Self(fields: ["kind": 4, "request_id": requestID, "expires_at": String(expiresAt),
            "account_id": accountID, "amount": amount, "symbol": symbol, "memo": memo, "bank_cid_number": bankCIDNumber])
    }
}

public enum CitizenQRAuthorizationReason: UInt8, Sendable {
    case valid = 0, invalidTemplate = 1, invalidAccountID = 2, sameAccount = 3
}
public struct CitizenQRAuthorization: Sendable {
    public let reason: CitizenQRAuthorizationReason
    public let genesisHash: String?
    public let cidNumber: String?
    public let currentAccountID: String?
    public let expectedBindingRevision: UInt64?
    public let expiresAt: UInt64?
    public let materializedPayload: Data?
    @_spi(CitizenSDKFlutter) public let coreJSON: String
    internal init(coreJSON: String) throws {
        struct Fields: Decodable {
            let reason: UInt8
            let genesis_hash: String?, cid_number: String?, current_account_id: String?
            let expected_binding_revision: String?, expires_at: String?, materialized_payload: String?
        }
        guard coreJSON.utf8.count <= 6 * 1024 * 1024,
              let reasonValue = try? JSONDecoder().decode(Fields.self, from: Data(coreJSON.utf8)),
              let reason = CitizenQRAuthorizationReason(rawValue: reasonValue.reason) else {
            throw CitizenSDKError(.integrity, "Authorization projection is invalid")
        }
        self.reason = reason; self.coreJSON = coreJSON
        func hex(_ text: String?, count: Int? = nil) throws -> String {
            guard let text, text.hasPrefix("0x"), text.utf8.count % 2 == 0,
                  count.map({ text.utf8.count == 2 + 2 * $0 }) ?? true,
                  text.utf8.dropFirst(2).allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else {
                throw CitizenSDKError(.integrity, "Authorization byte field is invalid")
            }
            return text
        }
        if reason == .valid {
            genesisHash = try hex(reasonValue.genesis_hash, count: 32)
            guard let cid = reasonValue.cid_number, !cid.isEmpty,
                  let revisionText = reasonValue.expected_binding_revision,
                  let revision = UInt64(revisionText), String(revision) == revisionText,
                  let expiryText = reasonValue.expires_at, let expiry = UInt64(expiryText), String(expiry) == expiryText else {
                throw CitizenSDKError(.integrity, "Authorization facts are missing")
            }
            cidNumber = cid; expectedBindingRevision = revision; expiresAt = expiry
            currentAccountID = try reasonValue.current_account_id.map { try hex($0, count: 32) }
            let text = try hex(reasonValue.materialized_payload)
            guard text.count > 2, text.count <= 3842 else { throw CitizenSDKError(.integrity, "Authorization payload length is invalid") }
            let digits = Array(text.dropFirst(2)); var bytes = Data()
            for i in stride(from: 0, to: digits.count, by: 2) {
                guard let byte = UInt8(String(digits[i...i + 1]), radix: 16) else { throw CitizenSDKError(.integrity, "Authorization payload is invalid") }
                bytes.append(byte)
            }
            materializedPayload = bytes
        } else {
            guard reasonValue.genesis_hash == nil, reasonValue.cid_number == nil, reasonValue.current_account_id == nil,
                  reasonValue.expected_binding_revision == nil, reasonValue.expires_at == nil, reasonValue.materialized_payload == nil else {
                throw CitizenSDKError(.integrity, "Rejected authorization contains success facts")
            }
            genesisHash = nil; cidNumber = nil; currentAccountID = nil
            expectedBindingRevision = nil; expiresAt = nil; materializedPayload = nil
        }
    }
}

public struct CitizenSigningPayload: Sendable, CustomStringConvertible {
    internal let kind: UInt32
    internal let fieldsJSON: String
    internal let payloadBytes: Data
    private init(_ kind: UInt32, _ fields: [String: Any], _ bytes: Data = Data()) throws {
        self.kind = kind; fieldsJSON = try codecJSON(fields); payloadBytes = bytes
    }
    public var description: String { "CitizenSigningPayload" }
    public static func message(opTag: UInt8, scalePayload: Data) throws -> Self { try Self(1, ["op_tag": opTag], scalePayload) }
    public static func binaryPrefix(opTag: UInt8) throws -> Self { try Self(2, ["op_tag": opTag]) }
    public static func roleAccess(cidNumber: String, institutionCode: Data, kind: UInt8, signerPublicKey: Data, timestamp: UInt64, nonce: Data) throws -> Self {
        try Self(3, ["cid_number": cidNumber, "institution_code": codecHex(institutionCode), "kind": kind,
            "signer_public_key": codecHex(signerPublicKey), "timestamp": String(timestamp), "nonce": codecHex(nonce)])
    }
    public static func clearingDecrypt(cidNumber: String, signerPublicKey: Data, timestamp: UInt64, nonce: Data) throws -> Self {
        try Self(4, ["cid_number": cidNumber, "signer_public_key": codecHex(signerPublicKey),
            "timestamp": String(timestamp), "nonce": codecHex(nonce)])
    }
    public static func scaleString(_ value: String) throws -> Self { try Self(5, [:], Data(value.utf8)) }
    public static func u64Le(_ value: UInt64) throws -> Self { try Self(6, ["value": String(value)]) }
}

public enum CitizenQRScanPurpose: UInt8, Sendable {
    case coldAccountImport = 1, transferRecipient = 2, contact = 3, externalSignature = 4
    case signingRequest = 5, generalScan = 7, accountTarget = 8
}

public struct CitizenQRScanResult: Sendable, Equatable {
    public let purpose: CitizenQRScanPurpose
    public let document: CitizenQRDocument
    internal init(document: CitizenQRDocument, purpose: CitizenQRScanPurpose) throws {
        guard document.scanPurposeMask & (1 << (purpose.rawValue - 1)) != 0 else {
            throw CitizenSDKError(.invalidArgument, "QR code does not match scan purpose")
        }
        self.document = document; self.purpose = purpose
    }
}

/// 每个播放器或扫码窗口持有自己的UR会话；所有参数及恢复算法来自公共Rust核心。 / Each player or scanning window has its own UR session; all parameters and recovery algorithms come from the public Rust core.
public final class CitizenQRTransport: @unchecked Sendable {
    public struct Profile:Decodable,Sendable {
        public let fragmentBytes:Int,intervalMs:Int,foreground:String,background:String,quietZone:Int,maxVersion:Int
        enum CodingKeys:String,CodingKey{case fragmentBytes="fragment_bytes",intervalMs="interval_ms",foreground,background,quietZone="quiet_zone",maxVersion="max_version"}
    }
    public struct Frame:Sendable {public let text:String;public let progress:Int;public let animated:Bool;public let complete:Bool}
    public let profile:Profile
    private var handle:UInt32=0
    private let lock=NSLock()
    private let released:@Sendable(CitizenQRTransport)->Void
    internal init(text:String?=nil,released:@escaping @Sendable(CitizenQRTransport)->Void={_ in}) throws {
        self.released=released
        profile=try JSONDecoder().decode(Profile.self,from:Self.packet(0,raw:"").dropFirst(2))
        let input=Data((text ?? "").utf8)
        handle=input.withUnsafeBytes{citizensdk_qr_transport_open(text == nil ? 2:1,$0.bindMemory(to:UInt8.self).baseAddress,$0.count)}
        guard handle != 0 else {throw CitizenSDKError(.invalidArgument,"QR transport creation failed")}
    }
    private static func packet(_ handle:UInt32,raw:String) throws -> Data {
        let input=Data(raw.utf8)
        func call(_ output:inout Data)->Int {input.withUnsafeBytes{source in output.withUnsafeMutableBytes{target in
            citizensdk_qr_transport_step(handle,source.bindMemory(to:UInt8.self).baseAddress,source.count,target.bindMemory(to:UInt8.self).baseAddress,target.count)
        }}}
        var output=Data(count:2048),count=call(&output)
        if count < -1 {
            guard -count<=2*1024*1024+2048 else {throw CitizenSDKError(.invalidArgument,"QR message exceeds bound")}
            output=Data(count:-count);count=call(&output)
        }
        guard count>=2,count<=output.count else {throw CitizenSDKError(.integrity,"QR transport packet is invalid")}
        output=output.prefix(count)
        guard output[0] != 255 else {throw CitizenSDKError(.decode,String(decoding:output.dropFirst(2),as:UTF8.self))}
        return output
    }
    public func next(_ raw:String="") throws -> Frame {
        try lock.withLock {
            guard handle != 0 else {throw CitizenSDKError(.cancelled,"QR transport is closed")}
            let packet=try Self.packet(handle,raw:raw),status=packet[0]
            return Frame(text:String(decoding:packet.dropFirst(2),as:UTF8.self),progress:Int(packet[1]),animated:status==1 && packet[1] != 0,complete:status==2)
        }
    }
    public func close(){
        let current=lock.withLock{let value=handle;handle=0;return value}
        if current != 0 {citizensdk_qr_transport_close(current);released(self)}
    }
    deinit{close()}
}

/// 安全签名只交付完整响应文档；显示方通过qrEncoder创建独立播放会话。 / The security signature only delivers the complete response document; the display party creates an independent playback session through qrEncoder.
public struct CitizenQRSigned: Sendable, Equatable {
    public let document: CitizenQRDocument
}

/// 字段只来自 Rust 展开结果，不解析 QR_V1 短键，也不在平台复算签名载荷。 / The field only comes from the Rust expansion result, does not parse the QR_V1 short key, and does not reproduce the signature load on the platform.
public struct CitizenQRDocument: Sendable, Equatable {
    public enum Content: Sendable, Equatable {
        case signRequest(requestID: String, expiresAt: UInt64, action: UInt16,
                         signerAccountID: String?, reviewPayload: String)
        case signResponse(requestID: String, expiresAt: UInt64, signerAccountID: String, signature: String)
        case accountID(String)
        case userContact(cidNumber: String, accountID: String)
        case userTransfer(requestID: String, expiresAt: UInt64, accountID: String,
                          amount: String, symbol: String, memo: String, bankCIDNumber: String)
    }
    public let kind: UInt32
    public let canonicalText: String
    public let content: Content
    public let algorithmHint: UInt8?
    public let currentAccountID: String?
    public let currentAccountSignature: String?
    /// 仅签名成功结果携带原规范请求；普通解析结果不伪造关联信息。 / Only the signature success result carries the original specification request; the ordinary analysis result does not forge the related information.
    public let signRequest: String?
    internal let scanPurposeMask: UInt8
    @_spi(CitizenSDKFlutter) public let coreJSON: String

    internal init(coreJSON: String) throws {
        let value = try QrProjection.decode(coreJSON)
        self.coreJSON = coreJSON; kind = value.kind;
        if value.kind == 1 {
            guard let hint=value.algorithm_hint,hint<=2 else {throw CitizenSDKError(.integrity,"Core algorithm hint is missing or invalid")}
            algorithmHint=hint
        } else {algorithmHint=nil}; canonicalText = value.canonical_text
        signRequest = value.sign_request
        guard (value.current_account_id == nil) == (value.current_account_signature == nil) else {
            throw CitizenSDKError(.integrity, "Current account proof is incomplete")
        }
        currentAccountID = try value.current_account_id.map { try value.hex($0, count: 32) }
        currentAccountSignature = try value.current_account_signature.map { try value.hex($0, count: 64) }
        guard value.scan_purpose_mask != 0 else { throw CitizenSDKError(.integrity, "Core QR scan purpose mask is empty") }
        scanPurposeMask = value.scan_purpose_mask
        if let expiration = value.expires_at {
            guard expiration > 0, expiration <= UInt64(Int64.max) else {
                throw CitizenSDKError(.integrity, "Core QR 时间不在统一正 i64 域内")
            }
        }
        switch kind {
        case 1:
            content = .signRequest(requestID: try value.required(value.request_id),
                expiresAt: try value.required(value.expires_at), action: try value.required(value.action),
                signerAccountID: try value.signer_account_id.map { try value.hex($0, count: 32) },
                reviewPayload: try value.hex(value.review_payload))
        case 2:
            content = .signResponse(requestID: try value.required(value.request_id),
                expiresAt: try value.required(value.expires_at),
                signerAccountID: try value.hex(value.signer_account_id, count: 32),
                signature: try value.signatureHex(value.signature))
        case 5: content = .accountID(try value.hex(value.account_id, count: 32))
        case 3: content = .userContact(cidNumber: try value.required(value.cid_number), accountID: try value.hex(value.account_id, count: 32))
        case 4: content = .userTransfer(requestID: try value.required(value.request_id), expiresAt: try value.required(value.expires_at),
            accountID: try value.hex(value.account_id, count: 32), amount: try value.required(value.amount),
            symbol: try value.required(value.symbol), memo: try value.required(value.memo), bankCIDNumber: try value.required(value.bank_cid_number))
        default: throw CitizenSDKError(.integrity, "Core QR kind is invalid")
        }
    }
}

/// 此模型只解码 Core 的可信输出结构，不是第二个二维码协议解析器。 / This model only decodes the trusted output structure of Core, not the second QR code protocol parser.
internal struct QrProjection: Decodable {
    let kind: UInt32
    let canonical_text: String
    let scan_purpose_mask: UInt8
    let cid_number: String?
    let amount: String?
    let symbol: String?
    let memo: String?
    let bank_cid_number: String?
    let request_id: String?
    let expires_at: UInt64?
    let action: UInt16?
    let algorithm_hint: UInt8?
    let signer_account_id: String?
    let current_account_id: String?
    let current_account_signature: String?
    let review_payload: String?
    let signature: String?
    let account_id: String?
    let sign_request: String?
    let pallet_name: String?
    let call_name: String?
    let call_arguments: String?
    let genesis_hash: String?
    let spec_version: UInt32?
    let transaction_version: UInt32?
    let era: String?
    let nonce: String?
    let tip: String?
    let block_hash: String?

    static func decode(_ json: String) throws -> Self {
        let data = Data(json.utf8)
        guard !data.isEmpty, data.count <= 6 * 1024 * 1024 else { throw CitizenSDKError(.integrity, "Core QR JSON length is invalid") }
        do {
            let value = try JSONDecoder().decode(Self.self, from: data)
            guard !value.canonical_text.isEmpty, value.canonical_text.utf8.count <= 2 * 1024 * 1024 else {
                throw CitizenSDKError(.integrity, "Core QR canonical text is invalid")
            }
            return value
        } catch { throw CitizenSDKError(.integrity, "Core QR JSON is invalid") }
    }

    func required<T>(_ value: T?) throws -> T {
        guard let value else { throw CitizenSDKError(.integrity, "Core QR field is missing") }
        return value
    }

    func signatureHex(_ value: String?) throws -> String {
        let text = try hex(value)
        guard text.utf8.count == 130 || text.utf8.count == 10524 else { throw CitizenSDKError(.integrity, "invalid signature envelope") }
        return text
    }
    func hex(_ value: String?, count: Int? = nil) throws -> String {
        let value = try required(value)
        let bytes = Array(value.utf8)
        guard bytes.count >= 2, bytes[0] == 48, bytes[1] == 120, bytes.count % 2 == 0,
              count.map({ bytes.count == 2 + $0 * 2 }) ?? true,
              bytes.dropFirst(2).allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else {
            throw CitizenSDKError(.integrity, "Core QR byte field is invalid")
        }
        return value
    }

}

/// 同实例的不可变审阅事实；不生成标题、确认文字或显示排版。 / Immurable review facts of the same instance; do not generate titles, confirm text or display typesetting.
public final class CitizenQRReview: @unchecked Sendable {
    public let document: CitizenQRDocument
    public let requestID: String
    public let signerAccountID: String
    public let expiresAt: UInt64
    public let palletName: String
    public let callName: String
    public let callArguments: String
    @_spi(CitizenSDKFlutter) public var coreJSON: String { document.coreJSON }
    private let lock = NSLock()
    private let owner: Core
    private var result: UInt64
    private var released: ((CitizenQRReview) -> Void)?
    internal init(owner: Core, result: UInt64, json: String) throws {
        let projection = try QrProjection.decode(json)
        guard projection.kind == 1 else { throw CitizenSDKError(.integrity, "QR review is not a request") }
        document = try CitizenQRDocument(coreJSON: json)
        requestID = try projection.required(projection.request_id)
        signerAccountID = try projection.hex(projection.signer_account_id, count: 32)
        expiresAt = try projection.required(projection.expires_at)
        palletName = try projection.required(projection.pallet_name)
        callName = try projection.required(projection.call_name)
        callArguments = try projection.required(projection.call_arguments)
        _ = try projection.hex(projection.genesis_hash, count: 32)
        _ = try projection.hex(projection.block_hash, count: 32)
        _ = try projection.required(projection.spec_version)
        _ = try projection.required(projection.transaction_version)
        _ = try projection.required(projection.era)
        _ = try projection.required(projection.nonce)
        _ = try projection.required(projection.tip)
        self.owner = owner
        self.result = result
    }
    internal func withResult<T>(owner: Core, _ body: (UInt64) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        guard self.owner === owner, result != 0 else { throw CitizenSDKError(.invalidState, "QR review is released or belongs to another SDK") }
        return try body(result)
    }
    internal func onRelease(_ handler: @escaping (CitizenQRReview) -> Void) {
        lock.lock(); defer { lock.unlock() }
        released = handler
    }
    public func release() throws {
        lock.lock()
        if result != 0 {
            do { try Checks.requireOK(citizensdk_result_release(result), "QR review release failed") }
            catch { lock.unlock(); throw error }
            result = 0
        }
        let handler = released; released = nil; lock.unlock()
        handler?(self)
    }
    deinit { try? release() }
}

public struct CitizenQRImage: Sendable, Equatable {
    public let width: UInt32
    public let height: UInt32
    public let luminance: Data
}

// 以串行相机采集提供二维码捕获和不可变预览帧，管理停止与撤销。 / Provide QR code capture and unchangeable preview frames with serial camera capture, and manage stop and undo.

@preconcurrency import AVFoundation
import CoreVideo

public struct CitizenQRPreview: Sendable, Equatable {
    public let width: UInt32
    public let height: UInt32
    public let rotationDegrees: UInt32
}

/// 无窗口采集资源。相机、借用帧和停止都在同一串行队列；UI只接纹理及公开事实。 / No window to collect resources. Camera, borrowed frame and stop are all in the same serial queue; UI only connects textures and public facts.
public final class CitizenSDKQrCapture: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    public struct Listener: Sendable {
        public let result: @Sendable (CitizenQRScanResult) -> Void
        public let error: @Sendable (CitizenSDKError) -> Void
        public let frame: @Sendable (CitizenQRPreview) -> Void
        public let closed: @Sendable () -> Void
        public let progress: @Sendable (Int) -> Void
        public init(result: @escaping @Sendable (CitizenQRScanResult) -> Void,
                    error: @escaping @Sendable (CitizenSDKError) -> Void,
                    frame: @escaping @Sendable (CitizenQRPreview) -> Void,
                    closed: @escaping @Sendable () -> Void,
                    progress: @escaping @Sendable (Int) -> Void = {_ in}) {
            self.result = result; self.error = error; self.frame = frame; self.closed = closed; self.progress = progress
        }
    }
    public let purpose: CitizenQRScanPurpose
    private let core: Core
    private let listener: Listener
    private let ended: @Sendable (CitizenSDKQrCapture) -> Void
    private let queue = DispatchQueue(label: "org.citizen.sdk.qr-camera")
    private let gate = NSLock()
    private let session = AVCaptureSession()
    private let output = AVCaptureVideoDataOutput()
    private let ready = CitizenSDKOperation<Void>(cancel: { false })
    private let drained = CitizenSDKOperation<Void>(cancel: { false })
    private var revoked = false
    private var paused = false
    private var started = false
    private var generation: UInt64 = 0
    private var lastFrame: UInt64 = 0
    private var transport:CitizenQRTransport?
    private var device: AVCaptureDevice?
    private var notifications: [NSObjectProtocol] = []
    private var pixel: CVPixelBuffer?
    private var previewValue: CitizenQRPreview?

    internal init(core: Core, purpose: CitizenQRScanPurpose, listener: Listener,
                  ended: @escaping @Sendable (CitizenSDKQrCapture) -> Void) {
        self.core = core; self.purpose = purpose; self.listener = listener; self.ended = ended
        super.init()
    }

    public var preview: CitizenQRPreview? {
        gate.lock(); defer { gate.unlock() }
        return previewValue
    }

    /// 返回CF拥有的不可变帧引用；宿主纹理系统保留它直到渲染结束，不借用相机裸指针。 / Return the immutable frame reference owned by CF; the host texture system keeps it until the end of rendering without borrowing the camera's bare pointer.
    public func copyPixelBuffer() -> CVPixelBuffer? {
        gate.lock(); defer { gate.unlock() }
        return revoked ? nil : pixel
    }

    internal func start() async throws {
        startPermission()
        try await ready.value()
    }

    private func startPermission() {
        guard isActive else { return }
        guard let usage = Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") as? String,
              !usage.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            fail(CitizenSDKError(.permissionDenied, "camera usage declaration is missing")); return
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: queue.async { [self] in configure() }
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                guard let self, self.isActive else { return }
                if granted { self.queue.async { [self] in self.configure() } }
                else { self.fail(CitizenSDKError(.permissionDenied, "camera permission was denied")) }
            }
        case .denied, .restricted: fail(CitizenSDKError(.permissionDenied, "camera permission is unavailable"))
        @unknown default: fail(CitizenSDKError(.unavailable, "camera authorization state is unavailable"))
        }
    }

    public func pause() async throws {
        try await control { [self] in
            gate.lock(); paused = true; generation &+= 1; gate.unlock()
            if session.isRunning { session.stopRunning() }
        }
    }
    public func resume() async throws {
        try await control { [self] in
            gate.lock(); paused = false; generation &+= 1; gate.unlock()
            if started && !session.isRunning { session.startRunning() }
        }
    }
    public func setTorch(_ enabled: Bool) async throws {
        try await control { [self] in
            guard let device, device.hasTorch, device.isTorchAvailable else { throw CitizenSDKError(.unavailable, "camera torch is unavailable") }
            try device.lockForConfiguration(); defer { device.unlockForConfiguration() }
            if enabled { try device.setTorchModeOn(level: 1) } else { device.torchMode = .off }
        }
    }

    public func close() async throws {
        requestClose()
        try await drained.value()
    }
    internal func requestClose() {
        gate.lock()
        let first = !revoked
        revoked = true; paused = true; generation &+= 1; pixel = nil
        gate.unlock()
        guard first else { return }
        ready.complete(.failure(CitizenSDKError(.cancelled, "camera capture is closed")))
        queue.async { [self] in
            stopDevice()
            // 同队列之前的帧/ZXing借用已结束；晚到权限回调只能看到revoked。 / The frame/ZXing borrowing before the same queue has ended; only revoked can be seen when the permission callback is late.
            transport?.close();transport=nil
            drained.complete(.success(()))
            ended(self)
            listener.closed()
        }
    }

    private var isActive: Bool { gate.lock(); defer { gate.unlock() }; return !revoked }
    private func control(_ action: @escaping @Sendable () throws -> Void) async throws {
        let result = CitizenSDKOperation<Void>(cancel: { false })
        queue.async { [self] in
            guard isActive else { result.complete(.failure(CitizenSDKError(.cancelled, "camera capture is closed"))); return }
            result.complete(Result { try action() })
        }
        try await result.value()
    }

    private func configure() {
        guard isActive, !started else { return }
        guard let device = AVCaptureDevice.default(for: .video) else { fail(CitizenSDKError(.unavailable, "camera is unavailable")); return }
        do {
            let input = try AVCaptureDeviceInput(device: device)
            session.beginConfiguration()
            guard session.canAddInput(input), session.canAddOutput(output), session.canSetSessionPreset(.hd1280x720) else {
                session.commitConfiguration(); fail(CitizenSDKError(.unavailable, "camera configuration is unavailable")); return
            }
            session.sessionPreset = .hd1280x720
            session.addInput(input)
            output.alwaysDiscardsLateVideoFrames = true
            // Flutter平台纹理接BGRA；码识别仍只把有界亮度副本交给同一ZXing。 / Flutter platform texture connection BGRA; code recognition still only gives the bounded brightness copy to the same ZXing.
            output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
            output.setSampleBufferDelegate(self, queue: queue)
            session.addOutput(output)
            #if os(iOS)
            if let connection = output.connection(with: .video), connection.isVideoOrientationSupported { connection.videoOrientation = .portrait }
            #endif
            session.commitConfiguration()
            self.device = device
            let center = NotificationCenter.default
            for name in [AVCaptureSession.runtimeErrorNotification, AVCaptureSession.wasInterruptedNotification] {
                notifications.append(center.addObserver(forName: name, object: session, queue: nil) { [weak self] _ in
                    self?.fail(CitizenSDKError(.unavailable, "camera capture was interrupted"))
                })
            }
            notifications.append(center.addObserver(forName: AVCaptureDevice.wasDisconnectedNotification, object: device, queue: nil) { [weak self] _ in
                self?.fail(CitizenSDKError(.unavailable, "camera was disconnected"))
            })
            guard isActive else { stopDevice(); return }
            session.startRunning(); started = true
            if !session.isRunning { fail(CitizenSDKError(.unavailable, "camera could not start")) }
        } catch { fail(CitizenSDKError(.unavailable, "camera input could not be configured")) }
    }

    private func stopDevice() {
        notifications.forEach(NotificationCenter.default.removeObserver); notifications.removeAll()
        output.setSampleBufferDelegate(nil, queue: nil)
        if session.isRunning { session.stopRunning() }
        session.beginConfiguration()
        session.inputs.forEach(session.removeInput); session.outputs.forEach(session.removeOutput)
        session.commitConfiguration()
        device = nil; started = false
    }
    private func fail(_ error: CitizenSDKError) {
        guard isActive else { return }
        ready.complete(.failure(error)); listener.error(error); requestClose()
    }

    public func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard isActive, let frame = CMSampleBufferGetImageBuffer(sampleBuffer),
              CVPixelBufferGetPixelFormatType(frame) == kCVPixelFormatType_32BGRA else { return }
        let width = CVPixelBufferGetWidth(frame), height = CVPixelBufferGetHeight(frame), stride = CVPixelBufferGetBytesPerRow(frame)
        guard width > 0, height > 0, width <= 4096, height <= 4096, stride >= width * 4 else { return }
        let preview = CitizenQRPreview(width: UInt32(width), height: UInt32(height), rotationDegrees: 0)
        gate.lock()
        let accepting = !revoked
        if accepting { pixel = frame; previewValue = preview }
        let snapshot = generation; let decoding = accepting && !paused
        gate.unlock()
        guard accepting else { return }
        listener.frame(preview); ready.complete(.success(()))
        let now = DispatchTime.now().uptimeNanoseconds
        guard decoding, now >= lastFrame, now - lastFrame >= 100_000_000 else { return }
        lastFrame = now
        CVPixelBufferLockBaseAddress(frame, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(frame, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(frame)?.assumingMemoryBound(to: UInt8.self) else { return }
        var luminance = Data(count: width * height)
        defer { luminance.resetBytes(in: 0..<luminance.count) }
        luminance.withUnsafeMutableBytes { pixels in
            let destination = pixels.bindMemory(to: UInt8.self)
            for y in 0..<height { for x in 0..<width {
                let source = base.advanced(by: y * stride + x * 4)
                destination[y * width + x] = UInt8((Int(source[2]) * 77 + Int(source[1]) * 150 + Int(source[0]) * 29) >> 8)
            } }
        }
        do {
            if transport == nil {transport=try CitizenQRTransport()}
            guard let document = try core.qrDecodeLuminanceAll(luminance, width: UInt32(width), height: UInt32(height), rowStride: UInt32(width), firstOnly: true, transport:transport, progress:listener.progress).first else { throw CitizenSDKError(.notFound,"image contains no QR code") }
            let result = try CitizenQRScanResult(document: document, purpose: purpose)
            transport?.close();transport=nil
            gate.lock(); let current = !revoked && !paused && generation == snapshot; gate.unlock()
            if current { listener.result(result) }
        } catch let error as CitizenSDKError {
            gate.lock(); let current = !revoked && !paused && generation == snapshot; gate.unlock()
            // 帧错误与结果使用同一采集代次；暂停、恢复或关闭后的旧帧不得上报。 / Frame errors and results use the same collection times; old frames after suspension, resumption or closure shall not be escalated.
            if error.code != .notFound && error.code != .busy && current { listener.error(error) }
        } catch {
            gate.lock(); let current = !revoked && !paused && generation == snapshot; gate.unlock()
            if current { listener.error(CitizenSDKError(.decode, "QR frame could not be decoded")) }
        }
    }
}
