#!/usr/bin/env bash
# 发布前检查：发布包必须带上的资源都在，缺了就失败（M1 时踩过：缺 llama-server 也能打出包，只是「本机内置」用不了）。
#
#   scripts/spext/check-release-resources.sh source                 # 打包前查源码树（src-tauri/resources、图标）
#   scripts/spext/check-release-resources.sh app <SPEXT.app> [版本]  # macOS：查打好的 .app
#   scripts/spext/check-release-resources.sh dir <目录> [版本]       # 任何平台：查解开的安装包 / 安装目录
#
# 发布流水线（.github/workflows/spext-release.yml）在打包前后各跑一次；本地打包前也可以跑。
# 只读，不改任何文件。macOS、Linux、Windows 的 Git Bash 都能跑。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
VAD_NAME=silero-vad-v6.2-F32.gguf
VAD_SHA256=0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6
LLAMA_TAG=$(sed -n 's/^LLAMA_TAG=//p' "$ROOT/crates/spext-llm/build-llama-server.sh")

errors=0
fail() { echo "  ✗ $*" >&2; errors=$((errors + 1)); }
ok() { echo "  ✓ $*"; }

sha256() {
  # 从 stdin 读：GNU sha256sum 遇到带反斜杠的路径（Windows 的 D:\a\_temp）会在哈希前面加 "\"
  if command -v sha256sum >/dev/null; then sha256sum <"$1" | cut -d' ' -f1; else shasum -a 256 <"$1" | cut -d' ' -f1; fi
}

is_windows() { case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) return 0 ;; *) return 1 ;; esac; }

# 在 $1（resources 目录）里查 llama-server 和 VAD 模型。$2 = 期望的平台（mac / windows）
check_resources_dir() {
  local res=$1 platform=$2 exe=llama-server
  [[ $platform == windows ]] && exe=llama-server.exe
  local server="$res/spext-llm/$exe"
  if [[ ! -f $server ]]; then
    fail "缺 llama-server：${server}（先跑 crates/spext-llm/build-llama-server.sh，Windows 用 .ps1）"
  elif [[ ! -s $server ]]; then
    fail "llama-server 是空文件：$server"
  else
    local total
    total=$(cat "$res/spext-llm/"* 2>/dev/null | wc -c | tr -d ' ')
    ok "llama-server $(wc -c <"$server" | tr -d ' ') 字节（spext-llm 目录合计 ${total} 字节）"
    if [[ $platform == mac ]]; then
      if command -v lipo >/dev/null; then
        local arch
        arch=$(lipo -archs "$server" 2>/dev/null || echo "?")
        ok "llama-server 架构：$arch"
      fi
      [[ -x $server ]] || fail "llama-server 没有执行权限：$server"
    fi
    if [[ $platform == windows ]]; then
      # GGML_BACKEND_DL：ggml 和 CPU 后端是同目录的 DLL，缺了 llama-server 起不来
      ls "$res/spext-llm/"ggml*.dll >/dev/null 2>&1 || fail "缺 ggml 的 DLL：$res/spext-llm/ggml*.dll"
      ls "$res/spext-llm/"ggml-cpu*.dll >/dev/null 2>&1 || fail "缺 ggml 的 CPU 后端：$res/spext-llm/ggml-cpu*.dll"
      # BUILD_SHARED_LIBS：llama-server.exe 只是个约 10 KB 的壳，服务器代码在 llama-server-impl.dll
      local dll
      for dll in llama.dll llama-server-impl.dll llama-common.dll mtmd.dll; do
        [[ -f "$res/spext-llm/$dll" ]] || fail "缺 llama-server 的 DLL：$res/spext-llm/$dll"
      done
    fi
  fi
  [[ -f "$res/spext-llm/LICENSE-llama.cpp.txt" ]] || fail "缺 llama.cpp 的许可证：$res/spext-llm/LICENSE-llama.cpp.txt"
  local version_file="$res/spext-llm/VERSION"
  if [[ -f $version_file ]]; then
    local stamp
    stamp=$(tr -d '\r' <"$version_file")
    if [[ $stamp == "$LLAMA_TAG "* ]]; then ok "llama-server 版本：$stamp"; else fail "llama-server 版本不对：${stamp}（应为 ${LLAMA_TAG}）"; fi
  else
    fail "缺 $version_file"
  fi

  local vad="$res/models/$VAD_NAME"
  if [[ ! -f $vad ]]; then
    fail "缺 VAD 模型：$vad"
  elif [[ $(sha256 "$vad") != "$VAD_SHA256" ]]; then
    fail "VAD 模型的 sha256 不对：$vad"
  else
    ok "VAD 模型 $VAD_NAME"
  fi
  for f in default_settings.json marimba_start.wav marimba_stop.wav pop_start.wav pop_stop.wav tray_idle.png tray_idle_dark.png; do
    [[ -f "$res/$f" ]] || fail "缺 $res/$f"
  done
}

