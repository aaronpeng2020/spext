#!/usr/bin/env bash
# 统一改 SPEXT 的版本号（桌面端各处 + iOS），或检查各处是否一致。
#
#   scripts/spext/set-version.sh 2.0.0-beta.2          # 改
#   scripts/spext/set-version.sh 2.0.0 105             # 改，并指定 iOS 的构建号
#   scripts/spext/set-version.sh --check 2.0.0-beta.1  # 只检查（发布流水线用），不一致就失败
#   scripts/spext/set-version.sh --print               # 打印 tauri.conf.json 里的版本
#
# 改的地方：
#   src-tauri/tauri.conf.json  "version"（关于页、安装包、Info.plist 都读这个）
#   src-tauri/Cargo.toml       [package] version（包名 handy 不改），以及 src-tauri/Cargo.lock 里 handy 那一项
#   package.json               "version"
#   ios/project.yml            MARKETING_VERSION（App Store 只认数字：去掉 -beta.N）和 CURRENT_PROJECT_VERSION（构建号）
#
# iOS 构建号默认：X.Y.Z-beta.N → N；X.Y.Z-rc.N → 50+N；X.Y.Z → 100。同一个 MARKETING_VERSION 下构建号只能递增。
# 版本号规则见 CHANGELOG.md 开头；改完记得在 CHANGELOG.md 里加这一版。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"

current() { sed -n 's/^  "version": "\(.*\)",$/\1/p' src-tauri/tauri.conf.json | head -1; }

ios_marketing() { echo "${1%%-*}"; }
ios_build() {
  local v=$1
  case $v in
    *-beta.*) echo "${v##*-beta.}" ;;
    *-rc.*) echo $((50 + ${v##*-rc.})) ;;
    *-*) echo "预发布标识只支持 beta.N / rc.N：$v" >&2; return 1 ;;
    *) echo 100 ;;
  esac
}

valid() { [[ $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+(-(beta|rc)\.[0-9]+)?$ ]]; }

check() {
  local want=$1 bad=0 got
  got=$(current)
  [[ $got == "$want" ]] || { echo "src-tauri/tauri.conf.json: $got" >&2; bad=1; }
  got=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' package.json | head -1)
  [[ $got == "$want" ]] || { echo "package.json: $got" >&2; bad=1; }
  got=$(awk '/^\[package\]/{p=1} p&&/^version = /{gsub(/"/,"",$3); print $3; exit}' src-tauri/Cargo.toml)
  [[ $got == "$want" ]] || { echo "src-tauri/Cargo.toml: $got" >&2; bad=1; }
  got=$(awk '/^name = "handy"$/{getline; gsub(/"/,"",$3); print $3; exit}' src-tauri/Cargo.lock)
  [[ $got == "$want" ]] || { echo "src-tauri/Cargo.lock (handy): $got" >&2; bad=1; }
  got=$(sed -n 's/^    MARKETING_VERSION: //p' ios/project.yml)
  [[ $got == "$(ios_marketing "$want")" ]] || { echo "ios/project.yml MARKETING_VERSION: $got" >&2; bad=1; }
  if [[ $bad != 0 ]]; then
    echo "版本号不一致（应为 ${want}），用 scripts/spext/set-version.sh $want 统一" >&2
    return 1
  fi
  echo "版本号一致：${want}（iOS $(ios_marketing "$want") ($(sed -n 's/^    CURRENT_PROJECT_VERSION: //p' ios/project.yml))）"
}

case ${1:-} in
  --print) current; exit 0 ;;
  --check)
    v=${2:?用法：$0 --check <版本>}
    check "$v"
    exit $?
    ;;
  "" | -h | --help) sed -n '2,18p' "$0"; exit 0 ;;
esac

v=$1
valid "$v" || { echo "版本号格式不对：${v}（例：2.0.0、2.0.0-beta.1、2.0.0-rc.1）" >&2; exit 1; }
build=${2:-$(ios_build "$v")}

perl -0pi -e "s/^(  \"version\": )\"[^\"]*\"/\${1}\"$v\"/m" src-tauri/tauri.conf.json package.json
perl -0pi -e "s/(\[package\]\nname = \"handy\"\nversion = )\"[^\"]*\"/\${1}\"$v\"/" src-tauri/Cargo.toml
perl -0pi -e "s/(\nname = \"handy\"\nversion = )\"[^\"]*\"/\${1}\"$v\"/" src-tauri/Cargo.lock
perl -pi -e "s/^(    MARKETING_VERSION: ).*/\${1}$(ios_marketing "$v")/; s/^(    CURRENT_PROJECT_VERSION: ).*/\${1}$build/" ios/project.yml
check "$v"
