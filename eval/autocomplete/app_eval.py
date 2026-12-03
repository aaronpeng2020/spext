"""联想补全评测：走应用里的完整路径（M3 工作包 1，docs/m3.md）。

`run.py --backend app` 调这里。真正的请求在 src-tauri 的测试 `spext::autocomplete::tests::e2e_autocomplete_eval`
里发（取窗口 → 个人化检索 → 提示词 → llama-server → 清理 → 置信度门槛，和应用同一份代码），这里只准备输入、
算分、写报告。

人工评分在 judgments_app.tsv（tag、id、灰字、分数 2/1/0、备注），按「同一个 tag、同一条、同样的灰字」对上；
灰字变了就算没评，报告里列出来。评的是清理后、门槛前的灰字（被门槛挡掉的也评，才能看门槛挡掉了什么）。
"""
import csv
import json
import os
import statistics
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
JUDGE = HERE / "judgments_app.tsv"


def pct(xs, p):
    xs = sorted(x for x in xs if x is not None)
    if not xs:
        return None
    k = (len(xs) - 1) * p / 100
    lo, hi = int(k), min(int(k) + 1, len(xs) - 1)
    return xs[lo] + (xs[hi] - xs[lo]) * (k - lo)


def fmt(x, nd=0):
    return "—" if x is None else f"{x:.{nd}f}"


def copied(text, sources, n=6):
    """灰字里有没有连续 n 个字（去掉空白）原样出现在某句来源里。"""
    t = "".join((text or "").split())
    for src in sources:
        s = "".join(src.split())
        for i in range(len(t) - n + 1):
            if t[i:i + n] in s:
                return True
    return False


def load_judgments():
    out = {}
    if JUDGE.exists():
        with open(JUDGE, newline="", encoding="utf-8") as f:
            for r in csv.DictReader(f, delimiter="\t"):
                out[(r["tag"], r["id"], r["text"])] = (int(r["score"]), r.get("note", ""))
    return out


def distractors():
    """校正评测里的真实口语句子（期望的改后文本），当作和个人化前文无关的历史。"""
    out = []
    for name in ["cases.jsonl", "homophone_cases.jsonl", "learning_cases.jsonl"]:
        for line in open(ROOT / "eval/correction" / name, encoding="utf-8"):
            c = json.loads(line)
            e = c.get("expected")
            t = e[0] if isinstance(e, list) and e else e if isinstance(e, str) else c.get("input", "")
            if t and t not in out:
                out.append(t)
    return out


def run(args):
    if not args.models_dir:
        sys.exit("--backend app 需要 --models-dir（放 GGUF 的目录）")
    server = os.environ.get("SPEXT_LLAMA_SERVER") or str(ROOT / "src-tauri/resources/spext-llm/llama-server")
    out = HERE / "results" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    cases = {
        "prompts": [json.loads(l) for l in open(HERE / "prompts.jsonl", encoding="utf-8")],
        "personal_prompts": [json.loads(l) for l in open(HERE / "personal_prompts.jsonl", encoding="utf-8")],
        "personal_context": json.load(open(HERE / "personal_context.json", encoding="utf-8")),
        "long_context": (HERE / "long_context.txt").read_text(encoding="utf-8"),
        "distractors": distractors(),
    }
    tmp = out / "_cases.json"
    tmp.write_text(json.dumps(cases, ensure_ascii=False), encoding="utf-8")
    raw = out / "app.jsonl"
    env = dict(os.environ)
    env.update(
        SPEXT_LLAMA_SERVER=server,
        SPEXT_AC_MODELS_DIR=str(Path(args.models_dir).expanduser()),
        SPEXT_AC_MODEL=args.app_model,
        SPEXT_AC_GPU="0" if args.app_cpu else "1",
        SPEXT_AC_THRESHOLD=str(args.threshold),
        SPEXT_AC_CASES=str(tmp),
        SPEXT_AC_OUT=str(raw),
    )
    if not args.skip_run:
        cmd = ["cargo", "test", "--lib", "--release", "--manifest-path", str(ROOT / "src-tauri/Cargo.toml"),
               "e2e_autocomplete_eval", "--", "--ignored", "--nocapture"]
        subprocess.run(cmd, check=True, env=env)
    tmp.unlink(missing_ok=True)
    report(args, cases, [json.loads(l) for l in open(raw, encoding="utf-8")])


