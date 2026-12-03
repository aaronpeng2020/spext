#!/usr/bin/env bash
# 一键复现 ASCEND 中英混说评测：下载模型和数据 -> 逐个模型识别 -> 内存探测 -> 算分。
# 用法：bash eval/run_all.sh            （先跑过 eval/setup.sh）
#       MODELS="sensevoice-small qwen3-asr-0.6b" bash eval/run_all.sh   只测部分模型
set -euo pipefail

HOME_DIR="${SPEXT_EVAL_HOME:-$HOME/.cache/spext-eval}"
PY="$HOME_DIR/venv/bin/python"
EVAL_DIR="$(cd "$(dirname "$0")" && pwd)"
MODELS="${MODELS:-sensevoice-small qwen3-asr-0.6b fun-asr-nano whisper-large-v3-turbo qwen3-asr-1.7b}"
MANIFEST="$HOME_DIR/data/ascend/manifest.jsonl"

# shellcheck disable=SC2086
"$PY" "$EVAL_DIR/fetch_models.py" $MODELS
"$PY" "$EVAL_DIR/fetch_ascend.py" -n 200

# 主评测：每个模型分别用自动语种和 -l zh 跑一遍（权重 mmap，和 transcribe.cpp 默认一致）
# shellcheck disable=SC2086
"$PY" "$EVAL_DIR/run_asr.py" --manifest "$MANIFEST" --set ascend --models $MODELS --langs auto zh

# 内存探测：前 20 条，--no-mmap 把权重拷进内存，这样峰值内存才包含权重
head -20 "$MANIFEST" > "$HOME_DIR/data/ascend/manifest20.jsonl"
# shellcheck disable=SC2086
"$PY" "$EVAL_DIR/run_asr.py" --manifest "$HOME_DIR/data/ascend/manifest20.jsonl" --set ascend-nommap \
  --models $MODELS --langs zh --extra --no-mmap

"$PY" "$EVAL_DIR/score.py" --manifest "$MANIFEST" --set ascend
"$PY" "$EVAL_DIR/score.py" --manifest "$HOME_DIR/data/ascend/manifest20.jsonl" --set ascend-nommap > /dev/null
echo "结果：$EVAL_DIR/results/ascend/summary.md"
