#!/usr/bin/env python3
"""下载 ASCEND 测试集并挑出句内中英混说的短句，写成 16kHz 单声道 wav + manifest。

数据集：CAiRE/ASCEND（https://huggingface.co/datasets/CAiRE/ASCEND），CC BY-SA 4.0。
香港科技大学录制的普通话-英语自然对话，test 集 1315 条，其中标注为 mixed 的 373 条。

挑选规则（固定、可复现，不随机）：
  1. language == "mixed"
  2. 时长 1.5～12 秒（输入法场景的短句）
  3. 至少 3 个汉字、至少 1 个英文单词（真正的句内混说）
  4. 不含 [UNK] 之类的标注符号
  5. 符合条件的按 id 排序后等间隔取 N 条（默认 200），覆盖全部 4 个会话和话题

输出：$SPEXT_EVAL_HOME/data/ascend/wav/*.wav 和 manifest.jsonl
      （每行 id / wav / ref / duration / session / topic）
"""

from __future__ import annotations

import argparse
import io
import re
import subprocess
import sys

from common import DATA_DIR, write_jsonl

URL = "https://huggingface.co/datasets/CAiRE/ASCEND/resolve/main/main/test-00000-of-00001.parquet"
CJK = re.compile(r"[一-鿿]")
EN_WORD = re.compile(r"[A-Za-z]+")


def eligible(r: dict) -> bool:
    s = r["transcription"]
    return (
        r["language"] == "mixed"
        and 1.5 <= r["duration"] <= 12.0
        and len(CJK.findall(s)) >= 3
        and len(EN_WORD.findall(s)) >= 1
        and "[" not in s
    )


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("-n", type=int, default=200, help="取多少条（默认 200）")
    args = ap.parse_args()

    import pyarrow.parquet as pq
    import soundfile as sf

    out = DATA_DIR / "ascend"
    wav_dir = out / "wav"
    wav_dir.mkdir(parents=True, exist_ok=True)
    parquet = out / "test.parquet"
    if not parquet.exists():
        print(f"下载 {URL}（约 106 MB）")
        tmp = parquet.with_suffix(".part")
        subprocess.run(["curl", "-fL", "--retry", "3", "-o", str(tmp), URL], check=True)
        tmp.rename(parquet)

    rows = pq.read_table(parquet).to_pylist()
    cand = sorted((r for r in rows if eligible(r)), key=lambda r: r["id"])
    n = min(args.n, len(cand))
    picked = [cand[round(i * (len(cand) - 1) / max(n - 1, 1))] for i in range(n)]
    print(f"test 集 {len(rows)} 条，符合条件 {len(cand)} 条，取 {n} 条")

    manifest = []
    for r in picked:
        data, sr = sf.read(io.BytesIO(r["audio"]["bytes"]), dtype="int16")
        if sr != 16000 or data.ndim != 1:
            print(f"跳过非 16k 单声道：{r['id']}", file=sys.stderr)
            continue
        wav = wav_dir / f"ascend_{r['id']}.wav"
        sf.write(wav, data, 16000, subtype="PCM_16")
        manifest.append(
            {
                "id": f"ascend_{r['id']}",
                "wav": str(wav),
                "ref": r["transcription"],
                "duration": round(len(data) / 16000, 3),
                "session": r["session_id"],
                "topic": r["topic"],
            }
        )
    write_jsonl(out / "manifest.jsonl", manifest)
    total = sum(m["duration"] for m in manifest)
    print(f"写出 {len(manifest)} 条，共 {total / 60:.1f} 分钟 -> {out / 'manifest.jsonl'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
