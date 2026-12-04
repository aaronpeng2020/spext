#!/usr/bin/env bash
# 编 SPEXT 的 Rust 核心库（crates/spext-ffi）给 iOS 用：
#   1. 编 aarch64-apple-ios（真机）和 aarch64-apple-ios-sim（Apple 芯片 Mac 上的模拟器）的动态库；
#   2. 包成 SpextCoreFFI.framework（install_name = @rpath/SpextCoreFFI.framework/SpextCoreFFI，
#      主应用和键盘扩展共用一份，见 docs/m6.md「动态 framework」）；
#   3. 用 UniFFI 生成 Swift 绑定（ios/SpextCore/Sources/SpextCore/Generated/）；
#   4. 组成 ios/SpextCore/Frameworks/SpextCoreFFI.xcframework。
# 产物都不入库，脚本可以重复跑（cargo 自己做增量编译）。
#
# 用法：bash ios/scripts/build-core.sh
# 环境变量：
#   CARGO_TARGET_DIR   Rust 的编译目录（默认 crates/spext-ffi/target）
#   IOS_MIN            最低 iOS 版本（默认 17.0，和 Package.swift 一致）
#   SPEXT_CORE_SLICES  要编的切片（默认 "ios-device ios-sim"；只跑模拟器测试时可以只编 ios-sim）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
CRATE="$ROOT/crates/spext-ffi"
PKG="$ROOT/ios/SpextCore"
NAME="SpextCoreFFI"
OUT="$PKG/Frameworks/$NAME.xcframework"
GEN="$PKG/Sources/SpextCore/Generated"
IOS_MIN="${IOS_MIN:-17.0}"
SLICES="${SPEXT_CORE_SLICES:-ios-device ios-sim}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$CRATE/target}"
# rustc 和 cc（编内置的 SQLite）都读它；不设的话目标文件按 SDK 版本编，低版本系统上加载会报警告
export IPHONEOS_DEPLOYMENT_TARGET="$IOS_MIN"

log() { printf '\n=== %s ===\n' "$*" >&2; }

command -v cargo >/dev/null || { echo "需要 Rust：https://rustup.rs" >&2; exit 1; }
command -v xcodebuild >/dev/null || { echo "需要 Xcode" >&2; exit 1; }

triple_of() {
    case "$1" in
        ios-device) echo aarch64-apple-ios ;;
        ios-sim) echo aarch64-apple-ios-sim ;;
        *) echo "不认识的切片：$1" >&2; exit 1 ;;
    esac
}
platform_of() {
    case "$1" in
        ios-device) echo iPhoneOS ;;
        ios-sim) echo iPhoneSimulator ;;
    esac
}

if command -v rustup >/dev/null; then
    for s in $SLICES; do
        t=$(triple_of "$s")
        rustup target list --installed | grep -qx "$t" || rustup target add "$t"
    done
fi

# 1. 动态库
for s in $SLICES; do
    t=$(triple_of "$s")
    log "cargo $t"
    cargo rustc --manifest-path "$CRATE/Cargo.toml" --lib --release --target "$t" --crate-type cdylib \
        -- -C "link-arg=-Wl,-install_name,@rpath/$NAME.framework/$NAME"
done

# 2. Swift 绑定：从（任一个切片的）动态库里读 UniFFI 的元数据，宿主机上跑 bindgen
first=$(triple_of "$(echo "$SLICES" | awk '{print $1}')")
lib="$CARGO_TARGET_DIR/$first/release/libspext_ffi.dylib"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
log "uniffi-bindgen"
# 在 crate 目录里跑：bindgen 要 `cargo metadata` 找到 crate 和它的 uniffi.toml
(cd "$CRATE" && cargo run --quiet --release --features bindgen --bin uniffi-bindgen -- \
    generate --library "$lib" --language swift --out-dir "$tmp/gen" --no-format)
mkdir -p "$GEN"
rm -f "$GEN"/*.swift
cp "$tmp/gen/spext_ffi.swift" "$GEN/spext_ffi.swift"
[ -f "$tmp/gen/$NAME.h" ] || { echo "bindgen 没生成 $NAME.h（看 crates/spext-ffi/uniffi.toml）" >&2; exit 1; }

# 3. 每个切片一个 framework
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$CRATE/Cargo.toml" | head -1)
args=()
for s in $SLICES; do
    t=$(triple_of "$s")
    fw="$tmp/$s/$NAME.framework"
    mkdir -p "$fw/Headers" "$fw/Modules"
    cp "$CARGO_TARGET_DIR/$t/release/libspext_ffi.dylib" "$fw/$NAME"
    cp "$tmp/gen/$NAME.h" "$fw/Headers/$NAME.h"
    cat > "$fw/Modules/module.modulemap" <<EOF
framework module $NAME {
    umbrella header "$NAME.h"
    export *
}
EOF
    cat > "$fw/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleExecutable</key><string>$NAME</string>
    <key>CFBundleIdentifier</key><string>ai.spext.$NAME</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>$NAME</string>
    <key>CFBundlePackageType</key><string>FMWK</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleSupportedPlatforms</key><array><string>$(platform_of "$s")</string></array>
    <key>MinimumOSVersion</key><string>$IOS_MIN</string>
</dict>
</plist>
EOF
    args+=(-framework "$fw")
done

# 4. XCFramework
log "xcframework"
rm -rf "$OUT"
mkdir -p "$(dirname "$OUT")"
xcodebuild -create-xcframework "${args[@]}" -output "$OUT" >/dev/null

for s in $SLICES; do
    t=$(triple_of "$s")
    printf '%-10s %s\n' "$s" "$(du -h "$CARGO_TARGET_DIR/$t/release/libspext_ffi.dylib" | cut -f1)"
done
echo "产物：$OUT"
echo "绑定：$GEN/spext_ffi.swift"
