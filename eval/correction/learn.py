#!/usr/bin/env python3
"""学习闭环的模拟评测（M2 工作包 2，设计见 docs/m2.md「评测」）。

src-tauri 的 spext::correction::tests::e2e_learning_eval 走应用的路径（规则层 → 直接替换 → 同音候选 → LLM）
和应用同一套学习代码（spext_core::lexicon::learn），这里只准备环境变量、算分、写报告：

1. 从空的改正对开始（只有 lexicon_base.json 的历史统计），测 homophone_cases.jsonl（N0）和 cases.jsonl（G0）。
2. 三轮训练（learning_cases.jsonl 里 24 条应改用例各 3 句同类句子，每轮一句）：系统输出和期望不同，模拟用户就改成期望。
   每轮之后测一遍（N1、N2、N3）；第 3 轮后再测 cases.jsonl（G3）。
3. 两轮否定（14 条反例各 2 句同类句子）：系统改错了，模拟用户就改回去。每轮之后测一遍（R1、R2）。
4. 收敛：第 1 轮的训练句再说一遍（C4），第 1 轮的反例句再说一遍（R3），各测一遍；最后再测 cases.jsonl（GEnd）。

用法：
  python3 eval/correction/learn.py --backend none --tag learn-rules-only
  SPEXT_LLAMA_SERVER=$PWD/src-tauri/resources/spext-llm/llama-server \
    python3 eval/correction/learn.py --backend app --app-model qwen3.5-4b --models-dir ~/.cache/spext-eval/llm --tag learn-4b

输出 eval/correction/results/<tag>/：summary.md、learn.jsonl（逐条原始结果）。
"""

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
from run import score  # noqa: E402

