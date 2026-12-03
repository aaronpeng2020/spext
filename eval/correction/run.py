#!/usr/bin/env python3
"""校正评测：对一个 OpenAI 兼容端点（或 Apple Intelligence、或不用 LLM）跑 cases.jsonl。

和桌面端走同一套逻辑：规则层、提示词组装、输出检查都调 crates/spext-core 的 correction_cli
（见 crates/spext-core/examples/correction_cli.rs），请求体和应用发给「自定义」服务商的一样
（system + user 两条消息，`reasoning_effort: "none"`，不设 temperature）。

用法：
  python3 eval/correction/run.py --backend none --tag rules-only
  python3 eval/correction/run.py --endpoint http://127.0.0.1:8080/v1 --model qwen3.5-4b --tag qwen3.5-4b
  python3 eval/correction/run.py --backend apple --tag apple-intelligence
  # 应用内置的本机 LLM（工作包 7）：走应用自己的路径，按需启动随应用分发的 llama-server
  SPEXT_LLAMA_SERVER=src-tauri/resources/spext-llm/llama-server \
    python3 eval/correction/run.py --backend app --app-model qwen3.5-4b --models-dir ~/.cache/spext-eval/wp7/models --tag app-qwen3.5-4b

输出 eval/correction/results/<tag>/：summary.md（通过率、每类失败例子、延迟分布）、cases.tsv（逐条）。

算分：最终文本（检查不通过时是退回的规则层结果）去掉标点和空白、英文转小写后，等于 expected 里任一个就算通过。
另外统计「违规」：期望里的英文词丢了（翻译了），或出现了 must_not 里的词（没删改口前的话、回答了问题等）。
「预算内」一栏模拟应用的时间预算：请求超过 --budget 秒的按超时处理（退回规则层结果）再算分。
"""

import argparse
import json
import os
import statistics
import subprocess
import sys
import time
import unicodedata
import urllib.request
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
CORE = ROOT / "crates" / "spext-core"

CATS = [
    ("reorder", "语序倒置"),
    ("self_correction", "说错重说"),
    ("filler", "口头禅"),
    ("mixed", "中英混说"),
    ("homophone", "同音错字"),
    ("clean", "本来就没问题"),
    ("instruction", "问题或指令"),
    ("hp_pos", "同音·应改"),
    ("hp_neg", "同音·不该改"),
]


def fixture_for(case, base):
    """用例的个人词库：公共底子 + 用例自己的词、改正对、历史（M2）。"""
    lex = {"terms": [], "corrections": []}
    for src in (base.get("lexicon", {}), case.get("lexicon", {})):
        lex["terms"] += src.get("terms", [])
        lex["corrections"] += src.get("corrections", [])
    return {"lexicon": lex, "history": base.get("history", []) + case.get("history", [])}


def norm(s: str) -> str:
    s = unicodedata.normalize("NFKC", s).lower()
    return "".join(c for c in s if not (c.isspace() or unicodedata.category(c)[0] in "PS"))


def latin_words(s: str):
    import re

    return [w for w in re.findall(r"[A-Za-z][A-Za-z0-9+#'-]*(?:\.[A-Za-z0-9]+)*", s) if sum(ch.isalpha() for ch in w) >= 2]


