// 接入 macOS 的应用前后台状态与 Secure Enclave 平台能力。
import Foundation
import AppKit

internal enum ApplePlatform {
    @MainActor
    static var allowsScreenDelivery: Bool { NSApplication.shared.isActive }

    @MainActor
    static var screenChanges: [(Notification.Name, ScreenSecurity.Change)] {
        [(NSApplication.didResignActiveNotification, .inactive)]
    }

    #if arch(x86_64)
    static let supportsSecureEnclave = false
    #else
    static let supportsSecureEnclave = true
    #endif
}
