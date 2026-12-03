#!/usr/bin/env python3
"""把主人录的个人评测集音频和 sentences.md 对上，写出 manifest.jsonl。

用法：
    python eval/personal/make_manifest.py --device mac
    python eval/personal/make_manifest.py --audio-dir /path/to/recordings --device iphone

录音文件名是句子编号（T01.wav、H03.m4a……），格式不限，会用 ffmpeg 转成
16kHz 单声道 16bit wav，放到 <audio-dir>/wav16k/ 下。
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import DATA_DIR, write_jsonl  # noqa: E402

SENTENCES = Path(__file__).resolve().parent / "sentences.md"
ROW = re.compile(r"^\|\s*([A-Z]\d{2})\s*\|")
AUDIO_EXT = {".wav", ".m4a", ".mp3", ".aac", ".flac", ".ogg", ".caf", ".aiff", ".webm"}


def parse_sentences(path: Path = SENTENCES) -> list[dict]:
    out = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not ROW.match(line):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        sid, cat, text, kw, final = (cells + [""] * 5)[:5]
        out.append({
            "id": sid,
            "category": cat,
            "ref": text,
            "keywords": [k.strip() for k in kw.split(";") if k.strip()],
            "final": final,
        })
    return out


def duration_s(wav: Path) -> float:
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "json", str(wav)],
        capture_output=True, text=True, check=True)
    return float(json.loads(r.stdout)["format"]["duration"])


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--device", default="mac", help="录音设备名，用来区分目录和结果，如 mac、win、iphone")
    ap.add_argument("--audio-dir", type=Path, help="录音所在目录，默认 $SPEXT_EVAL_HOME/data/personal/<device>")
    args = ap.parse_args()

    audio_dir = args.audio_dir or DATA_DIR / "personal" / args.device
    if not audio_dir.is_dir():
        print(f"找不到录音目录：{audio_dir}", file=sys.stderr)
        return 1
    files = {p.stem.upper(): p for p in audio_dir.iterdir() if p.suffix.lower() in AUDIO_EXT}
    out_wav = audio_dir / "wav16k"
    out_wav.mkdir(exist_ok=True)

    sentences = parse_sentences()
    manifest, missing = [], []
    for s in sentences:
        src = files.get(s["id"])
        if src is None:
            missing.append(s["id"])
            continue
        dst = out_wav / f"{s['id']}.wav"
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(src), "-ac", "1", "-ar", "16000",
                        "-c:a", "pcm_s16le", str(dst)], check=True)
        manifest.append({
            "id": s["id"],
            "wav": str(dst),
            "ref": s["ref"],
            "duration": round(duration_s(dst), 3),
            "category": s["category"],
            "keywords": s["keywords"],
            "final": s["final"],
        })

    write_jsonl(audio_dir / "manifest.jsonl", manifest)
    print(f"清单 {len(sentences)} 句，找到录音 {len(manifest)} 句 -> {audio_dir / 'manifest.jsonl'}")
    if missing:
        print(f"缺 {len(missing)} 句：{' '.join(missing)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