class Core:
    """crates/spext-core 的 correction_cli，常驻一个进程。"""

    def __init__(self):
        subprocess.run(
            ["cargo", "build", "-q", "--release", "--example", "correction_cli", "--manifest-path", str(CORE / "Cargo.toml")],
            check=True,
        )
        exe = CORE / "target" / "release" / "examples" / "correction_cli"
        self.p = subprocess.Popen([str(exe)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")

    def call(self, **req):
        self.p.stdin.write(json.dumps(req, ensure_ascii=False) + "\n")
        self.p.stdin.flush()
        return json.loads(self.p.stdout.readline())


def openai_backend(args):
    url = args.endpoint.rstrip("/") + "/chat/completions"

    def send(system, user):
        body = {
            "model": args.model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        }
        if not args.keep_reasoning:
            body["reasoning_effort"] = "none"
        headers = {"Content-Type": "application/json"}
        if args.api_key:
            headers["Authorization"] = f"Bearer {args.api_key}"
        req = urllib.request.Request(url, data=json.dumps(body).encode(), headers=headers)
        with urllib.request.urlopen(req, timeout=args.hard_timeout) as r:
            data = json.loads(r.read())
        msg = data["choices"][0]["message"]
        return msg.get("content") or ""

    return send


class AppleBackend:
    """eval/correction/apple_llm.swift，和应用里 Handy 的 Apple Intelligence 调用方式一样。"""

    def __init__(self):
        exe = Path(os.environ.get("SPEXT_EVAL_HOME", Path.home() / ".cache/spext-eval")) / "correction" / "apple_llm"
        exe.parent.mkdir(parents=True, exist_ok=True)
        src = HERE / "apple_llm.swift"
        if not exe.exists() or exe.stat().st_mtime < src.stat().st_mtime:
            subprocess.run(["swiftc", "-O", str(src), "-o", str(exe)], check=True)
        self.p = subprocess.Popen([str(exe)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")

    def __call__(self, system, user):
        self.p.stdin.write(json.dumps({"system": system, "user": user}, ensure_ascii=False) + "\n")
        self.p.stdin.flush()
        r = json.loads(self.p.stdout.readline())
        if r.get("error"):
            raise RuntimeError(r["error"])
        return r["output"]


def score(case, final):
    ok = norm(final) in {norm(e) for e in case["expected"]}
    violations = []
    low = final.lower()
    for w in latin_words(case["expected"][0]):
        if w.lower() not in low:
            violations.append(f"丢了英文词 {w}")
    for bad in case.get("must_not", []):
        if bad in final:
            violations.append(f"出现了「{bad}」")
    return ok, violations


def pct(xs, p):
    if not xs:
        return float("nan")
    xs = sorted(xs)
    k = min(len(xs) - 1, max(0, round(p / 100 * (len(xs) - 1))))
    return xs[k]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--backend", choices=["openai", "apple", "none", "app"], default="openai")
    ap.add_argument("--app-model", default="qwen3.5-4b", help="--backend app：内置模型 id")
    ap.add_argument("--models-dir", default=os.environ.get("SPEXT_LLM_EVAL_MODELS_DIR", ""), help="--backend app：放 GGUF 的目录")
    ap.add_argument("--app-cpu", action="store_true", help="--backend app：纯 CPU")
    ap.add_argument("--app-debug", action="store_true", help="--backend app：用 debug 构建（编译快，Rust 部分慢一点）")
    ap.add_argument("--endpoint", default="http://127.0.0.1:8080/v1")
    ap.add_argument("--model", default="local")
    ap.add_argument("--api-key", default=os.environ.get("SPEXT_EVAL_API_KEY", ""))
    ap.add_argument("--tag", required=True)
    ap.add_argument("--budget", type=float, default=1.5, help="应用的时间预算（秒）")
    ap.add_argument("--hard-timeout", type=float, default=60)
    ap.add_argument("--rules", default="", help="校正规则文件（默认用 spext-core 的 DEFAULT_RULES）")
    ap.add_argument("--keep-reasoning", action="store_true", help="不发 reasoning_effort: none")
    ap.add_argument("--only", default="", help="只跑这些 id（逗号分隔）")
    ap.add_argument("--note", default="", help="写进 summary 的说明（模型文件、服务参数）")
    ap.add_argument("--repeat", type=int, default=1, help="整套跑几轮（服务端默认温度不为 0 时结果有波动）")
    ap.add_argument("--cases", default="cases.jsonl", help="用例文件（eval/correction/ 下），逗号分隔可以合并几份")
    ap.add_argument("--lexicon", choices=["off", "hints", "rules"], default="off",
                    help="个人词库（M2）：off = M1 现状；hints = 同音候选进提示词；rules = 候选 + 直接替换")
    ap.add_argument("--lexicon-base", default="", help="所有用例共用的词库底子（JSON：lexicon、history），例如 lexicon_base.json")
    args = ap.parse_args()

    cases = [
        json.loads(l)
        for name in args.cases.split(",")
        for l in (HERE / name).read_text(encoding="utf-8").splitlines()
        if l.strip()
    ]
    args.base = json.loads((HERE / args.lexicon_base).read_text(encoding="utf-8")) if args.lexicon_base else {}
    if args.only:
        keep = set(args.only.split(","))
        cases = [c for c in cases if c["id"] in keep]
    rules = Path(args.rules).read_text(encoding="utf-8") if args.rules else ""

    core = Core()
    if args.backend == "app":
        reps = [run_app(args, cases, core)]
        write_report(args, reps)
        return
    send = None
    if args.backend == "openai":
        send = openai_backend(args)
    elif args.backend == "apple":
        send = AppleBackend()

    # 预热一次（加载模型、建立连接），不计入
    if send:
        prep = core.call(op="prepare", text="你好", rules=rules)
        try:
            send(prep["system"], prep["user"])
        except Exception as e:  # noqa: BLE001
            print(f"预热失败：{e}", file=sys.stderr)

    reps = []
    for rep_i in range(max(1, args.repeat if send else 1)):
        if args.repeat > 1:
            print(f"--- 第 {rep_i + 1} 轮", flush=True)
        reps.append(run_once(args, cases, core, send, rules))
    write_report(args, reps)


def run_once(args, cases, core, send, rules):
    rows = []
    for c in cases:
        prep = core.call(op="prepare", text=c["input"], rules=rules, lexicon_mode=args.lexicon, fixture=fixture_for(c, args.base))
        raw, err, ms = None, None, 0.0
        if send:
            t0 = time.perf_counter()
            try:
                raw = send(prep["system"], prep["user"])
            except Exception as e:  # noqa: BLE001
                err = str(e)
            ms = (time.perf_counter() - t0) * 1000
        if send is None:
            fin = {"text": prep["rule_text"], "status": "rules_only", "reason": None}
        elif raw is None:
            fin = core.call(op="finish", rule_text=prep["rule_text"], system=prep["system"], result="failed")
        else:
            fin = core.call(op="finish", rule_text=prep["rule_text"], system=prep["system"], output=raw)
        # 时间预算
        if send is not None and ms > args.budget * 1000:
            fin_b = core.call(op="finish", rule_text=prep["rule_text"], result="timeout")
        else:
            fin_b = fin
        ok, viol = score(c, fin["text"])
        ok_b, viol_b = score(c, fin_b["text"])
        rows.append(dict(case=c, rule_text=prep["rule_text"], raw=raw, err=err, ms=ms, fin=fin, ok=ok, viol=viol, fin_b=fin_b, ok_b=ok_b, viol_b=viol_b, hints=prep.get("hints", []), replaced=prep.get("replaced", [])))
        mark = "✓" if ok else "✗"
        print(f"{c['id']} {mark} {ms:6.0f}ms {fin['status']:<10} {fin['text'][:40]}" + (f"  [{fin['reason']}]" if fin.get("reason") else ""), flush=True)
    return rows


def run_app(args, cases, core):
    """应用内置 LLM：src-tauri 的 spext::correction::tests::e2e_local_llm_eval 走应用的完整路径
    （规则层 → 按需启动 llama-server → Handy 的 llm_client → 输出检查），这里只算分。"""
    if not args.models_dir:
        sys.exit("--backend app 需要 --models-dir（或 SPEXT_LLM_EVAL_MODELS_DIR）")
    out = HERE / "results" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    tmp_cases = out / "_cases.jsonl"
    tmp_out = out / "app.jsonl"
    tmp_cases.write_text("".join(json.dumps(c, ensure_ascii=False) + "\n" for c in cases), encoding="utf-8")
    env = dict(os.environ)
    env.update(
        SPEXT_LLM_EVAL_MODELS_DIR=str(Path(args.models_dir).expanduser()),
        SPEXT_LLM_EVAL_MODEL=args.app_model,
        SPEXT_LLM_EVAL_GPU="0" if args.app_cpu else "1",
        SPEXT_EVAL_CASES=str(tmp_cases),
        SPEXT_EVAL_OUT=str(tmp_out),
        SPEXT_EVAL_LEXICON=args.lexicon,
    )
    if args.lexicon_base:
        env["SPEXT_EVAL_LEXICON_BASE"] = str(HERE / args.lexicon_base)
    cmd = ["cargo", "test", "--lib", "--manifest-path", str(ROOT / "src-tauri" / "Cargo.toml")]
    if not args.app_debug:
        cmd.append("--release")
    cmd += ["e2e_local_llm_eval", "--", "--ignored", "--nocapture"]
    subprocess.run(cmd, check=True, env=env)
    tmp_cases.unlink()
    by_id = {c["id"]: c for c in cases}
    rows = []
    for line in tmp_out.read_text(encoding="utf-8").splitlines():
        r = json.loads(line)
        if r["id"] == "__cold__":
            args.note = (args.note + "；" if args.note else "") + f"冷启动（服务没在跑，第一句含启动 llama-server、加载模型）：{r['ms']} 毫秒"
            continue
        c = by_id[r["id"]]
        fin = {"text": r["text"], "status": r["status"], "reason": r["reason"]}
        if r["ms"] > args.budget * 1000:
            fin_b = core.call(op="finish", rule_text=r["rule_text"], result="timeout")
        else:
            fin_b = fin
        ok, viol = score(c, fin["text"])
        ok_b, viol_b = score(c, fin_b["text"])
        rows.append(dict(case=c, rule_text=r["rule_text"], raw=None, err="（应用路径，没有单独的模型原输出）", ms=float(r["ms"]), fin=fin, ok=ok, viol=viol, fin_b=fin_b, ok_b=ok_b, viol_b=viol_b, hints=r.get("hints", []), replaced=[]))
    tmp_out.unlink()
    return rows


def write_report(args, reps):
    rows = reps[0]
    allrows = [r for rep in reps for r in rep]
    k = len(reps)
    out = HERE / "results" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    n = len(rows)
    lat = [r["ms"] for r in allrows if r["raw"] is not None or r["err"]]
    lines = [f"# 校正评测：{args.tag}", ""]
    lines.append(f"- 后端：{args.backend}" + (f"，`{args.endpoint}`，模型 `{args.model}`" if args.backend == "openai" else "") + (f"，应用内置 LLM，模型 `{args.app_model}`" + ("（纯 CPU）" if args.app_cpu else "") if args.backend == "app" else ""))
    if args.note:
        lines.append(f"- {args.note}")
    lines.append(f"- 用例：{n} 条（eval/correction/{args.cases}），时间预算 {args.budget} 秒" + (f"，跑了 {k} 轮，表里是每轮平均" if k > 1 else ""))
    lex_desc = {"off": "不用（M1 现状）", "hints": "同音候选进提示词", "rules": "同音候选进提示词 + 直接替换"}[args.lexicon]
    lines.append(f"- 个人词库：{lex_desc}" + (f"，公共底子 `{args.lexicon_base}`" if args.lexicon != "off" and args.lexicon_base else ""))
    if args.lexicon != "off":
        with_hints = sum(bool(r.get("hints")) for r in rows)
        lines.append(f"- 带了候选提示的用例：{with_hints}/{n}")
    lines.append(f"- 运行时间：{time.strftime('%Y-%m-%d %H:%M')}")
    lines.append("")
    lines.append("| 类别 | 条数 | 通过（不限时） | 通过（预算内） | 违规（预算内） | 退回（不限时） |")
    lines.append("|---|---|---|---|---|---|")
    fmt = lambda x: f"{x:.0f}" if k == 1 else f"{x:.1f}"
    by = defaultdict(list)
    for r in allrows:
        by[r["case"]["cat"]].append(r)
    tot = Counter()
    for cat, name in CATS:
        rs = by.get(cat, [])
        if not rs:
            continue
        a = sum(r["ok"] for r in rs) / k
        b = sum(r["ok_b"] for r in rs) / k
        v = sum(bool(r["viol_b"]) for r in rs) / k
        f = sum(r["fin"]["status"] == "fallback" for r in rs) / k
        tot.update(a=a, b=b, v=v, f=f, n=len(rs) / k)
        lines.append(f"| {name} | {len(rs)//k} | {fmt(a)} | {fmt(b)} | {fmt(v)} | {fmt(f)} |")
    lines.append(f"| **合计** | {n} | **{fmt(tot['a'])}（{tot['a']/n:.0%}）** | **{fmt(tot['b'])}（{tot['b']/n:.0%}）** | {fmt(tot['v'])} | {fmt(tot['f'])} |")
    lines.append("")
    if k > 1:
        lines.append("每轮通过（不限时）：" + "、".join(str(sum(r["ok"] for r in rep)) for rep in reps))
        lines.append("")
    if lat:
        within = sum(x <= args.budget * 1000 for x in lat)
        lines.append(
            f"延迟（毫秒，整个请求）：p50 {pct(lat,50):.0f}，p90 {pct(lat,90):.0f}，p99 {pct(lat,99):.0f}，最大 {max(lat):.0f}，平均 {statistics.mean(lat):.0f}；"
            f"{within}/{len(lat)} 条在 {args.budget} 秒内。"
        )
        lines.append("")
    reasons = Counter(r["fin"]["reason"] for r in allrows if r["fin"]["status"] == "fallback")
    if reasons:
        lines.append("退回原因（不限时）：" + "，".join(f"{k} {v}" for k, v in reasons.most_common()))
        lines.append("")
    lines.append("## 失败的例子（不限时）" + ("，第 1 轮" if k > 1 else ""))
    lines.append("")
    for cat, name in CATS:
        bad = [r for r in rows if r["case"]["cat"] == cat and (not r["ok"] or r["viol"])]
        if not bad:
            continue
        lines.append(f"### {name}")
        lines.append("")
        lines.append("| id | 识别原文 | 期望 | 最终输出 | 状态 | 违规 | 候选 |")
        lines.append("|---|---|---|---|---|---|---|")
        for r in bad:
            c = r["case"]
            st = r["fin"]["status"] + (f"：{r['fin']['reason']}" if r["fin"].get("reason") else "")
            shown = r["fin"]["text"]
            if r["fin"]["status"] == "fallback" and r["raw"]:
                shown += f"<br>（模型原输出：{r['raw'][:80]}）"
            cell = lambda s: s.replace("|", "\\|").replace("\n", "⏎")
            hint_cell = "、".join(r.get("hints", []))
            lines.append(f"| {c['id']} | {cell(c['input'])} | {cell(c['expected'][0])} | {cell(shown)} | {st} | {'；'.join(r['viol'])} | {cell(hint_cell)} |")
        lines.append("")
    (out / "summary.md").write_text("\n".join(lines), encoding="utf-8")
    with open(out / "cases.tsv", "w", encoding="utf-8") as f:
        f.write("id\tcat\tok\tok_budget\tms\tstatus\treason\tinput\trule_text\traw\tfinal\thints\n")
        for r in rows:
            c = r["case"]
            esc = lambda s: (s or "").replace("\t", " ").replace("\n", "⏎")
            f.write(
                f"{c['id']}\t{c['cat']}\t{int(r['ok'])}\t{int(r['ok_b'])}\t{r['ms']:.0f}\t{r['fin']['status']}\t{r['fin'].get('reason') or ''}\t"
                f"{esc(c['input'])}\t{esc(r['rule_text'])}\t{esc(r['raw'] if r['raw'] is not None else r['err'])}\t{esc(r['fin']['text'])}\t{esc('、'.join(r.get('hints', [])))}\n"
            )
    print(f"\n写入 {out/'summary.md'}")
    print("\n".join(lines[:20]))


if __name__ == "__main__":
    main()
