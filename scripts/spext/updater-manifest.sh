#!/usr/bin/env bash
# 生成 Tauri updater 的清单 latest.json（发布流水线配了更新私钥时调用），输出到标准输出：
#
#   scripts/spext/updater-manifest.sh <版本> <放安装包和 .sig 的目录> [发布说明文件]
#
# 每个平台的更新包（macOS 是 *.app.tar.gz，Windows 是 NSIS 安装包 *-setup.exe）旁边要有同名的 .sig
# （Tauri 打包时用 TAURI_SIGNING_PRIVATE_KEY 生成）。下载地址指向 GitHub Release v<版本> 的同名文件，
# 清单本身也作为这个 Release 的附件上传；应用请求的是 releases/latest/download/latest.json，
# 所以只有「最新的正式 Release」（不是预发布、不是草稿）里的清单会被读到，见 docs/release-checklist.md。
set -euo pipefail

version=${1:?用法：$0 <版本> <目录> [说明文件]}
dir=${2:?}
notes_file=${3:-}
repo=${SPEXT_REPO:-aaronpeng2020/spext}
base="https://github.com/$repo/releases/download/v$version"

json_str() { python3 -c 'import json,sys; print(json.dumps(sys.stdin.read()))'; }

entries=()
add() { # $1 = 平台键，$2 = 文件
  local f=$2 sig="$2.sig"
  [[ -f $sig ]] || { echo "缺 $sig" >&2; exit 1; }
  entries+=("    \"$1\": { \"signature\": $(json_str <"$sig"), \"url\": \"$base/$(basename "$f")\" }")
}
shopt -s nullglob
for f in "$dir"/*macos-arm64*.app.tar.gz; do add darwin-aarch64 "$f"; done
for f in "$dir"/*macos-x64*.app.tar.gz; do add darwin-x86_64 "$f"; done
for f in "$dir"/*windows-x64*-setup.exe; do add windows-x86_64 "$f"; done
[[ ${#entries[@]} -gt 0 ]] || { echo "$dir 里没有带 .sig 的更新包" >&2; exit 1; }

notes='""'
[[ -n $notes_file && -f $notes_file ]] && notes=$(json_str <"$notes_file")

echo "{"
echo "  \"version\": \"$version\","
echo "  \"notes\": $notes,"
echo "  \"pub_date\": \"$(date -u +%Y-%m-%dT%H:%M:%SZ)\","
echo "  \"platforms\": {"
(IFS=$'\n'; echo "${entries[*]}" | sed '$!s/$/,/')
echo "  }"
echo "}"
