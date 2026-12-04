// swift-tools-version: 5.9
//
// SPEXT 的 iOS 核心包（M6 工作包 1，说明见 docs/m6.md）：
//   - SpextCore：Rust 核心库（crates/spext-ffi，UniFFI）的 Swift 绑定和一层便利接口
//   - SpextASR：识别引擎 transcribe.cpp 的最小 Swift 接口
//
// 两个 xcframework 都是构建产物，不入库：
//   bash ios/scripts/build-core.sh   # -> Frameworks/SpextCoreFFI.xcframework + Sources/SpextCore/Generated/
//   bash ios/scripts/build-asr.sh    # -> Frameworks/CTranscribe.xcframework
// 只编了其中一个时，包里只出现那一个库（另一个的 target 不声明，免得解析包时报找不到 xcframework）。
import Foundation
import PackageDescription

let root = Context.packageDirectory
func built(_ path: String) -> Bool { FileManager.default.fileExists(atPath: "\(root)/\(path)") }

var products: [Product] = []
var targets: [Target] = []

if built("Frameworks/SpextCoreFFI.xcframework") {
    products.append(.library(name: "SpextCore", targets: ["SpextCore"]))
    targets += [
        .binaryTarget(name: "SpextCoreFFI", path: "Frameworks/SpextCoreFFI.xcframework"),
        .target(name: "SpextCore", dependencies: ["SpextCoreFFI"]),
        .testTarget(name: "SpextCoreTests", dependencies: ["SpextCore"]),
    ]
}

if built("Frameworks/CTranscribe.xcframework") {
    products.append(.library(name: "SpextASR", targets: ["SpextASR"]))
    targets += [
        .binaryTarget(name: "CTranscribe", path: "Frameworks/CTranscribe.xcframework"),
        .target(name: "SpextASR", dependencies: ["CTranscribe"]),
        .testTarget(name: "SpextASRTests", dependencies: ["SpextASR"]),
    ]
}

let package = Package(
    name: "SpextCore",
    platforms: [.iOS(.v17)],
    products: products,
    targets: targets
)
