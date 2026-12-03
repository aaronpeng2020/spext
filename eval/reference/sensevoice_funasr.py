#!/usr/bin/env python3
"""对照实验：用官方 FunASR（PyTorch）跑 SenseVoice Small，检查 transcribe.cpp 移植版的英文拼写问题
（majorjor、semestermester 这类重复）是模型本身的还是移植引入的。

需要单独的 venv（torch + funasr，约 1 GB），模型从 HuggingFace 下载（FunAudioLLM/SenseVoiceSmall，约 900 MB）：
    python3 -m venv ~/.cache/spext-eval/venv-ref
    ~/.cache/spext-eval/venv-ref/bin/pip install torch torchaudio funasr
    ~/.cache/spext-eval/venv-ref/bin/python eval/reference/sensevoice_funasr.py \
        --manifest ~/.cache/spext-eval/data/ascend/manifest.jsonl --set ascend --lang auto

结果写到 $SPEXT_EVAL_HOME/runs/<set>/sensevoice-funasr__<lang>.jsonl，格式和 run_asr.py 一样，
直接用 score.py 算分（score.py 会把它当成一个额外的「模型」）。
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import RUNS_DIR, read_jsonl, write_jsonl  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True, type=Path)
    ap.add_argument("--set", required=True)
    ap.add_argument("--lang", default="auto")
    ap.add_argument("--device", default="cpu")
    args = ap.parse_args()

    os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
    from funasr import AutoModel
    from funasr.utils.postprocess_utils import rich_transcription_postprocess

    t0 = time.time()
    model = AutoModel(model="FunAudioLLM/SenseVoiceSmall", hub="hf", device=args.device, disable_update=True)
    load_ms = (time.time() - t0) * 1000

    rows = []
    for m in read_jsonl(args.manifest):
        t = time.time()
        res = model.generate(input=m["wav"], language=args.lang, use_itn=True, batch_size_s=60)
        dt = (time.time() - t) * 1000
        rows.append({"id": m["id"], "hyp": rich_transcription_postprocess(res[0]["text"]),
                     "mel_ms": 0, "encode_ms": dt, "decode_ms": 0, "error": None})

    out = RUNS_DIR / args.set
    tag = f"sensevoice-funasr__{args.lang}"
    write_jsonl(out / f"{tag}.jsonl", rows)
    (out / f"{tag}.meta.json").write_text(json.dumps({
        "tag": tag, "model": "sensevoice-funasr", "lang": args.lang, "status": "ok",
        "load_ms": load_ms, "note": f"FunASR PyTorch reference on {args.device}",
    }, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"写出 {len(rows)} 条 -> {out / (tag + '.jsonl')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
