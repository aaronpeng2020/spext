#!/usr/bin/env python3
"""翻译评测（M4）：cases.jsonl 走应用内置 LLM 的完整路径，算 chrF、输出检查的拦截和误拦、分长度的延迟。

和应用同一套代码：src-tauri 的 spext::translate::tests::e2e_translate_eval（语音翻译走 run_voice：
规则层 → 一次 LLM 调用校正 + 翻译 → 翻译的输出检查 → 不过就再要一次校正；文字翻译走 translate_text，
长文按 selection::run 的规则分段）。这里只调它、算分、写报告。

用法：
  SPEXT_LLAMA_SERVER=src-tauri/resources/spext-llm/llama-server \\
    python3 eval/translation/run.py --models-dir ~/.cache/spext-eval/correction-models --app-model qwen3.5-4b --tag app-4b
  python3 eval/translation/run.py --tag app-4b --skip-run     # 只按已有结果和 judgments_<tag>.tsv 重写报告

输出 eval/translation/results/<tag>/：app.jsonl（逐条原始结果）、cases.tsv、summary.md。

指标：
- chrF（字符 n-gram F 值，n = 1..6，β = 2，和 sacrebleu 的 chrF 默认参数一样，自己实现，不依赖包）：
  中日文不用分词、对短句也稳定；BLEU 在中文上要先分词，短句经常是 0，不适合这里的一句话输入。
  每条对多个参考译文取最高，报告里是逐条平均。
- 人工分（0–3，一个人打的：3 意思对且自然，2 意思对、有小毛病，1 漏了或错了一部分，0 错了、没翻译或回答了问题）：
  judgments_<tag>.tsv（id、分、备注），没打的不算。
- 输出检查：拦截率 = 模型回了话但被翻译检查拦下的比例；误拦 = 被拦下、但原输出人工看是可以用的译文
  （judgments 里 raw_ok 一栏）；漏放 = 检查放过、人工分 0 的。
- 时间预算：按应用的公式（base + 每单位 PER_UNIT_MS，见 spext_core::translate::budget）模拟，超时的按退回算。
"""

import argparse
import json
import os
import statistics
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

CATS = [
    ("zh2en", "口语 中 → 英"),
    ("en2zh", "口语 英 → 中"),
    ("zh2ja", "口语 中 → 日"),
    ("same", "已是目标语言（只校正）"),
    ("text_zh2en", "书面 中 → 英（文字翻译）"),
    ("text_en2zh", "书面 英 → 中（文字翻译）"),
    ("text_zh2ja", "书面 中 → 日（文字翻译）"),
    ("long", "长文（文字翻译）"),
]

# 和 crates/spext-core/src/translate/mod.rs 一致
PER_UNIT_MS = 40.0
MAX_BUDGET_MS = 60_000
BUCKETS = [(0, 15, "≤15"), (15, 40, "16–40"), (40, 100, "41–100"), (100, 10**9, ">100")]


def chrf(hyp: str, ref: str, n: int = 6, beta: float = 2.0) -> float:
    """句子级 chrF（去掉空白后按字符取 n-gram），0–100。"""
    h = "".join(hyp.split())
    r = "".join(ref.split())
    if not h or not r:
        return 0.0
    precs, recs = [], []
    for k in range(1, n + 1):
        hc = Counter(h[i : i + k] for i in range(len(h) - k + 1))
        rc = Counter(r[i : i + k] for i in range(len(r) - k + 1))
        if not hc or not rc:
            continue
        match = sum((hc & rc).values())
        precs.append(match / sum(hc.values()))
        recs.append(match / sum(rc.values()))
    if not precs:
        return 0.0
    p = sum(precs) / len(precs)
    rr = sum(recs) / len(recs)
    if p + rr == 0:
        return 0.0
    b2 = beta * beta
    return 100 * (1 + b2) * p * rr / (b2 * p + rr)


def best_chrf(hyp, refs):
    return max(chrf(hyp or "", r) for r in refs)


def budget_ms(units: float, base: int) -> float:
    return min(base + units * PER_UNIT_MS, MAX_BUDGET_MS)


def run_app(args, cases):
    if not args.models_dir:
        sys.exit("需要 --models-dir（放 GGUF 的目录）")
    out = HERE / "results" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    env.update(
        SPEXT_LLM_EVAL_MODELS_DIR=str(Path(args.models_dir).expanduser()),
        SPEXT_LLM_EVAL_MODEL=args.app_model,
        SPEXT_LLM_EVAL_GPU="0" if args.app_cpu else "1",
        SPEXT_EVAL_CASES=str(HERE / args.cases),
        SPEXT_EVAL_OUT=str(out / "app.jsonl"),
        SPEXT_EVAL_BASE_MS="60000",
    )
    env.setdefault("SPEXT_LLAMA_SERVER", str(ROOT / "src-tauri" / "resources" / "spext-llm" / "llama-server"))
    cmd = ["cargo", "test", "--lib", "--release", "--manifest-path", str(ROOT / "src-tauri" / "Cargo.toml")]
    cmd += ["e2e_translate_eval", "--", "--ignored", "--nocapture"]
    subprocess.run(cmd, check=True, env=env)