# 图标都是 assets/brand/ 的 SVG 生成的、没被换回 Handy 的（合并上游时可能被覆盖）
check_brand() {
  local manifest="$ROOT/assets/brand/generated.sha256"
  if [[ ! -f $manifest ]]; then
    fail "缺 ${manifest}（跑 scripts/spext/brand.sh 生成）"
    return
  fi
  local bad=0 n=0 path want
  while read -r want path; do
    path=${path%$'\r'}
    [[ -z $path ]] && continue
    n=$((n + 1))
    if [[ ! -f "$ROOT/$path" ]]; then
      fail "缺图标 $path"
      bad=1
    elif [[ $(sha256 "$ROOT/$path") != "$want" ]]; then
      fail "图标和 assets/brand 生成的不一致：${path}（跑 scripts/spext/brand.sh）"
      bad=1
    fi
  done <"$manifest"
  [[ $bad == 0 ]] && ok "品牌图标 $n 个，和 assets/brand 生成的一致"
}

check_version() {
  local got=$1 want=$2
  [[ -z $want ]] && return
  if [[ $got == "$want" ]]; then ok "版本 $got"; else fail "版本不对：${got}（应为 ${want}）"; fi
}

mode=${1:-source}
case $mode in
  source)
    echo "检查源码树里发布要带的资源（${ROOT}）"
    platform=mac
    is_windows && platform=windows
    check_resources_dir "$ROOT/src-tauri/resources" "$platform"
    check_brand
    ;;
  app)
    app=${2:?用法：$0 app <SPEXT.app> [版本]}
    echo "检查 $app"
    check_resources_dir "$app/Contents/Resources/resources" mac
    plist="$app/Contents/Info.plist"
    if [[ -f $plist ]]; then
      check_version "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist" 2>/dev/null || plutil -extract CFBundleShortVersionString raw "$plist")" "${3:-}"
      bid=$(plutil -extract CFBundleIdentifier raw "$plist" 2>/dev/null || echo "?")
      [[ $bid == ai.spext.app ]] && ok "Bundle ID $bid" || fail "Bundle ID 不对：$bid"
    else
      fail "缺 $plist"
    fi
    [[ -f "$app/Contents/Resources/icon.icns" ]] || fail "缺应用图标 Contents/Resources/icon.icns"
    ;;
  dir)
    dir=${2:?用法：$0 dir <目录> [版本]}
    echo "检查 $dir"
    res=$(find "$dir" -type d -name resources -path '*resources' | while read -r d; do [[ -d "$d/spext-llm" || -d "$d/models" ]] && echo "$d"; done | head -1)
    if [[ -z $res ]]; then
      fail "$dir 里找不到 resources 目录（llama-server 和 VAD 模型应该在 resources/ 下）"
    else
      platform=mac
      [[ -n $(find "$dir" -maxdepth 3 -iname '*.exe' -print -quit) ]] && platform=windows
      check_resources_dir "$res" "$platform"
    fi
    ;;
  *)
    echo "未知模式：${mode}（source / app / dir）" >&2
    exit 2
    ;;
esac

if [[ $errors -gt 0 ]]; then
  echo "资源检查失败：$errors 项（见上）" >&2
  exit 1
fi
echo "资源检查通过"
