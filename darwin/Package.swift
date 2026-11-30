// swift-tools-version: 5.9
// 声明Apple平台SDK包的目标、依赖及公开库产品。 / Declare the goals, dependencies and public library products of the Apple platform SDK package.

import PackageDescription

let package = Package(
    name: "CitizenSDK",
    platforms: [
        .iOS(.v16),
        .macOS(.v13),
    ],
    products: [
        .library(name: "CitizenSDK", targets: ["CitizenSDK"]),
    ],
    targets: [
        // 标准候选构建器注入此产物；仅以二进制 target 作为产品，可防止 SwiftPM 编译或链接第二份 Core。
        // The canonical candidate builder injects this artifact. Keeping the
        // binary target as the only product prevents SwiftPM from compiling or
        // linking a second copy of Core.
        .binaryTarget(
            name: "CitizenSDK",
            path: "CitizenSDK.xcframework"
        ),
    ]
)
