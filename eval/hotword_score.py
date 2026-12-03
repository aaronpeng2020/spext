#!/usr/bin/env python3
"""M2 热词实验的算分：同一批音频，不传热词 vs 传 N 个热词，比较整体错误率和热词的命中、误插。

用法（先用 run_asr.py 各跑一遍，--set 名字形如 m2-hot-<列表名>，m2-hot-none 是不传热词的）：
    python eval/hotword_score.py --manifest ~/.cache/spext-eval/data/ascend/manifest.jsonl \
        --lists related_10=/path/hot_related_10.txt related_20=... --models qwen3-asr-1.7b qwen3-asr-0.6b

对每个热词表 L、每个模型：
- MER：和 score.py 一样的归一化（去口头禅），字 / 英文词级的编辑距离；
- 命中：参考文本里出现的 L 中的词，识别结果里也出现了几次（按条计，取两边次数的较小值）；
- 误插：识别结果里出现、但参考文本里没有（或更少）的 L 中的词的次数；
- 念词表：小模型有时把热词表原样念出来。应用会按 Handy 的 echoes_vocabulary 丢掉这种结果，
  这里照同样的规则把它当成空结果算（所以算进 MER），另外单列条数；
- 同一个词表也拿来量「不传热词」那次的识别结果，差值就是热词带来的变化。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

from common import RUNS_DIR, read_jsonl
from textnorm import edit_ops, normalize


def count(tokens: list[str], term: list[str]) -> int:
    n, k = 0, len(term)
    for i in range(len(tokens) - k + 1):
        if tokens[i : i + k] == term:
            n += 1
    return n


def echoes(text: str, vocabulary: list[str]) -> bool:
    """和应用里 Handy 的 echoes_vocabulary（managers/transcription.rs）同一个判断：
    按词表顺序找到 3 个以上的词、而且几乎占满整句，就当模型把词表念出来了，应用会丢掉这次结果。"""
    split = lambda s: [w.lower() for w in re.split(r"[^\w]+", s) if w]
    said = split(text)
    at = found = covered = 0
    for term in map(split, vocabulary):
        if not term:
            continue
        for i in range(at, len(said) - len(term) + 1):
            if said[i : i + len(term)] == term:
                at, found, covered = i + len(term), found + 1, covered + len(term)
                break
    return found >= 3 and covered * 4 >= len(said) * 3


def score(manifest: list[dict], hyps: dict[str, str], terms: list[list[str]], words: list[str] | None = None) -> dict:
    err = tot = hit = ref_n = ins = dropped = 0
    for m in manifest:
        ref = normalize(m["ref"], True)
        text = hyps.get(m["id"], "")
        if words and echoes(text, words):
            text, dropped = "", dropped + 1
        hyp = normalize(text, True)
        S, D, I = edit_ops(ref, hyp)
        err += S + D + I
        tot += len(ref)
        for t in terms:
            r, h = count(ref, t), count(hyp, t)
            ref_n += r
            hit += min(r, h)
            ins += max(0, h - r)
    return {
        "mer": err / max(tot, 1),
        "hit": hit,
        "ref": ref_n,
        "ins": ins,
        "dropped": dropped,
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True, type=Path)
    ap.add_argument("--lists", nargs="+", required=True, help="名字=热词文件（一行一个）")
    ap.add_argument("--models", nargs="+", required=True)
    ap.add_argument("--lang", default="zh")
    args = ap.parse_args()

    manifest = read_jsonl(args.manifest)
    lines = ["| 模型 | 热词表 | 词数 | MER 不传 → 传 | 参考里出现 | 命中 不传 → 传 | 误插 不传 → 传 | 念词表被丢掉 | 耗时 不传 → 传 |", "|---|---|---|---|---|---|---|---|---|"]
    out = []
    for model in args.models:
        tag = f"{model}__{args.lang}"

        def load(set_name: str) -> tuple[dict[str, str], float]:
            rows = read_jsonl(RUNS_DIR / set_name / f"{tag}.jsonl")
            meta_p = RUNS_DIR / set_name / f"{tag}.meta.json"
            meta = json.loads(meta_p.read_text(encoding="utf-8")) if meta_p.exists() else {}
            return {r["id"]: r.get("hyp") or "" for r in rows}, float(meta.get("process_wall_s") or 0)

        base, base_s = load("m2-hot-none")
        for spec in args.lists:
            name, path = spec.split("=", 1)
            words = [w.strip() for w in Path(path).read_text(encoding="utf-8").splitlines() if w.strip()]
            terms = [t for t in (normalize(w) for w in words) if t]
            with_hot, hot_s = load(f"m2-hot-{name}")
            a, b = score(manifest, base, terms), score(manifest, with_hot, terms, words)
            out.append({"model": model, "list": name, "words": len(words), "none": a, "hot": b})
            lines.append(
                f"| {model} | {name} | {len(words)} | {a['mer']:.2%} → {b['mer']:.2%} | {a['ref']} | "
                f"{a['hit']} → {b['hit']} | {a['ins']} → {b['ins']} | {b['dropped']} | {base_s:.1f}s → {hot_s:.1f}s |"
            )
    print("\n".join(lines))
    print(json.dumps(out, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
