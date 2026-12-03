#!/usr/bin/env python3
"""给 run_asr.py 的结果算分，输出汇总表。

用法：
    python eval/score.py --manifest ~/.cache/spext-eval/data/ascend/manifest.jsonl --set ascend

读 $SPEXT_EVAL_HOME/runs/<set>/*.jsonl，写到仓库里的 eval/results/<set>/：
    summary.md     汇总表（可以直接贴进文档）
    summary.json   同样的数据
    <tag>.tsv      每条的参考文本、识别结果、错误数
"""

from __future__ import annotations

import argparse
import json
import random
import statistics
import sys
from pathlib import Path

from common import RESULTS_DIR, RUNS_DIR, load_models, read_jsonl
from textnorm import edit_ops, en_word_hits, normalize


def pct(x: float) -> str:
    return f"{x * 100:.1f}%"


def num(v, unit: str = "", nd: int = 0) -> str:
    return "-" if v is None else f"{v:.{nd}f}{unit}"


def quantile(xs: list[float], q: float) -> float:
    xs = sorted(xs)
    if not xs:
        return float("nan")
    k = (len(xs) - 1) * q
    lo, hi = int(k), min(int(k) + 1, len(xs) - 1)
    return xs[lo] + (xs[hi] - xs[lo]) * (k - lo)


def bootstrap_ci(errs: list[int], lens: list[int], n: int = 1000, seed: int = 0) -> tuple[float, float]:
    rng = random.Random(seed)
    idx = range(len(errs))
    vals = []
    for _ in range(n):
        s = [rng.choice(idx) for _ in idx]
        vals.append(sum(errs[i] for i in s) / max(sum(lens[i] for i in s), 1))
    vals.sort()
    return vals[int(0.025 * n)], vals[int(0.975 * n)]


def contains(seq: list[str], sub: list[str]) -> bool:
    n = len(sub)
    return n > 0 and any(seq[i:i + n] == sub for i in range(len(seq) - n + 1))


