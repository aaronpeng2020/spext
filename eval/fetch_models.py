#!/usr/bin/env python3
"""下载 models.json 里的 GGUF 模型到 $SPEXT_EVAL_HOME/models。

用法：
    python eval/fetch_models.py                 # 全部
    python eval/fetch_models.py sensevoice-small qwen3-asr-0.6b
    python eval/fetch_models.py --list
下载前会检查剩余磁盘空间（至少留 20GB）。已存在且大小合理的文件会跳过。
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys

from common import MODELS_DIR, load_models

MIN_FREE_GB = 20


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("keys", nargs="*", help="只下载这些模型（models.json 里的 key）")
    ap.add_argument("--list", action="store_true")
    args = ap.parse_args()

    models = load_models()
    if args.list:
        for m in models:
            print(f"{m['key']:<24} {m['size_mb']:>6} MB  {m['url']}")
        return 0
    if args.keys:
        unknown = set(args.keys) - {m["key"] for m in models}
        if unknown:
            print(f"未知模型：{', '.join(sorted(unknown))}", file=sys.stderr)
            return 2
        models = [m for m in models if m["key"] in args.keys]

    MODELS_DIR.mkdir(parents=True, exist_ok=True)
    need_mb = sum(m["size_mb"] for m in models)
    free_gb = shutil.disk_usage(MODELS_DIR).free / 1e9
    print(f"计划下载 {need_mb / 1000:.1f} GB，剩余磁盘 {free_gb:.0f} GB")
    if free_gb - need_mb / 1000 < MIN_FREE_GB:
        print(f"磁盘不够：下载后剩余会少于 {MIN_FREE_GB} GB", file=sys.stderr)
        return 1

    for m in models:
        dst = MODELS_DIR / m["file"]
        if dst.exists() and dst.stat().st_size > m["size_mb"] * 0.7e6:
            print(f"已存在，跳过：{dst}")
            continue
        print(f"下载 {m['name']} -> {dst}")
        tmp = dst.with_suffix(".part")
        # curl 支持断点续传（-C -），比 urllib 稳
        r = subprocess.run(["curl", "-fL", "-C", "-", "--retry", "3", "-o", str(tmp), m["url"]])
        if r.returncode != 0:
            print(f"下载失败：{m['url']}", file=sys.stderr)
            return 1
        tmp.rename(dst)
    return 0


if __name__ == "__main__":
    sys.exit(main())
