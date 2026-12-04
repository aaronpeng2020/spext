#!/usr/bin/env bash
# 把识别引擎 transcribe.cpp 编成 iOS 的 XCFramework：ios/SpextCore/Frameworks/CTranscribe.xcframework
# （M6 工作包 1，说明见 docs/m6.md）。
#
# - 版本：和桌面端一样。桌面端依赖 crates.io 的 transcribe-cpp 0.4.2，对应 transcribe.cpp 的提交 275cd50
#   （crate 里的 .cargo_vcs_info.json）。按 sha 浅取到缓存目录，不动仓库。
# - 补丁：ios/scripts/patches/*.patch（Qwen3-ASR 的 KV 缓存按 n_ctx 预分配，上游写死 2048 token，多占约 235 MB）。
#   只在缓存目录的源码上打，编完还原。
# - 真机切片：arm64，打开 dotprod 和 fp16（上游脚本给真机编的是 ARMv8 基线，量化矩阵乘没有 sdot）。
# - 模拟器切片：只要 arm64（Apple 芯片的 Mac）。
# - 只编 CPU 后端：键盘扩展和在后台的主应用都用不了 GPU，前台用 Metal 以后需要再开（IOS_METAL=1）。
# - 每个切片是一个动态 framework（ggml 的 Objective-C 部分静态链接会要求使用方加 -ObjC，见上游
#   scripts/ci/build_xcframework.sh 的说明），主应用和键盘扩展共用一份。
#
# 用法：bash ios/scripts/build-asr.sh
# 环境变量：
#   SPEXT_IOS_CACHE  缓存目录（源码、构建目录、stamp），默认 ~/.cache/spext-ios
#   IOS_ARM_ARCH     真机切片的 GGML_CPU_ARM_ARCH，默认 armv8.2-a+dotprod+fp16；设成空串 = 上游默认（不开 dotprod）
#   IOS_METAL        1 = 真机切片带 Metal（嵌入 metallib），默认 0
#   SLICES           要编的切片，默认 "ios-device ios-sim"
#   IOS_MIN          最低 iOS 版本，默认 17.0
#   FORCE            1 = 忽略 stamp 重编
#   KEEP_BUILD       1 = 编完保留 cmake 构建目录（默认删掉，约 1 GB）
set -euo pipefail

TC_SHA=275cd50d2c4104c204009a197ac091b9687668e5
TC_REPO=https://github.com/handy-computer/transcribe.cpp
FRAMEWORK_NAME=CTranscribe

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
CACHE="${SPEXT_IOS_CACHE:-$HOME/.cache/spext-ios}"
SRC="$CACHE/transcribe.cpp"
BUILD="$CACHE/asr-build"
OUT="$REPO/ios/SpextCore/Frameworks/$FRAMEWORK_NAME.xcframework"
STAMP="$CACHE/asr.stamp"

IOS_ARM_ARCH="${IOS_ARM_ARCH-armv8.2-a+dotprod+fp16}"
IOS_METAL="${IOS_METAL:-0}"
SLICES="${SLICES:-ios-device ios-sim}"
IOS_MIN="${IOS_MIN:-17.0}"

log() { printf '\n=== %s ===\n' "$*" >&2; }

for tool in cmake xcodebuild git; do
  command -v "$tool" >/dev/null || { echo "需要 $tool" >&2; exit 1; }
done

# 1. 源码：按 sha 浅取
if [[ ! -d "$SRC/.git" ]] || [[ "$(git -C "$SRC" rev-parse HEAD 2>/dev/null)" != "$TC_SHA" ]]; then
  log "取 transcribe.cpp $TC_SHA"
  rm -rf "$SRC"
  git init -q "$SRC"
  git -C "$SRC" remote add origin "$TC_REPO"
  git -C "$SRC" fetch -q --depth 1 origin "$TC_SHA"
  git -C "$SRC" checkout -q FETCH_HEAD
fi

