#!/usr/bin/env bash
# 编译 llama.cpp（Metal）并下载参评的 GGUF 模型。大文件都在仓库外：$SPEXT_EVAL_HOME/autocomplete（默认 ~/.cache/spext-eval/autocomplete）
set -euo pipefail
HOME_DIR="${SPEXT_EVAL_HOME:-$HOME/.cache/spext-eval}/autocomplete"
LLAMA_COMMIT=8c447d5   # 2026-12-03 的 master
mkdir -p "$HOME_DIR/models"
cd "$HOME_DIR"
if [ ! -d llama.cpp ]; then
  git clone https://github.com/ggml-org/llama.cpp
fi
cd llama.cpp
git fetch --depth 1 origin "$LLAMA_COMMIT" 2>/dev/null || true
git checkout -q "$LLAMA_COMMIT" 2>/dev/null || echo "（浅克隆拿不到 $LLAMA_COMMIT，用当前 HEAD：$(git rev-parse --short HEAD)）"
cmake -B build -DGGML_METAL=ON -DLLAMA_CURL=OFF -DLLAMA_BUILD_TESTS=OFF -DCMAKE_BUILD_TYPE=Release >/dev/null
cmake --build build -j --target llama-server llama-bench

# 模型：都来自 Hugging Face 上 mradermacher 转的 GGUF（Cotabby、KeyType 用的也是这一家）
cd "$HOME_DIR/models"
fetch() { [ -f "$2" ] || curl -L --fail -C - -o "$2" "https://huggingface.co/$1/resolve/main/$2"; }
fetch mradermacher/Qwen3.5-0.8B-Base-GGUF Qwen3.5-0.8B-Base.Q8_0.gguf     # 812 MB
fetch mradermacher/Qwen3.5-0.8B-Base-GGUF Qwen3.5-0.8B-Base.Q4_K_M.gguf   # 529 MB
fetch mradermacher/Qwen3.5-2B-Base-GGUF   Qwen3.5-2B-Base.Q8_0.gguf       # 2.0 GB
fetch mradermacher/Qwen3.5-2B-Base-GGUF   Qwen3.5-2B-Base.Q4_K_M.gguf     # 1.3 GB
fetch mradermacher/gemma-4-E2B-GGUF       gemma-4-E2B.Q4_K_M.gguf         # 3.4 GB
ls -lh
