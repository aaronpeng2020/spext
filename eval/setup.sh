#!/usr/bin/env bash
# 准备评测环境：克隆并编译 transcribe.cpp，建 Python venv。
# 所有东西都放在仓库外的 $SPEXT_EVAL_HOME（默认 ~/.cache/spext-eval）。
#
# 用法：bash eval/setup.sh
# 需要：git、cmake、C++ 编译器（Mac 上装 Xcode Command Line Tools）、python3、ffmpeg（个人评测集要用）
set -euo pipefail

HOME_DIR="${SPEXT_EVAL_HOME:-$HOME/.cache/spext-eval}"
# 评测时用的 transcribe.cpp 版本（v0.5.2 之后的 main）。想测新版就改这里或设环境变量。
TRANSCRIBE_REF="${TRANSCRIBE_REF:-d3276dbdbbb358f2578fdbbcb776e8373f530f16}"
EVAL_DIR="$(cd "$(dirname "$0")" && pwd)"

mkdir -p "$HOME_DIR"
cd "$HOME_DIR"

if [ ! -d transcribe.cpp ]; then
  git clone https://github.com/handy-computer/transcribe.cpp
fi
cd transcribe.cpp
git fetch --quiet origin "$TRANSCRIBE_REF" 2>/dev/null || git fetch --quiet origin
git checkout --quiet "$TRANSCRIBE_REF"
# Apple Silicon 上自动启用 Metal；Linux/Windows 要加速见 transcribe.cpp 的 README（Vulkan / CUDA）
cmake -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build -j "$(sysctl -n hw.ncpu 2>/dev/null || nproc)" --target transcribe-cli
echo "transcribe-cli: $HOME_DIR/transcribe.cpp/build/bin/transcribe-cli"

cd "$HOME_DIR"
if [ ! -x venv/bin/python ]; then
  python3 -m venv venv
fi
venv/bin/pip install -q -r "$EVAL_DIR/requirements.txt"
echo "Python venv: $HOME_DIR/venv（后面的脚本都用 $HOME_DIR/venv/bin/python 跑）"