# 2. stamp：提交、补丁、参数、本脚本都没变，产物也在，就跳过
stamp_value="$({
  echo "$TC_SHA|$IOS_ARM_ARCH|$IOS_METAL|$SLICES|$IOS_MIN"
  cat "$HERE"/patches/*.patch 2>/dev/null
  cat "$0"
} | shasum -a 256 | cut -d' ' -f1)"
if [[ "${FORCE:-0}" != 1 && -d "$OUT" && -f "$STAMP" && "$(cat "$STAMP")" == "$stamp_value" ]]; then
  echo "CTranscribe.xcframework 已是最新（${OUT}），跳过。FORCE=1 重编。"
  exit 0
fi

# 3. 打补丁（退出时还原源码，失败也还原）
restore() { git -C "$SRC" checkout -q -- . ; git -C "$SRC" clean -qfd src include >/dev/null 2>&1 || true; }
# 退出时还原，并保留原来的退出码（bash 3.2 里 EXIT trap 的最后一条命令会盖掉它）
trap 'rc=$?; restore; exit $rc' EXIT
restore
for p in "$HERE"/patches/*.patch; do
  [[ -e "$p" ]] || continue
  log "打补丁 $(basename "$p")"
  git -C "$SRC" apply "$p"
done

GENERATOR="Unix Makefiles"
command -v ninja >/dev/null && GENERATOR=Ninja
JOBS="$(sysctl -n hw.ncpu)"

# build_arch <tag> <sdk> <arch> <metal ON|OFF> <cpu-arch 或空>
build_arch() {
  local tag="$1" sdk="$2" arch="$3" metal="$4" cpu_arch="$5"
  local bdir="$BUILD/$tag-$arch"
  rm -rf "$bdir"
  local extra=()
  if [[ "$metal" == ON ]]; then
    extra+=(-DTRANSCRIBE_METAL=ON -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON)
  else
    extra+=(-DTRANSCRIBE_METAL=OFF -DGGML_METAL=OFF)
  fi
  [[ -n "$cpu_arch" ]] && extra+=(-DGGML_CPU_ARM_ARCH="$cpu_arch")
  log "配置 $tag/${arch}（metal=${metal}，cpu_arch=${cpu_arch:-默认}）"
  cmake -B "$bdir" -S "$SRC" -G "$GENERATOR" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_SYSTEM_NAME=iOS \
    -DCMAKE_OSX_SYSROOT="$sdk" \
    -DCMAKE_OSX_ARCHITECTURES="$arch" \
    -DCMAKE_OSX_DEPLOYMENT_TARGET="$IOS_MIN" \
    -DTRANSCRIBE_BUILD_SHARED=OFF \
    -DTRANSCRIBE_BUILD_TESTS=OFF \
    -DTRANSCRIBE_BUILD_EXAMPLES=OFF \
    -DTRANSCRIBE_BUILD_TOOLS=OFF \
    -DTRANSCRIBE_INSTALL=OFF \
    -DTRANSCRIBE_USE_OPENMP=OFF \
    -DGGML_OPENMP=OFF \
    -DGGML_NATIVE=OFF \
    "${extra[@]}" > "$bdir.configure.log" 2>&1 || { tail -30 "$bdir.configure.log"; exit 1; }
  grep -E 'HAVE_(DOTPROD|MATMUL_INT8|FP16)' "$bdir.configure.log" | sed 's/^/  /' >&2 || true
  log "编译 $tag/$arch"
  cmake --build "$bdir" --target transcribe --config Release --parallel "$JOBS" > "$bdir.build.log" 2>&1 \
    || { tail -40 "$bdir.build.log"; exit 1; }
}

# link_dylib <tag> <arch> <sdk> <min-flag> <metal ON|OFF> <out>：把所有静态库 force_load 成一个动态库
link_dylib() {
  local tag="$1" arch="$2" sdk="$3" min_flag="$4" metal="$5" out="$6"
  local bdir="$BUILD/$tag-$arch" force=() a
  while IFS= read -r a; do force+=(-Wl,-force_load,"$a"); done \
    < <(find "$bdir" \( -name 'libtranscribe.a' -o -name 'libggml*.a' \) | sort)
  local fws=(-framework Foundation -framework Accelerate)
  [[ "$metal" == ON ]] && fws+=(-framework Metal -framework MetalKit)
  xcrun -sdk "$sdk" clang++ -dynamiclib -isysroot "$(xcrun --sdk "$sdk" --show-sdk-path)" \
    -arch "$arch" "$min_flag" "${force[@]}" "${fws[@]}" -lz \
    -install_name "@rpath/$FRAMEWORK_NAME.framework/$FRAMEWORK_NAME" \
    -Wl,-dead_strip -o "$out"
  strip -x "$out"
}

# assemble <framework 目录> <ios-device|ios-sim> <dylib> <metal ON|OFF>
assemble() {
  local fw="$1" slice="$2" dylib="$3" metal="$4"
  rm -rf "$fw"
  mkdir -p "$fw/Headers" "$fw/Modules"
  cp "$dylib" "$fw/$FRAMEWORK_NAME"
  # 头文件拍平到 Headers/（framework 的 Headers 不认子目录里的 "transcribe/x.h"），和上游脚本一样
  cp "$SRC/include/transcribe.h" "$fw/Headers/"
  cp "$SRC/include/transcribe/"*.h "$fw/Headers/"
  /usr/bin/sed -i '' 's|#include "transcribe/|#include "|g' "$fw/Headers/"*.h
  {
    echo "framework module $FRAMEWORK_NAME {"
    for h in "$fw/Headers/"*.h; do echo "    header \"$(basename "$h")\""; done
    echo '    link "c++"'
    echo '    link "z"'
    echo '    link framework "Accelerate"'
    echo '    link framework "Foundation"'
    [[ "$metal" == ON ]] && echo '    link framework "Metal"'
    echo '    export *'
    echo '}'
  } > "$fw/Modules/module.modulemap"
  local platform dt
  if [[ "$slice" == ios-sim ]]; then platform=iPhoneSimulator dt=iphonesimulator; else platform=iPhoneOS dt=iphoneos; fi
  cat > "$fw/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleExecutable</key><string>$FRAMEWORK_NAME</string>
    <key>CFBundleIdentifier</key><string>ai.spext.$FRAMEWORK_NAME</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>$FRAMEWORK_NAME</string>
    <key>CFBundlePackageType</key><string>FMWK</string>
    <key>CFBundleShortVersionString</key><string>0.4.2</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>MinimumOSVersion</key><string>$IOS_MIN</string>
    <key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
    <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
    <key>DTPlatformName</key><string>$dt</string>
</dict>
</plist>
EOF
}

mkdir -p "$BUILD"
XCARGS=()
t0=$SECONDS
for slice in $SLICES; do
  case "$slice" in
    ios-device)
      metal=OFF; [[ "$IOS_METAL" == 1 ]] && metal=ON
      build_arch ios-device iphoneos arm64 "$metal" "$IOS_ARM_ARCH"
      link_dylib ios-device arm64 iphoneos "-mios-version-min=$IOS_MIN" "$metal" "$BUILD/ios-device.dylib"
      n_sdot=$(otool -tv "$BUILD/ios-device.dylib" | grep -c 'sdot' || true)
      echo "  真机切片 sdot 指令数：$n_sdot" >&2
      if [[ -n "$IOS_ARM_ARCH" && "$IOS_ARM_ARCH" == *dotprod* && "$n_sdot" -eq 0 ]]; then
        echo "要求 dotprod 但产物里没有 sdot，编译参数没生效" >&2; exit 1
      fi
      assemble "$BUILD/fw-ios-device/$FRAMEWORK_NAME.framework" ios-device "$BUILD/ios-device.dylib" "$metal"
      XCARGS+=(-framework "$BUILD/fw-ios-device/$FRAMEWORK_NAME.framework")
      ;;
    ios-sim)
      # 模拟器切片跑在 Mac 的 CPU 上，ggml 按 Apple 芯片的默认参数编（已带 dotprod）
      build_arch ios-sim iphonesimulator arm64 OFF ""
      link_dylib ios-sim arm64 iphonesimulator "-mios-simulator-version-min=$IOS_MIN" OFF "$BUILD/ios-sim.dylib"
      assemble "$BUILD/fw-ios-sim/$FRAMEWORK_NAME.framework" ios-sim "$BUILD/ios-sim.dylib" OFF
      XCARGS+=(-framework "$BUILD/fw-ios-sim/$FRAMEWORK_NAME.framework")
      ;;
    *) echo "不认识的切片：$slice" >&2; exit 2 ;;
  esac
done

log "组成 xcframework"
rm -rf "$OUT"
mkdir -p "$(dirname "$OUT")"
xcodebuild -create-xcframework "${XCARGS[@]}" -output "$OUT" >/dev/null
echo "$stamp_value" > "$STAMP"

[[ "${KEEP_BUILD:-0}" == 1 ]] || rm -rf "$BUILD"
echo "完成（$((SECONDS - t0)) 秒）：$OUT"
du -sh "$OUT"/*/ 2>/dev/null | sed 's/^/  /'
