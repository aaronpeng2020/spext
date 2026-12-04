#!/usr/bin/env bash
# 真机切片能不能编进一个应用、链接通过：临时生成一个最小的工程（主应用 + 键盘扩展，都链接 SpextCore 和 SpextASR），
# 按真机（generic/platform=iOS，Release）编一次，不签名（CODE_SIGNING_ALLOWED=NO），不安装。然后报各部分的体积。
# 工程用 XcodeGen 生成在临时目录里，不入库（以后正式的 iOS 工程是别的工作包的事）。
#
# 用法：bash ios/scripts/link-check.sh
# 前置：先跑 build-core.sh 和 build-asr.sh（都要有 ios-arm64 切片）；brew install xcodegen
# 环境变量：SPEXT_IOS_CACHE（DerivedData 放哪，默认 ~/.cache/spext-ios）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PKG="$ROOT/ios/SpextCore"
CACHE="${SPEXT_IOS_CACHE:-$HOME/.cache/spext-ios}"
DERIVED="$CACHE/DerivedData-linkcheck"
command -v xcodegen >/dev/null || { echo "需要 XcodeGen：brew install xcodegen" >&2; exit 1; }
for x in SpextCoreFFI CTranscribe; do
    [ -d "$PKG/Frameworks/$x.xcframework/ios-arm64" ] || { echo "缺 $x.xcframework 的真机切片" >&2; exit 1; }
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/App" "$work/Keyboard"

cat > "$work/App/App.swift" <<'EOF'
import SpextASR
import SpextCore
import SwiftUI

@main
struct LinkCheckApp: App {
    var body: some Scene {
        WindowGroup {
            Text(applyRules(text: "嗯那个 SPEXT \(spextCoreVersion())", removeFillers: true))
                .task {
                    // 只为了让识别引擎的符号被链接进来
                    _ = try? ASRModel(path: "/nonexistent.gguf")
                }
        }
    }
}
EOF

cat > "$work/Keyboard/KeyboardViewController.swift" <<'EOF'
import SpextASR
import SpextCore
import UIKit

final class KeyboardViewController: UIInputViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let label = UILabel()
        label.text = applyRules(text: "嗯那个 \(dictionaryLoaded())", removeFillers: true)
        view.addSubview(label)
        _ = try? ASRModel(path: "/nonexistent.gguf")
    }
}
EOF

cat > "$work/project.yml" <<EOF
name: SpextLinkCheck
options:
  bundleIdPrefix: ai.spext.linkcheck
  deploymentTarget:
    iOS: "17.0"
packages:
  SpextCore:
    path: "$PKG"
settings:
  base:
    CODE_SIGNING_ALLOWED: "NO"
    CODE_SIGNING_REQUIRED: "NO"
    CODE_SIGN_IDENTITY: ""
    SWIFT_VERSION: "5.0"
    GENERATE_INFOPLIST_FILE: "YES"
    MARKETING_VERSION: "0.0.1"
    CURRENT_PROJECT_VERSION: "1"
targets:
  App:
    type: application
    platform: iOS
    sources: [App]
    dependencies:
      - package: SpextCore
        product: SpextCore
      - package: SpextCore
        product: SpextASR
      - target: Keyboard
    settings:
      base:
        PRODUCT_BUNDLE_IDENTIFIER: ai.spext.linkcheck.app
        INFOPLIST_KEY_UILaunchScreen_Generation: "YES"
  Keyboard:
    type: app-extension
    platform: iOS
    sources: [Keyboard]
    dependencies:
      - package: SpextCore
        product: SpextCore
        embed: false
      - package: SpextCore
        product: SpextASR
        embed: false
    info:
      path: Keyboard/Info.plist
      properties:
        CFBundleDisplayName: SPEXT
        NSExtension:
          NSExtensionPointIdentifier: com.apple.keyboard-service
          NSExtensionPrincipalClass: \$(PRODUCT_MODULE_NAME).KeyboardViewController
          NSExtensionAttributes:
            IsASCIICapable: false
            PrimaryLanguage: zh-Hans
            PrefersRightToLeft: false
            RequestsOpenAccess: false
    settings:
      base:
        PRODUCT_BUNDLE_IDENTIFIER: ai.spext.linkcheck.app.keyboard
        LD_RUNPATH_SEARCH_PATHS: "\$(inherited) @executable_path/../../Frameworks"
EOF

(cd "$work" && xcodegen generate --quiet)
xcodebuild build \
    -project "$work/SpextLinkCheck.xcodeproj" -scheme App -configuration Release \
    -destination "generic/platform=iOS" -derivedDataPath "$DERIVED" \
    CODE_SIGNING_ALLOWED=NO -skipPackagePluginValidation 2>&1 | tail -3

app="$DERIVED/Build/Products/Release-iphoneos/App.app"
[ -d "$app" ] || { echo "没编出 App.app" >&2; exit 1; }
ext="$app/PlugIns/Keyboard.appex"

kb() { du -sk "$1" | cut -f1; }
echo
echo "== 体积（未压缩，KB）=="
printf '%-44s %8s\n' "App.app 合计" "$(kb "$app")"
for f in "$app/Frameworks/"*; do printf '%-44s %8s\n' "  Frameworks/$(basename "$f")" "$(kb "$f")"; done
printf '%-44s %8s\n' "  App 可执行文件" "$(kb "$app/App")"
printf '%-44s %8s\n' "  PlugIns/Keyboard.appex" "$(kb "$ext")"
ls "$ext/Frameworks" >/dev/null 2>&1 && echo "  !! 键盘扩展里也嵌了一份 framework" || echo "  （键盘扩展不另带 framework，用主应用的）"
echo
echo "== 依赖 =="
otool -L "$ext/Keyboard" | grep -E "Spext|Transcribe|rpath" || true
otool -l "$ext/Keyboard" | grep -A2 LC_RPATH | grep path || true
echo
echo "== 架构 =="
lipo -info "$app/Frameworks/SpextCoreFFI.framework/SpextCoreFFI"
ls "$app/Frameworks" | grep -q CTranscribe && lipo -info "$app/Frameworks/CTranscribe.framework/CTranscribe" || true
