#!/usr/bin/env python3
"""用 transcribe.cpp 的 transcribe-cli 逐个模型跑一个 manifest，记录识别结果和资源占用。

每个「模型 × 语言设置」起一个独立进程（一次只加载一个模型），用 --batch 模式：
模型只加载一次，然后逐条识别。用 /usr/bin/time -l 取进程的峰值内存。

用法：
    python eval/run_asr.py --manifest ~/.cache/spext-eval/data/ascend/manifest.jsonl \
        --set ascend --models sensevoice-small qwen3-asr-0.6b --langs auto zh

输出（在 $SPEXT_EVAL_HOME/runs/<set>/ 下）：
    <model>__<lang>.jsonl       每条一行：id、hyp、mel/encode/decode 毫秒、error
    <model>__<lang>.meta.json   加载耗时、进程总耗时、峰值内存、命令行
    <model>__<lang>.stderr.log  原始日志
"""

from __future__ import annotations

import argparse
import json
import platform
import re
import subprocess
import sys
import time
from pathlib import Path

from common import CLI, MODELS_DIR, RUNS_DIR, load_models, read_jsonl, write_jsonl


def parse_time_l(stderr: str) -> dict:
    """解析 macOS /usr/bin/time -l 的输出。"""
    out = {}
    m = re.search(r"^\s*(\d+)\s+maximum resident set size", stderr, re.M)
    if m:
        out["max_rss_mb"] = round(int(m.group(1)) / 2**20, 1)
    m = re.search(r"^\s*(\d+)\s+peak memory footprint", stderr, re.M)
    if m:
        out["peak_footprint_mb"] = round(int(m.group(1)) / 2**20, 1)
    m = re.search(r"^\s*([\d.]+) real", stderr, re.M)
    if m:
        out["process_wall_s"] = float(m.group(1))
    return out


def run_one(model: dict, lang: str, manifest: list[dict], out_dir: Path, extra: list[str]) -> dict:
    tag = f"{model['key']}__{lang}"
    gguf = MODELS_DIR / model["file"]
    if not gguf.exists():
        print(f"[{tag}] 模型文件不存在：{gguf}（先跑 fetch_models.py）", file=sys.stderr)
        return {"tag": tag, "status": "missing_model"}

    lst = out_dir / f"{tag}.list"
    lst.write_text("".join(m["wav"] + "\n" for m in manifest), encoding="utf-8")
    cmd = [str(CLI), "-q", "-m", str(gguf), "--batch", str(lst), "--batch-jsonl"]
    if lang != "auto":
        cmd += ["-l", lang]
    cmd += extra
    timer = ["/usr/bin/time", "-l"] if platform.system() == "Darwin" else ["/usr/bin/time", "-v"]

    print(f"[{tag}] 运行：{' '.join(cmd)}")
    t0 = time.time()
    p = subprocess.run(timer + cmd, capture_output=True, text=True, errors="replace")
    wall = time.time() - t0
    (out_dir / f"{tag}.stderr.log").write_text(p.stderr, encoding="utf-8")

    by_wav = {m["wav"]: m for m in manifest}
    rows, load_ms = [], None
    for line in p.stdout.splitlines():
        if not line.startswith("{"):
            continue
        try:
            j = json.loads(line)
        except json.JSONDecodeError:
            continue
        if j.get("type") == "batch_header":
            load_ms = j.get("load_ms")
            continue
        m = by_wav.get(j.get("file"))
        if m is None:
            continue
        rows.append(
            {
                "id": m["id"],
                "hyp": j.get("text", ""),
                "mel_ms": j.get("mel_ms"),
                "encode_ms": j.get("encode_ms"),
                "decode_ms": j.get("decode_ms"),
                "error": j.get("error"),
            }
        )
    write_jsonl(out_dir / f"{tag}.jsonl", rows)

    meta = {
        "tag": tag,
        "model": model["key"],
        "lang": lang,
        "cmd": cmd,
        "returncode": p.returncode,
        "status": "ok" if p.returncode == 0 and len(rows) == len(manifest) else "failed",
        "n_manifest": len(manifest),
        "n_results": len(rows),
        "n_errors": sum(1 for r in rows if r["error"]),
        "load_ms": load_ms,
        "harness_wall_s": round(wall, 2),
        **parse_time_l(p.stderr),
    }
    (out_dir / f"{tag}.meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[{tag}] {meta['status']}：{len(rows)}/{len(manifest)} 条，加载 {load_ms} ms，"
          f"峰值内存 {meta.get('peak_footprint_mb')} MB，总耗时 {wall:.1f}s")
    if meta["status"] != "ok":
        print(p.stderr[-2000:], file=sys.stderr)
    return meta


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True, type=Path)
    ap.add_argument("--set", required=True, help="结果目录名，如 ascend、personal")
    ap.add_argument("--models", nargs="*", help="models.json 里的 key，默认全部")
    ap.add_argument("--langs", nargs="*", default=["auto", "zh"], help="语言设置：auto 或语言代码")
    ap.add_argument("--extra", nargs=argparse.REMAINDER, default=[], help="原样传给 transcribe-cli 的参数")
    args = ap.parse_args()

    if not CLI.exists():
        print(f"找不到 transcribe-cli：{CLI}（先跑 eval/setup.sh）", file=sys.stderr)
        return 1
    manifest = read_jsonl(args.manifest)
    models = load_models()
    if args.models:
        models = [m for m in models if m["key"] in args.models]
    out_dir = RUNS_DIR / args.set
    out_dir.mkdir(parents=True, exist_ok=True)

    for m in models:
        for lang in args.langs:
            run_one(m, lang, manifest, out_dir, args.extra)
    return 0


if __name__ == "__main__":
    sys.exit(main())