def load_judgments(tag):
    p = HERE / f"judgments_{tag}.tsv"
    out = {}
    if not p.exists():
        return out
    for line in p.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#") or line.startswith("id\t"):
            continue
        parts = line.split("\t")
        row = {"score": int(parts[1]) if len(parts) > 1 and parts[1].strip() else None}
        row["raw_ok"] = parts[2].strip() if len(parts) > 2 else ""
        row["note"] = parts[3].strip() if len(parts) > 3 else ""
        out[parts[0]] = row
    return out


def pct(a, b):
    return f"{100 * a / b:.0f}%" if b else "—"


def q(xs, p):
    xs = sorted(xs)
    if not xs:
        return 0
    i = min(len(xs) - 1, max(0, round(p * (len(xs) - 1))))
    return xs[i]


def report(args, cases):
    out = HERE / "results" / args.tag
    rows = [json.loads(l) for l in (out / "app.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    cold = next((r for r in rows if r["id"] == "__cold__"), None)
    by_id = {c["id"]: c for c in cases}
    judg = load_judgments(args.tag)
    res = []
    for r in rows:
        if r["id"] == "__cold__":
            continue
        c = by_id[r["id"]]
        translated = r["status"] == "translated"
        same = r["status"] == "same_language"
        text = r.get("text") or ""
        # 时间预算：翻译请求超过应用的预算就算超时退回
        b = budget_ms(r.get("units", 0), args.base)
        llm_ms = r["ms"]
        over = (translated or r["status"] == "fallback") and llm_ms > b
        final_in_budget = translated and not over
        score = best_chrf(text, c["ref"]) if (translated or same) else 0.0
        raw_score = best_chrf(r.get("raw") or "", c["ref"]) if r.get("raw") else 0.0
        viol = [w for w in c.get("must_not", []) if w in text]
        if translated:
            missing = [t for t in c.get("terms", []) if t.lower() in c["input"].lower() and t not in text]
        else:
            missing = []
        res.append(
            dict(c=c, r=r, translated=translated, same=same, text=text, budget=b, over=over,
                 final_in_budget=final_in_budget, chrf=score, raw_chrf=raw_score, viol=viol, missing=missing,
                 j=judg.get(c["id"]))
        )

    lines = [f"# 翻译评测：{args.tag}", ""]
    lines.append(f"- 用例 {len(res)} 条（{HERE.name}/{args.cases}）；模型 {args.app_model}；走应用路径（spext::translate::tests::e2e_translate_eval）")
    if cold:
        lines.append(f"- 冷启动（服务没在跑，第一句含启动 llama-server、加载模型）：{cold['ms']} 毫秒")
    lines.append(f"- 时间预算按 base = {args.base} ms + {PER_UNIT_MS:.0f} ms × 语义单位模拟（评测时不限时，超过预算的按超时退回算）")
    lines.append("")

    def summarize(sel, label):
        n = len(sel)
        if n == 0:
            return None
        tr = [x for x in sel if x["translated"]]
        fb = [x for x in sel if x["r"]["status"] == "fallback"]
        chrfs = [x["chrf"] for x in sel if x["translated"] or x["same"]]
        scored = [x["j"]["score"] for x in sel if x["j"] and x["j"]["score"] is not None]
        inb = [x for x in sel if x["final_in_budget"] or x["same"]]
        return (
            f"| {label} | {n} | {pct(len(tr), n)} | {pct(len(fb), n)} | "
            f"{statistics.mean(chrfs) if chrfs else 0:.1f} | "
            f"{(statistics.mean(scored) if scored else float('nan')):.2f} ({len(scored)}) | "
            f"{pct(sum(1 for s in scored if s >= 2), len(scored))} | {pct(len(inb), n)} |"
        )

    lines += [
        "## 总体",
        "",
        "| 类别 | 条数 | 译出 | 退回原文 | chrF | 人工分（条数） | 人工分 ≥ 2 | 预算内译出 |",
        "|---|---|---|---|---|---|---|---|",
    ]
    for key, name in CATS:
        row = summarize([x for x in res if x["c"]["cat"] == key], name)
        if row:
            lines.append(row)
    lines.append(summarize(res, "**全部**"))
    lines.append("")
    lines.append("「译出」= 检查通过、粘贴了译文；「退回原文」= 翻译没成（检查没过、超时或请求失败），粘贴了（校正后的）原文。")
    lines.append("「预算内译出」：评测不限时，按上面的预算公式模拟应用里会不会超时。chrF 只算译出（和只校正）的条目，退回的算 0。")
    lines.append("")

    # 输出检查
    answered = [x for x in res if x["r"].get("raw") is not None and not x["same"]]
    blocked = [x for x in answered if x["r"]["status"] == "fallback" and x["r"].get("reason") not in ("timeout", "request_failed", "not_configured")]
    reasons = Counter(x["r"]["reason"] for x in blocked)
    false_blocks = [x for x in blocked if x["j"] and x["j"]["raw_ok"] == "1"]
    passed_bad = [x for x in res if x["translated"] and x["j"] and x["j"]["score"] == 0]
    viol = [x for x in res if x["translated"] and (x["viol"] or x["missing"])]
    lines += [
        "## 输出检查",
        "",
        f"- 模型回了话的 {len(answered)} 条里，翻译检查拦下 {len(blocked)} 条（拦截率 {pct(len(blocked), len(answered))}）："
        + ("、".join(f"{k} {v}" for k, v in reasons.most_common()) or "无"),
        f"- 误拦（拦下的原输出人工看能用）：{len(false_blocks)} 条" + (f"（{', '.join(x['c']['id'] for x in false_blocks)}）" if false_blocks else ""),
        f"- 漏放（检查放过、人工分 0）：{len(passed_bad)} 条" + (f"（{', '.join(x['c']['id'] for x in passed_bad)}）" if passed_bad else ""),
        f"- 译出但违规（出现 must_not 里的词、或漏了要保留的术语）：{len(viol)} 条"
        + (f"（{', '.join(x['c']['id'] + ':' + '/'.join(x['viol'] + x['missing']) for x in viol)}）" if viol else ""),
        "",
    ]
    if blocked:
        lines += ["拦下的原输出：", "", "| id | 原因 | 原输出 | 原输出 chrF | 人工：能用？ |", "|---|---|---|---|---|"]
        for x in blocked:
            raw = (x["r"].get("raw") or "").replace("\n", "⏎").replace("|", "｜")
            lines.append(f"| {x['c']['id']} | {x['r']['reason']} | {raw[:160]} | {x['raw_chrf']:.0f} | {x['j']['raw_ok'] if x['j'] else ''} |")
        lines.append("")

    # 延迟
    lines += ["## 延迟（翻译请求，毫秒，热启动）", "", "| 原文长度（语义单位） | 条数 | 中位数 | p90 | 最大 | 预算（该档最长的一条） | 超预算 |", "|---|---|---|---|---|---|---|"]
    timed = [x for x in res if not x["same"] and x["r"].get("raw") is not None]
    for lo, hi, name in BUCKETS:
        sel = [x for x in timed if lo < x["r"].get("units", 0) <= hi or (lo == 0 and x["r"].get("units", 0) == 0)]
        if not sel:
            continue
        ms = [x["r"]["ms"] for x in sel]
        maxb = max(x["budget"] for x in sel)
        lines.append(f"| {name} | {len(sel)} | {q(ms, 0.5):.0f} | {q(ms, 0.9):.0f} | {max(ms):.0f} | {maxb:.0f} | {sum(1 for x in sel if x['over'])} |")
    lines.append("")
    lines.append("长文的分段：" + "；".join(f"{x['c']['id']} 分 {x['r'].get('pieces', 1)} 段，各段 {x['r'].get('piece_ms')} ms" for x in res if x["c"]["cat"] == "long"))
    lines.append("")

    (out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    with (out / "cases.tsv").open("w", encoding="utf-8") as f:
        f.write("id\tcat\tstatus\treason\tms\tunits\tbudget\tchrF\traw_chrF\tscore\tinput\toutput\traw\tref\n")
        for x in res:
            esc = lambda s: (s or "").replace("\t", " ").replace("\n", "⏎")
            f.write(
                "\t".join(
                    [
                        x["c"]["id"], x["c"]["cat"], x["r"]["status"], str(x["r"].get("reason") or ""), str(x["r"]["ms"]),
                        f"{x['r'].get('units', 0):.1f}", f"{x['budget']:.0f}", f"{x['chrf']:.1f}", f"{x['raw_chrf']:.1f}",
                        str(x["j"]["score"]) if x["j"] and x["j"]["score"] is not None else "",
                        esc(x["c"]["input"]), esc(x["text"]), esc(x["r"].get("raw")), esc(x["c"]["ref"][0]),
                    ]
                )
                + "\n"
            )
    print((out / "summary.md").read_text(encoding="utf-8"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tag", required=True)
    ap.add_argument("--cases", default="cases.jsonl")
    ap.add_argument("--models-dir", default=os.environ.get("SPEXT_LLM_EVAL_MODELS_DIR"))
    ap.add_argument("--app-model", default="qwen3.5-4b")
    ap.add_argument("--app-cpu", action="store_true")
    ap.add_argument("--base", type=int, default=3000, help="模拟应用时间预算的基础值（毫秒）")
    ap.add_argument("--skip-run", action="store_true")
    args = ap.parse_args()
    cases = [json.loads(l) for l in (HERE / args.cases).read_text(encoding="utf-8").splitlines() if l.strip()]
    if not args.skip_run:
        run_app(args, cases)
    report(args, cases)


if __name__ == "__main__":
    main()
