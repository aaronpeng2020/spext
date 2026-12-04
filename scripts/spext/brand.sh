#!/usr/bin/env bash
# 从 assets/brand/ 的 SVG 生成所有平台要的图标。换图标（比如以后换成正式设计）只要改 SVG 再跑一次：
#
#   scripts/spext/brand.sh
#
# 生成：
#   src-tauri/icons/            应用图标的全部尺寸、icon.icns、icon.ico（tauri icon，来源 app-icon.svg）
#   src-tauri/resources/*.png   托盘图标：空闲 / 录音 / 识别 / 提示 × 白色（深色菜单栏）/ 黑色（浅色）/ 品牌色（Linux）
#   ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png   iOS 1024 图标（app-icon-ios.svg，去掉 alpha）
#   assets/brand/generated.sha256   上面每个文件的 sha256；scripts/spext/check-release-resources.sh 用它确认
#                                   发布包里的图标是这套 SVG 生成的（合并上游时可能被换回 Handy 的）
#
# 要 bun（用仓库依赖里的 Tauri CLI，内部用 resvg 渲染 SVG）；iOS 图标那一步要 macOS（swift）。
# 托盘图标的文件名（tray_idle.png、handy.png ……）沿用上游 tray.rs 里的名字，不改上游代码。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
BRAND="$ROOT/assets/brand"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
cd "$ROOT"

BRAND_COLOR="#4338CA"

echo "== 应用图标"
# 先清掉旧的，避免上游的尺寸残留
rm -rf src-tauri/icons
bunx tauri icon "$BRAND/app-icon.svg" -o src-tauri/icons >/dev/null

echo "== 托盘图标"
render64() { # $1 = svg, $2 = 输出 png
  rm -rf "$TMP/out"
  bunx tauri icon "$1" --png 64 -o "$TMP/out" >/dev/null
  cp "$TMP/out/64x64.png" "$2"
}
# state:svg  白色 黑色 品牌色 的文件名（上游 tray.rs 里的名字）
while IFS=: read -r svg white black colored; do
  [[ -z $svg ]] && continue
  sed 's/#000000/#FFFFFF/g' "$BRAND/$svg" >"$TMP/w.svg"
  sed "s/#000000/$BRAND_COLOR/g" "$BRAND/$svg" >"$TMP/c.svg"
  render64 "$TMP/w.svg" "src-tauri/resources/$white"
  render64 "$BRAND/$svg" "src-tauri/resources/$black"
  render64 "$TMP/c.svg" "src-tauri/resources/$colored"
done <<'EOF'
tray-idle.svg:tray_idle.png:tray_idle_dark.png:handy.png
tray-recording.svg:tray_recording.png:tray_recording_dark.png:recording.png
tray-transcribing.svg:tray_transcribing.png:tray_transcribing_dark.png:transcribing.png
tray-warning.svg:tray_idle_warning.png:tray_idle_warning_dark.png:handy_warning.png
EOF

IOS_ICON=ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png
if [[ $(uname -s) == Darwin ]]; then
  echo "== iOS 图标"
  rm -rf "$TMP/out"
  bunx tauri icon "$BRAND/app-icon-ios.svg" --png 1024 -o "$TMP/out" >/dev/null
  swift ios/tools/flatten-icon.swift "$TMP/out/1024x1024.png" "$IOS_ICON"
else
  echo "== 跳过 iOS 图标（要 macOS）"
fi

echo "== 清单"
{
  # 只记二进制文件：Windows 上 git 可能把 .xml 换成 CRLF，哈希就对不上了
  find src-tauri/icons -type f \( -name '*.png' -o -name '*.icns' -o -name '*.ico' \) | sort
  ls src-tauri/resources/{tray_*,handy,handy_warning,recording,transcribing}.png
  echo "$IOS_ICON"
} | while read -r f; do
  if command -v sha256sum >/dev/null; then sha256sum "$f"; else shasum -a 256 "$f"; fi
done | awk '{print $1, $2}' >"$BRAND/generated.sha256"
wc -l <"$BRAND/generated.sha256" | xargs echo "文件数："