PHASES = ["N0", "N1", "N2", "N3", "R1", "R2", "C4", "R3"]
PHASE_NAMES = {
    "N0": "开始（空的改正对）",
    "N1": "改正 1 轮后",
    "N2": "改正 2 轮后",
    "N3": "改正 3 轮后",
    "R1": "否定 1 轮后",
    "R2": "否定 2 轮后",
    "C4": "再改正 1 轮后（第 1 轮训练句再说一遍）",
    "R3": "再否定 1 轮后（第 1 轮反例句再说一遍）",
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--backend", choices=["none", "app"], default="none")
    ap.add_argument("--app-model", default="qwen3.5-4b")
    ap.add_argument("--models-dir", default=os.environ.get("SPEXT_LLM_EVAL_MODELS_DIR", ""))
    ap.add_argument("--app-cpu", action="store_true")
    ap.add_argument("--app-debug", action="store_true")
    ap.add_argument("--budget", type=float, default=1.5, help="应用的时间预算（秒）")
    ap.add_argument("--tag", required=True)
    args = ap.parse_args()

    out = HERE / "results" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    raw = out / "learn.jsonl"
    env = dict(os.environ)
    env.update(
        SPEXT_EVAL_BACKEND=args.backend,
        SPEXT_EVAL_LEARNING=str(HERE / "learning_cases.jsonl"),
        SPEXT_EVAL_CASES=str(HERE / "homophone_cases.jsonl"),
        SPEXT_EVAL_GENERAL=str(HERE / "cases.jsonl"),
        SPEXT_EVAL_LEXICON_BASE=str(HERE / "lexicon_base.json"),
        SPEXT_EVAL_OUT=str(raw),
        SPEXT_EVAL_BUDGET_MS=str(int(args.budget * 1000)),
    )
    if args.backend == "app":
        if not args.models_dir:
            sys.exit("--backend app 需要 --models-dir")
        env.update(
            SPEXT_LLM_EVAL_MODELS_DIR=str(Path(args.models_dir).expanduser()),
            SPEXT_LLM_EVAL_MODEL=args.app_model,
            SPEXT_LLM_EVAL_GPU="0" if args.app_cpu else "1",
        )
    cmd = ["cargo", "test", "--lib", "--manifest-path", str(ROOT / "src-tauri" / "Cargo.toml")]
    if not args.app_debug:
        cmd.append("--release")
    cmd += ["e2e_learning_eval", "--", "--ignored", "--nocapture"]
    subprocess.run(cmd, check=True, env=env)
    report(args, raw, out)


def load(name):
    return {
        c["id"]: c
        for c in (json.loads(l) for l in (HERE / name).read_text(encoding="utf-8").splitlines() if l.strip())
    }


def report(args, raw, out):
    hp = load("homophone_cases.jsonl")
    general = load("cases.jsonl")
    rows = [json.loads(l) for l in raw.read_text(encoding="utf-8").splitlines() if l.strip()]
    by_phase = {}
    for r in rows:
        by_phase.setdefault(r["phase"], []).append(r)

    def tally(phase, cases):
        res = {"pos": [0, 0], "neg": [0, 0], "viol": 0, "all": [0, 0], "fails": []}
        for r in by_phase.get(phase, []):
            c = cases[r["id"]]
            ok, viol = score(c, r["text"])
            key = "pos" if c.get("cat") == "hp_pos" else "neg" if c.get("cat") == "hp_neg" else "all"
            res[key][1] += 1
            res[key][0] += ok
            if key != "all":
                res["all"][1] += 1
                res["all"][0] += ok
            res["viol"] += bool(viol)
            if not ok:
                res["fails"].append((c, r, viol))
        return res

    lines = [f"# 学习闭环的模拟评测：{args.tag}", ""]
    backend = "不用 LLM（规则层 + 直接替换）" if args.backend == "none" else f"应用内置 LLM `{args.app_model}`，时间预算 {args.budget} 秒"
    lines += [
        f"- 后端：{backend}",
        "- 起点：改正对为空，只有 `lexicon_base.json` 的 52 句历史统计出的词",
        "- 训练：`learning_cases.jsonl` 每条应改用例 3 句同类句子（每轮一句，共 24 句/轮）；否定：每条反例 2 句（每轮一句，共 14 句/轮）",
        "- 测试：`homophone_cases.jsonl` 的原句（训练没用过）；`cases.jsonl` 的 69 条在开始和改正 3 轮后各测一次",
        "",
        "| 阶段 | 应改通过（24） | 不该改通过（14） | 违规 | 这一轮模拟用户改了几句 |",
        "|---|---|---|---|---|",
    ]
    edits = {}
    for r in rows:
        if r["phase"].startswith(("train", "reject", "again")):
            edits.setdefault(r["phase"], [0, 0])
            edits[r["phase"]][1] += 1
            edits[r["phase"]][0] += bool(r.get("edited"))
    train_of = {
        "N1": "train1",
        "N2": "train2",
        "N3": "train3",
        "R1": "reject1",
        "R2": "reject2",
        "C4": "again_train",
        "R3": "again_reject",
    }
    tallies = {}
    for ph in PHASES:
        t = tally(ph, hp)
        tallies[ph] = t
        e = edits.get(train_of.get(ph, ""), None)
        lines.append(
            f"| {PHASE_NAMES[ph]} | {t['pos'][0]} | {t['neg'][0]} | {t['viol']} | "
            + (f"{e[0]}/{e[1]}" if e else "—")
            + " |"
        )
    g0, g3, ge = tally("G0", general), tally("G3", general), tally("GEnd", general)
    lines += [
        "",
        f"一般用例（cases.jsonl，69 条）：开始 {g0['all'][0]} 条通过，改正 3 轮后 {g3['all'][0]} 条，最后 {ge['all'][0]} 条。",
        "",
    ]
    # 每轮学到的改正对
    for ph in ["pairs3", "pairsEnd"]:
        snap = by_phase.get(ph)
        if not snap:
            continue
        pairs = snap[0]["pairs"]
        title = "改正 3 轮后的改正对" if ph == "pairs3" else "最后的改正对"
        lines += [f"## {title}（{len(pairs)} 个）", "", "| 错词 | 对词 | 改对 | 否定 | 状态 |", "|---|---|---|---|---|"]
        for p in sorted(pairs, key=lambda p: (-p["count"], p["wrong"])):
            lines.append(f"| {p['wrong']} | {p['right']} | {p['count']} | {p['rejected']} | {p['status']} |")
        lines.append("")
    # 失败的例子
    for ph in ["N3", "R2", "R3"]:
        fails = tallies[ph]["fails"]
        if not fails:
            continue
        lines += [f"## {PHASE_NAMES[ph]}没通过的", "", "| id | 识别原文 | 期望 | 输出 | 违规 | 候选 |", "|---|---|---|---|---|---|"]
        for c, r, viol in fails:
            lines.append(
                f"| {c['id']} | {c['input']} | {c['expected'][0]} | {r['text']} | {'；'.join(viol)} | {'、'.join(r.get('hints', []))} |"
            )
        lines.append("")
    g0ok = {r["id"] for r in by_phase.get("G0", []) if score(general[r["id"]], r["text"])[0]}
    for ph, title in [("G3", "改正 3 轮后"), ("GEnd", "最后")]:
        worse = [(c, r) for c, r, _ in tally(ph, general)["fails"] if c["id"] in g0ok]
        if worse:
            lines += [f"## 一般用例：开始时通过、{title}没通过的", "", "| id | 识别原文 | 期望 | 输出 |", "|---|---|---|---|"]
            for c, r in worse:
                lines.append(f"| {c['id']} | {c['input']} | {c['expected'][0]} | {r['text']} |")
            lines.append("")
    # 模拟用户的修改学到了什么
    lines += ["## 训练和否定时的修改", "", "| 轮 | id | 系统输出 | 改成 | 整体 | 学到 | 否定 |", "|---|---|---|---|---|---|---|"]
    learning = {
        c["id"]: c
        for c in (json.loads(l) for l in (HERE / "learning_cases.jsonl").read_text(encoding="utf-8").splitlines() if l.strip())
    }
    for r in rows:
        if r["phase"].startswith(("train", "reject", "again")) and r.get("edited"):
            fmt = lambda xs: "、".join(f"{a}→{b}" for a, b in xs)  # noqa: E731
            lines.append(
                f"| {r['phase']} | {r['id']} | {r['text']} | {learning[r['id'].removesuffix('-again')]['expected']} | {r.get('outcome', '')} | {fmt(r.get('learned', []))} | {fmt(r.get('rejected', []))} |"
            )
    (out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines[:20]))


if __name__ == "__main__":
    main()