def report(args, cases, rows):
    tag = args.tag
    judg = load_judgments()
    by = {}
    for r in rows:
        by.setdefault(r["mode"], []).append(r)
    vocab = cases["personal_context"]["vocabulary"]
    expect = {p["id"]: p["expect"] for p in cases["personal_prompts"]}
    prefix = {p["id"]: p["prefix"] for p in cases["prompts"] + cases["personal_prompts"]}
    lines = [f"# 联想补全评测（应用路径）：{tag}", "",
             f"- 模型 `{args.app_model}`，{'纯 CPU' if args.app_cpu else 'GPU'}，置信度门槛 {args.threshold}",
             "- 走 `src-tauri` 的 `spext::autocomplete`（取窗口 → 个人化检索 → 提示词 → llama-server → 清理 → 门槛），"
             "和应用同一份代码；耗时是 `suggest()` 从调用到返回",
             "- 人工评分（2 = 通顺且贴合，1 = 能用但一般 / 偏题，0 = 不能用）是一个人打的，见 `judgments_app.tsv`", ""]

    # ---- 显示率和质量（热缓存这一组）
    warm = by.get("warm", [])
    shown = [r for r in warm if r["shown"]]
    reasons = {}
    for r in warm:
        if not r["shown"]:
            reasons[r["reason"]] = reasons.get(r["reason"], 0) + 1
    lines += ["## 显示率和质量（40 条，热缓存）", "",
              f"显示 **{len(shown)} / {len(warm)}**。不显示的原因：" +
              "、".join(f"`{k}` {v}" for k, v in sorted(reasons.items(), key=lambda x: -x[1])), ""]
    unjudged = []

    def score(r):
        if r.get("cleaned") is None:
            return None
        j = judg.get((tag, r["id"], r["cleaned"]))
        if j is None:
            unjudged.append(r)
            return None
        return j[0]

    sc = {r["id"]: score(r) for r in warm}
    s_shown = [sc[r["id"]] for r in shown if sc[r["id"]] is not None]
    hidden_by_gate = [r for r in warm if not r["shown"] and r.get("reason") == "low_confidence"]
    s_gate = [sc[r["id"]] for r in hidden_by_gate if sc[r["id"]] is not None]
    s_all = [s for s in sc.values() if s is not None]
    cnt = lambda xs: f"{xs.count(2)} / {xs.count(1)} / {xs.count(0)}"
    lines += ["| | 条数 | 好用 / 一般 / 不能用 |", "|---|---|---|",
              f"| 清理后有灰字的（不看门槛） | {len(s_all)} | {cnt(s_all)} |",
              f"| **显示的**（过了门槛） | {len(s_shown)} | **{cnt(s_shown)}** |",
              f"| 被门槛挡掉的 | {len(s_gate)} | {cnt(s_gate)} |", ""]
    if unjudged:
        lines += [f"**还没评分的 {len(unjudged)} 条**（灰字和 judgments_app.tsv 对不上）：" +
                  "、".join(r["id"] for r in unjudged), ""]

    # 门槛扫描
    lines += ["门槛扫描（同一批续写，只换门槛）：", "", "| 门槛 | 显示 | 好用 / 一般 / 不能用 |", "|---|---|---|"]
    for th in [0.0, 0.2, 0.25, 0.3, 0.35, 0.4, 0.5]:
        xs = [sc[r["id"]] for r in warm if r.get("confidence") is not None and r["confidence"] >= th
              and sc[r["id"]] is not None]
        lines.append(f"| {th} | {len(xs)} | {cnt(xs)} |")
    lines.append("")

    # ---- 个人化
    pers = {r["id"]: r for r in by.get("personal", [])}
    hits_shown = [i for i in expect if pers.get(i, {}).get("shown") and expect[i] in (pers[i].get("text") or "")]
    hits_clean = [i for i in expect if expect[i] in (pers.get(i, {}).get("cleaned") or "")]
    hits_raw = [i for i in expect if expect[i] in (pers.get(i, {}).get("raw") or "")]
    leak_shown, leak_raw, with_ctx = [], [], 0
    for p in cases["prompts"]:
        r = pers.get(p["id"])
        if not r:
            continue
        if r["history"] or r["terms"]:
            with_ctx += 1
        if any(v in (r.get("text") or "") and v not in p["prefix"] for v in vocab):
            leak_shown.append(p["id"])
        if any(v in (r.get("raw") or "") and v not in p["prefix"] for v in vocab):
            leak_raw.append(p["id"])
    lines += ["## 个人化（阶段 0 的虚构词库和 6 条历史）", "",
              "| | 数 |", "|---|---|",
              f"| 10 条个人化前文：显示的灰字里有期望的词 | **{len(hits_shown)} / 10** |",
              f"| 同上，清理后（不看门槛） | {len(hits_clean)} / 10 |",
              f"| 同上，模型原始续写 | {len(hits_raw)} / 10 |",
              f"| 40 条普通前文：检索到了个人内容（放进了提示词） | {with_ctx} / 40 |",
              f"| 40 条普通前文：显示的灰字串台（冒出前文里没有的个人词） | **{len(leak_shown)} / 40** |",
              f"| 同上，模型原始续写 | {len(leak_raw)} / 40 |", ""]
    big = {r["id"]: r for r in by.get("personal_big", [])}
    if big:
        bh = [i for i in expect if big.get(i, {}).get("shown") and expect[i] in (big[i].get("text") or "")]
        bctx = sum(1 for p in cases["prompts"] if big.get(p["id"]) and (big[p["id"]]["history"] or big[p["id"]]["terms"]))
        bleak = [p["id"] for p in cases["prompts"] if big.get(p["id"]) and any(
            v in (big[p["id"]].get("text") or "") and v not in p["prefix"] for v in vocab)]
        bwrong = sum(1 for i in expect if any(h not in cases["personal_context"]["history"] for h in big.get(i, {}).get("history", [])))
        bcopy = [p["id"] for p in cases["prompts"] if big.get(p["id"]) and big[p["id"]]["shown"]
                 and copied(big[p["id"]].get("text"), big[p["id"]]["history"])]
        lines += [f"混进 {len(cases['distractors'])} 句真实口语句子（校正评测的用例）当干扰历史：", "",
                  "| | 数 |", "|---|---|",
                  f"| 10 条个人化前文：显示的灰字里有期望的词 | {len(bh)} / 10 |",
                  f"| 10 条个人化前文：检索结果里混进了干扰句 | {bwrong} / 10 |",
                  f"| 40 条普通前文：检索到了内容（放进了提示词） | {bctx} / 40 |",
                  f"| 40 条普通前文：显示的灰字串台（个人词） | {len(bleak)} / 40 |",
                  f"| 40 条普通前文：显示的灰字照抄了检索到的句子（连续 6 个字相同） | {len(bcopy)} / 40 {'、'.join(bcopy)} |", ""]
        lines += ["40 条普通前文检索到的句子：", ""]
        for p in cases["prompts"]:
            r = big.get(p["id"])
            if r and r["history"]:
                lines.append(f"- {p['id']} {p['prefix']} → {'；'.join(r['history'])}（灰字：{r.get('text') or r.get('reason')}）")
        lines.append("")
    lines += ["| id | 前文 | 检索到的历史 | 灰字 | 原因 |", "|---|---|---|---|---|"]
    for i in expect:
        r = pers.get(i, {})
        lines.append(f"| {i} | {prefix[i]} | {'；'.join(r.get('history') or []) or '—'} | {r.get('text') or r.get('cleaned') or ''} | "
                     f"{r.get('reason') or ''}{' ✓' if i in hits_shown else ''} |")
    lines.append("")

    # ---- 延迟
    def lat(mode, only_requested=True):
        xs = [r["timings"]["total_ms"] for r in by.get(mode, [])
              if not only_requested or r["timings"]["request_ms"] > 0]
        return xs

    lines += ["## 端到端延迟（`suggest()` 从调用到返回，毫秒）", "",
              "| 情形 | 条数 | 中位数 | p90 | 最大 | 前文实际算的 token（中位数） |", "|---|---|---|---|---|---|"]
    names = {"warm": "热缓存（先预热去掉最后 4 个字的前文）", "cold": "新输入框（缓存里是别的前文）",
             "long": "长文后第一次停顿（约 1000 字；窗口 GPU 600 字、纯 CPU 200 字）", "longwarm": "长文里接着打（热缓存）",
             "personal": "个人化开着（热缓存）", "personal_big": "个人化，历史 200 多句（热缓存）",
             "coldstart": "冷启动（服务没在跑，含启动和加载）"}
    for m in ["warm", "cold", "long", "longwarm", "personal", "personal_big", "coldstart"]:
        xs = lat(m)
        toks = [r["timings"].get("prompt_tokens") for r in by.get(m, []) if r["timings"].get("prompt_tokens") is not None]
        lines.append(f"| {names[m]} | {len(xs)} | {fmt(pct(xs, 50))} | {fmt(pct(xs, 90))} | {fmt(max(xs) if xs else None)} | "
                     f"{fmt(statistics.median(toks) if toks else None)} |")
    lines.append("")
    stage = by.get("warm", [])
    if stage:
        lines += ["热缓存时各阶段（中位数，毫秒）：" + "，".join(
            f"{k} {fmt(pct([r['timings'][k] for r in stage if r['timings'].get(k) is not None], 50), 1)}"
            for k in ["prepare_ms", "first_piece_ms", "request_ms", "clean_ms"]), ""]

    # ---- 缓存
    edits = by.get("edit", [])
    if edits:
        names = {"typing": "接着打（逐字预热后停顿）", "backspace2": "退格 2 个字", "backspace10": "退格 10 个字",
                 "insert_near_end": "在倒数 30 个字处插 2 个字", "insert_middle": "在中间插 2 个字",
                 "switch_box": "换输入框（前文完全不同）", "switch_back": "换到别的输入框再换回来",
                 "retype_then_insert": "退格 10 个字打回来，再在倒数 30 个字处插字",
                 "window_shift": "窗口刚移动过（打到 620 字），在倒数 30 个字处插字"}
        lines += ["## 前缀缓存（400 字的长文后逐字打 150 个字，然后做一种改动，经引擎；每种情形单独重来；只算前文、生成 1 个 token）", "",
                  "| 情形 | 重算的 token | 复用的 token | 算前文的耗时（毫秒） |", "|---|---|---|---|"]
        for r in edits:
            lines.append(f"| {names.get(r['id'], r['id'])} | {fmt(r.get('prompt_tokens'))} | {fmt(r.get('cached_tokens'))} | {fmt(r.get('prompt_ms'), 1)} |")
        lines.append("")

    # ---- 逐条
    lines += ["## 逐条（热缓存）", "", "| id | 前文 | 清理后 | 把握 | 显示？ | 分 |", "|---|---|---|---|---|---|"]
    for r in warm:
        c = r.get("cleaned")
        lines.append(f"| {r['id']} | {prefix[r['id']]} | {c if c is not None else '（' + (r.get('reason') or '') + '）'} | "
                     f"{fmt(r.get('confidence'), 2)} | {'显示' if r['shown'] else r.get('reason')} | {fmt(sc[r['id']])} |")
    (HERE / "results" / tag / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines[:60]))
