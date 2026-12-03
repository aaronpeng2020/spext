"""评测脚本共用的路径和小工具。

所有大文件（模型、音频、数据集缓存、transcribe.cpp 源码和编译产物）都放在
仓库外的工作目录里，默认 ~/.cache/spext-eval，可以用环境变量 SPEXT_EVAL_HOME 改。
"""

from __future__ import annotations

import json
import os
from pathlib import Path

EVAL_DIR = Path(__file__).resolve().parent
WORK = Path(os.environ.get("SPEXT_EVAL_HOME", Path.home() / ".cache" / "spext-eval"))
MODELS_DIR = WORK / "models"
DATA_DIR = WORK / "data"
RUNS_DIR = WORK / "runs"
CLI = Path(os.environ.get("TRANSCRIBE_CLI", WORK / "transcribe.cpp" / "build" / "bin" / "transcribe-cli"))
RESULTS_DIR = EVAL_DIR / "results"


def load_models() -> list[dict]:
    with open(EVAL_DIR / "models.json", encoding="utf-8") as f:
        return json.load(f)["models"]


def read_jsonl(path: Path) -> list[dict]:
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def write_jsonl(path: Path, rows: list[dict]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
