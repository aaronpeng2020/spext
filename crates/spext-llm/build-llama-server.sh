#!/usr/bin/env bash
# 编译随应用分发的 llama-server（llama.cpp 固定版本），放进 src-tauri/resources/spext-llm/，
# 由 Handy 已有的 bundle.resources（resources/**/*）打进安装包。Windows 用同目录的 .ps1。
#
#   crates/spext-llm/build-llama-server.sh            # 编译（已是这个版本就跳过）
#   SPEXT_LLM_FORCE=1 crates/spext-llm/build-llama-server.sh
#
# 选型和编译选项的理由见 docs/m1.md「工作包 7」。
set -euo pipefail

LLAMA_TAG=b12948
LLAMA_SHA256=c4e97bbe2155f6e9c30e0254428b2991cef8a1f06e1945074d3e31b467d0483b

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${SPEXT_LLM_OUT:-$ROOT/src-tauri/resources/spext-llm}
WORK=${SPEXT_LLM_WORK:-${XDG_CACHE_HOME:-$HOME/.cache}/spext-llm-build}
STAMP="$LLAMA_TAG $(uname -s) $(uname -m)"

if [[ -z "${SPEXT_LLM_FORCE:-}" && -x "$OUT/llama-server" && "$(cat "$OUT/VERSION" 2>/dev/null)" == "$STAMP" ]]; then
  echo "llama-server $LLAMA_TAG already built in $OUT"
  exit 0
fi

mkdir -p "$WORK" "$OUT"
tarball="$WORK/llama.cpp-$LLAMA_TAG.tar.gz"
if [[ ! -f "$tarball" ]]; then
  curl -fsSL --retry 3 -o "$tarball.part" "https://github.com/ggml-org/llama.cpp/archive/refs/tags/$LLAMA_TAG.tar.gz"
  mv "$tarball.part" "$tarball"
fi
if command -v sha256sum >/dev/null; then sum=$(sha256sum "$tarball" | cut -d' ' -f1); else sum=$(shasum -a 256 "$tarball" | cut -d' ' -f1); fi
if [[ "$sum" != "$LLAMA_SHA256" ]]; then
  echo "sha256 mismatch for $tarball: $sum" >&2
  rm -f "$tarball"
  exit 1
fi

src="$WORK/llama.cpp-$LLAMA_TAG"
[[ -d "$src" ]] || tar -xzf "$tarball" -C "$WORK"

# 只编 llama-server，静态链接成一个文件；不要网页界面、不要 HTTPS、不联网下界面资源
flags=(
  -DCMAKE_BUILD_TYPE=Release
  -DBUILD_SHARED_LIBS=OFF
  -DGGML_NATIVE=OFF
  -DLLAMA_OPENSSL=OFF
  -DLLAMA_BUILD_TESTS=OFF
  -DLLAMA_BUILD_EXAMPLES=OFF
  -DLLAMA_BUILD_UI=OFF
  -DLLAMA_USE_PREBUILT_UI=OFF
)
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    # Apple 芯片：Metal，着色器嵌进可执行文件
    flags+=(-DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0) ;;
  Darwin-x86_64)
    # Intel Mac：纯 CPU（同 Handy：某些 AMD 显卡上 Metal 初始化会卡死）
    flags+=(-DGGML_METAL=OFF -DCMAKE_OSX_DEPLOYMENT_TARGET=10.15) ;;
  *) ;;
esac

build="$WORK/build-$LLAMA_TAG-$(uname -m)"
cmake -S "$src" -B "$build" "${flags[@]}"
jobs=$( (command -v nproc >/dev/null && nproc) || sysctl -n hw.ncpu 2>/dev/null || echo 4)
cmake --build "$build" --target llama-server -j "$jobs"

cp "$build/bin/llama-server" "$OUT/llama-server"
strip -x "$OUT/llama-server" 2>/dev/null || strip "$OUT/llama-server" 2>/dev/null || true
cp "$src/LICENSE" "$OUT/LICENSE-llama.cpp.txt"
echo "$STAMP" > "$OUT/VERSION"
ls -l "$OUT"