def score_tag(tag: str, manifest: dict[str, dict], run_dir: Path, out_dir: Path) -> dict | None:
    meta_p = run_dir / f"{tag}.meta.json"
    meta = json.loads(meta_p.read_text(encoding="utf-8")) if meta_p.exists() else {}
    rows = read_jsonl(run_dir / f"{tag}.jsonl")
    by_id = {r["id"]: r for r in rows}

    tot = {"raw": [0, 0], "nf": [0, 0]}
    err_nf, len_nf = [], []
    en_hit = en_tot = 0
    kw_hit = kw_tot = 0
    n_short = n_long = 0
    by_cat: dict[str, list[int]] = {}
    sent_err = 0
    compute_ms, durations = [], []
    lines = ["id\tduration\tref\thyp\tS\tD\tI\tref_len(去口头禅)"]
    for mid, m in manifest.items():
        r = by_id.get(mid, {"hyp": "", "error": "missing"})
        hyp = r.get("hyp") or ""
        for key, drop in (("raw", False), ("nf", True)):
            ref_t, hyp_t = normalize(m["ref"], drop), normalize(hyp, drop)
            S, D, I = edit_ops(ref_t, hyp_t)
            tot[key][0] += S + D + I
            tot[key][1] += len(ref_t)
            if drop:
                err_nf.append(S + D + I)
                len_nf.append(len(ref_t))
                h, t = en_word_hits(ref_t, hyp_t)
                en_hit += h
                en_tot += t
                sent_err += int(S + D + I > 0)
                n_short += int(len(hyp_t) < 0.5 * len(ref_t))
                n_long += int(len(hyp_t) > 1.5 * len(ref_t) + 2)
                if m.get("category"):
                    c = by_cat.setdefault(m["category"], [0, 0])
                    c[0] += S + D + I
                    c[1] += len(ref_t)
                for kw in m.get("keywords", []):
                    kw_tot += 1
                    kw_hit += int(contains(normalize(hyp), normalize(kw)))
                lines.append("\t".join(map(str, [mid, m["duration"], m["ref"], hyp.replace("\t", " "), S, D, I, len(ref_t)])))
        if r.get("encode_ms") is not None:
            c = (r.get("mel_ms") or 0) + (r.get("encode_ms") or 0) + (r.get("decode_ms") or 0)
            compute_ms.append(c)
            durations.append(m["duration"])

    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / f"{tag}.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")
    lo, hi = bootstrap_ci(err_nf, len_nf)
    first = compute_ms[0] if compute_ms else float("nan")
    return {
        "tag": tag,
        "model": meta.get("model", tag.split("__")[0]),
        "lang": meta.get("lang", tag.split("__")[-1]),
        "status": meta.get("status", "unknown"),
        "n": len(manifest),
        "n_errors": sum(1 for r in rows if r.get("error")),
        "mer_raw": tot["raw"][0] / max(tot["raw"][1], 1),
        "mer": tot["nf"][0] / max(tot["nf"][1], 1),
        "mer_ci95": [lo, hi],
        "ser": sent_err / max(len(manifest), 1),
        "en_word_recall": en_hit / max(en_tot, 1),
        "n_truncated": n_short,
        "n_hallucinated": n_long,
        "keyword_hit": kw_hit / kw_tot if kw_tot else None,
        "mer_by_category": {k: v[0] / max(v[1], 1) for k, v in by_cat.items()},
        "latency_ms_median": statistics.median(compute_ms) if compute_ms else None,
        "latency_ms_p90": quantile(compute_ms, 0.9) if compute_ms else None,
        "latency_ms_first": first,
        "rtf": sum(compute_ms) / 1000 / max(sum(durations), 1e-9) if compute_ms else None,
        "load_ms": meta.get("load_ms"),
        "peak_footprint_mb": meta.get("peak_footprint_mb"),
        "max_rss_mb": meta.get("max_rss_mb"),
        "process_wall_s": meta.get("process_wall_s"),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True, type=Path)
    ap.add_argument("--set", required=True)
    args = ap.parse_args()

    manifest = {m["id"]: m for m in read_jsonl(args.manifest)}
    run_dir = RUNS_DIR / args.set
    out_dir = RESULTS_DIR / args.set
    order = {m["key"]: i for i, m in enumerate(load_models())}
    names = {m["key"]: m["name"] for m in load_models()}
    tags = sorted(
        (p.name[: -len(".jsonl")] for p in run_dir.glob("*.jsonl")),
        key=lambda t: (order.get(t.split("__")[0], 99), t),
    )
    if not tags:
        print(f"{run_dir} 下没有结果，先跑 run_asr.py", file=sys.stderr)
        return 1

    res = [s for t in tags if (s := score_tag(t, manifest, run_dir, out_dir))]
    total_audio = sum(m["duration"] for m in manifest.values())
    (out_dir / "summary.json").write_text(
        json.dumps({"set": args.set, "n": len(manifest), "audio_s": round(total_audio, 1), "results": res},
                   ensure_ascii=False, indent=2), encoding="utf-8")

    has_kw = any(r["keyword_hit"] is not None for r in res)
    md = [
        f"数据：{args.set}，{len(manifest)} 条，共 {total_audio / 60:.1f} 分钟。",
        "",
        "| 模型 | 语言 | MER（去口头禅） | 95% 区间 | MER（原样） | 英文词召回 | 整句全对 | 严重漏字 / 多字 | 单条耗时中位 / P90 | 首条耗时 | RTF | 加载 | 峰值内存 |"
        + (" 关键词命中 |" if has_kw else ""),
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|" + ("---|" if has_kw else ""),
    ]
    for r in res:
        lat = (f"{r['latency_ms_median']:.0f} / {r['latency_ms_p90']:.0f} ms"
               if r["latency_ms_median"] is not None else "-")
        md.append(
            f"| {names.get(r['model'], r['model'])} | {r['lang']} | **{pct(r['mer'])}** | "
            f"{pct(r['mer_ci95'][0])}–{pct(r['mer_ci95'][1])} | {pct(r['mer_raw'])} | {pct(r['en_word_recall'])} | "
            f"{pct(1 - r['ser'])} | {r['n_truncated']} / {r['n_hallucinated']} | {lat} | {num(r['latency_ms_first'], ' ms')} | "
            f"{num(r['rtf'], '', 3)} | {num(r['load_ms'], ' ms')} | {num(r['peak_footprint_mb'], ' MB')} |"
            + (f" {pct(r['keyword_hit'])} |" if has_kw and r["keyword_hit"] is not None else (" - |" if has_kw else ""))
            if r["rtf"] is not None else
            f"| {names.get(r['model'], r['model'])} | {r['lang']} | 失败 | | | | | | | | | | |"
        )
    cats = sorted({c for r in res for c in r["mer_by_category"]})
    if cats:
        md += ["", "分类 MER（去口头禅）：", "", "| 模型 | 语言 | " + " | ".join(cats) + " |",
               "|---|---|" + "---|" * len(cats)]
        for r in res:
            md.append(f"| {names.get(r['model'], r['model'])} | {r['lang']} | "
                      + " | ".join(pct(r["mer_by_category"].get(c, float("nan"))) for c in cats) + " |")
    (out_dir / "summary.md").write_text("\n".join(md) + "\n", encoding="utf-8")
    print("\n".join(md))
    return 0


if __name__ == "__main__":
    sys.exit(main())
