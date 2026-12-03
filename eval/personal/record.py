#!/usr/bin/env python3
"""逐句录个人评测集（macOS，用 ffmpeg 的 avfoundation 录默认麦克风）。

用法：
    python eval/personal/record.py                  # 从头录
    python eval/personal/record.py --from H01       # 从某句开始
    python eval/personal/record.py --only S04 T07   # 只录这几句（重录）
    python eval/personal/record.py --list-mics      # 列出麦克风
    python eval/personal/record.py --mic 1          # 用第 1 号麦克风

每句：显示文本 -> 回车开始 -> 读 -> 回车停止。输入 s 回车跳过，q 回车退出。
已经录过的句子默认跳过（加 --overwrite 重录全部）。
第一次运行时 macOS 会弹窗要终端的麦克风权限，允许即可。
"""

from __future__ import annotations

import argparse
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import DATA_DIR  # noqa: E402
from make_manifest import parse_sentences  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--device", default="mac", help="设备名，决定存到哪个目录")
    ap.add_argument("--mic", default="0", help="avfoundation 音频设备编号（--list-mics 查看）")
    ap.add_argument("--from", dest="start", help="从这个编号开始")
    ap.add_argument("--only", nargs="*", help="只录这些编号")
    ap.add_argument("--overwrite", action="store_true")
    ap.add_argument("--list-mics", action="store_true")
    args = ap.parse_args()

    if args.list_mics:
        r = subprocess.run(["ffmpeg", "-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""],
                           capture_output=True, text=True)
        print(r.stderr)
        return 0

    out = DATA_DIR / "personal" / args.device
    out.mkdir(parents=True, exist_ok=True)
    sentences = parse_sentences()
    if args.only:
        want = {x.upper() for x in args.only}
        sentences = [s for s in sentences if s["id"] in want]
    elif args.start:
        ids = [s["id"] for s in sentences]
        sentences = sentences[ids.index(args.start.upper()):]

    print(f"录音保存到 {out}\n")
    for i, s in enumerate(sentences, 1):
        wav = out / f"{s['id']}.wav"
        if wav.exists() and not args.overwrite and not args.only:
            continue
        print(f"[{i}/{len(sentences)}] {s['id']}（{s['category']}）")
        print(f"\n    {s['ref']}\n")
        cmd = input("回车开始录（s 跳过，q 退出）：").strip().lower()
        if cmd == "q":
            break
        if cmd == "s":
            continue
        p = subprocess.Popen(
            ["ffmpeg", "-v", "error", "-y", "-f", "avfoundation", "-i", f":{args.mic}",
             "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(wav)],
            stdin=subprocess.PIPE)
        t0 = time.time()
        input("● 录音中……读完按回车停止")
        time.sleep(0.4)  # 多录一点尾音
        p.communicate(b"q")
        print(f"  已保存 {wav.name}（{time.time() - t0:.1f}s）\n")
    print("完成。下一步：python eval/personal/make_manifest.py --device", args.device)
    return 0


if __name__ == "__main__":
    sys.exit(main())
