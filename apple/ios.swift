// 接入 iOS 的屏幕状态、文件保护、相机方向及 Flutter FFI。
import Foundation
import UIKit
@preconcurrency import AVFoundation

internal enum ApplePlatform {
    @MainActor
    static var allowsScreenDelivery: Bool {
        UIApplication.shared.applicationState == .active && screenAvailable
    }

    @MainActor
    static var canWaitForScreenDelivery: Bool {
        UIApplication.shared.applicationState == .inactive && screenAvailable
    }

    @MainActor
    private static var screenAvailable: Bool {
        UIApplication.shared.isProtectedDataAvailable && !UIScreen.main.isCaptured
    }

    @MainActor
    static var screenChanges: [(Notification.Name, ScreenSecurity.Change)] {
        [
            (UIApplication.willResignActiveNotification, .inactive),
            (UIApplication.didBecomeActiveNotification, .active),
            (UIScene.didActivateNotification, .active),
            (UIApplication.didEnterBackgroundNotification, .background),
            (UIApplication.protectedDataWillBecomeUnavailableNotification, .background),
            (UIScreen.capturedDidChangeNotification, .capture),
        ]
    }

    #if targetEnvironment(simulator)
    static let supportsSecureEnclave = false
    #else
    static let supportsSecureEnclave = true
    #endif

    static func protectStore(at url: URL, secure: Bool) throws {
        let protection: FileProtectionType = secure ? .complete : .completeUntilFirstUserAuthentication
        try FileManager.default.setAttributes([.protectionKey: protection], ofItemAtPath: url.path)
    }

    static func orientCapture(_ output: AVCaptureVideoDataOutput) {
        if let connection = output.connection(with: .video), connection.isVideoOrientationSupported {
            connection.videoOrientation = .portrait
        }
    }
}

// 公开同步纯值入口，与Android同名同参；只转调Core，不复制CC58或SCALE算法。
// 账户指针为32字节；输出沿Core空缓冲查询合同，不含终止NUL。
@_cdecl("citizensdk_cc58_encode_flat")
public func citizenCc58EncodeFlat(
    _ country: UnsafePointer<UInt8>?, _ countrySize: UInt64,
    _ config: UnsafePointer<UInt8>?, _ configSize: UInt64,
    _ account: UnsafePointer<UInt8>?, _ output: UnsafeMutablePointer<UInt8>?,
    _ capacity: UInt64, _ required: UnsafeMutablePointer<UInt64>?
) -> Int32 {
    citizensdk_cc58_encode(citizensdk_bytes_view_t(data: country, len: countrySize),
        citizensdk_bytes_view_t(data: config, len: configSize),
        account.map { UnsafeRawPointer($0).assumingMemoryBound(to: citizensdk_account_id_t.self) },
        output, capacity, required)
}

@_cdecl("citizensdk_cc58_decode_flat")
public func citizenCc58DecodeFlat(
    _ country: UnsafePointer<UInt8>?, _ countrySize: UInt64,
    _ config: UnsafePointer<UInt8>?, _ configSize: UInt64,
    _ address: UnsafePointer<UInt8>?, _ addressSize: UInt64,
    _ account: UnsafeMutablePointer<UInt8>?
) -> Int32 {
    citizensdk_cc58_decode(citizensdk_bytes_view_t(data: country, len: countrySize),
        citizensdk_bytes_view_t(data: config, len: configSize),
        citizensdk_bytes_view_t(data: address, len: addressSize),
        account.map { UnsafeMutableRawPointer($0).assumingMemoryBound(to: citizensdk_account_id_t.self) })
}

@_cdecl("citizensdk_chain_codec_flat")
public func citizenChainCodecFlat(
    _ metadata: UnsafePointer<UInt8>?, _ metadataSize: UInt64,
    _ request: UnsafePointer<UInt8>?, _ requestSize: UInt64,
    _ output: UnsafeMutablePointer<UInt8>?, _ capacity: UInt64,
    _ required: UnsafeMutablePointer<UInt64>?
) -> Int32 {
    citizensdk_chain_codec(citizensdk_bytes_view_t(data: metadata, len: metadataSize),
        citizensdk_bytes_view_t(data: request, len: requestSize), output, capacity, required)
}

@_cdecl("citizensdk_decode_system_events_flat")
public func citizenDecodeSystemEventsFlat(
    _ metadata: UnsafePointer<UInt8>?, _ metadataSize: UInt64,
    _ events: UnsafePointer<UInt8>?, _ eventsSize: UInt64,
    _ output: UnsafeMutablePointer<UInt8>?, _ capacity: UInt64,
    _ required: UnsafeMutablePointer<UInt64>?
) -> Int32 {
    citizensdk_decode_system_events(citizensdk_bytes_view_t(data: metadata, len: metadataSize),
        citizensdk_bytes_view_t(data: events, len: eventsSize), output, capacity, required)
}
