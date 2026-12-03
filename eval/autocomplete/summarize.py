#!/usr/bin/env python3
"""把 results/<tag>/ 汇总成 results/summary.md：延迟分布、内存、个人化命中率、逐条续写对照、人工评分统计。

用法：python3 summarize.py tag1 tag2 ...（不给就汇总 results/ 下所有目录）
人工评分在 judgments.tsv（id、tag、mode、分数 2/1/0、备注），没有就跳过评分统计。
"""
import csv
import json
import statistics
import sys
from pathlib import Path

import re

HERE = Path(__file__).resolve().parent
CJK = re.compile(r"[\u3400-\u9fff\uf900-\ufaff]")
WORD = re.compile(r"[A-Za-z0-9_.%]+")
VOCAB = json.load(open(Path(__file__).resolve().parent / "personal_context.json"))["vocabulary"]


def units(t):
    return len(CJK.findall(t)) + len(WORD.findall(t))


def display(before, raw, max_units=12):
    """和原型 logic::clean_suggestion 相同的规则：用户实际会看到的灰字。"""
    s = raw.split("\n")[0].rstrip()
    for k in range(min(len(before), len(s)), 1, -1):
        if before[-k:] == s[:k]:
            s = s[k:]
            break
    if before.endswith(" ") or not before:
        s = s.lstrip()
    out, cut = "", None
    for c in s:
        if units(out + c) > max_units:
            break
        out += c
        if c in "，。！？；,.!?;：:":
            cut = len(out)
    if len(out) < len(s) and cut and units(out[:cut]) >= 3:
        out = out[:cut]
    return out


def confidence(row):
    """显示出来的那段灰字的平均 token 概率（几何平均）。没有概率数据时返回 None。"""
    toks = row.get("tokens") or []
    shown = display(row.get("_prefix", ""), row["text"])
    acc, lps = "", []
    for c, lp in toks:
        if lp is None:
            return None
        lps.append(lp)
        acc += c
        if len(acc.strip()) >= len(shown.strip()):
            break
    if not lps:
        return None
    import math
    return math.exp(sum(lps) / len(lps))


def leaked(prefix, text):
    """个人数据里的词出现在续写里、但前文里没有：把历史硬塞进了不相干的地方。"""
    return [v for v in VOCAB if v in text and v not in prefix]
RES = HERE / "results"


def pct(xs, p):
    xs = sorted(x for x in xs if x is not None)
    if not xs:
        return None
    k = (len(xs) - 1) * p / 100
    lo, hi = int(k), min(int(k) + 1, len(xs) - 1)
    return xs[lo] + (xs[hi] - xs[lo]) * (k - lo)


def fmt(x):
    return "—" if x is None else f"{x:.0f}"


def load(tag):
    d = RES / tag
    rows = [json.loads(l) for l in open(d / "raw.jsonl")]
    prow = [json.loads(l) for l in open(d / "personal.jsonl")] if (d / "personal.jsonl").exists() else []
    meta = json.load(open(d / "meta.json"))
    return rows, prow, meta


def main():
    tags = sys.argv[1:] or sorted(p.name for p in RES.iterdir() if (p / "raw.jsonl").exists())
    data = {t: load(t) for t in tags}
    judg = {}
    jf = HERE / "judgments.tsv"
    if jf.exists():
        for r in csv.DictReader(open(jf), delimiter="\t"):
            judg[(r["id"], r["tag"], r["mode"])] = (int(r["score"]), r.get("note", ""))

    out = ["# 联想补全续写评测：汇总", "", "由 `summarize.py` 生成。时间单位毫秒，从发出请求算起（模型已加载、已预热）。", ""]
    out += ["## 延迟和内存", "",
            "| 模型 | 文件 MB | 加载 s | 内存 MB（RSS / footprint） | 模式 | 首字 p50 | 首字 p90 | 首字 max | 10 字 p50 | 10 字 p90 | 不足 10 字的条数 | 重算的前文 token 中位数 |",
            "|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for t, (rows, prow, meta) in data.items():
        mem = meta["mem_after"]
        for mode in ("cold", "warm", "personal", "rag", "long", "longwarm", "longback"):
            rs = [r[mode] for r in rows if mode in r]
            if not rs:
                continue
            ttft = [r["ttft_ms"] for r in rs]
            t10 = [r["t10_ms"] for r in rs]
            short = sum(1 for r in rs if r["t10_ms"] is None)
            pn = statistics.median([r["prompt_n"] or 0 for r in rs])
            out.append(
                f"| {t} | {meta['model_mb']} | {meta['load_s']} | {mem['rss_mb']} / {mem.get('footprint_mb')} | {mode} | "
                f"{fmt(pct(ttft, 50))} | {fmt(pct(ttft, 90))} | {fmt(max(x for x in ttft if x is not None))} | "
                f"{fmt(pct(t10, 50))} | {fmt(pct(t10, 90))} | {short} | {pn:.0f} |"
            )
    out.append("")

    # 个人化
    if any(p for _, p, _ in data.values()):
        out += ["## 个人化：前文前面加个人词库和最近输入", "",
                "10 条专门设计的前文，期望续写里出现某个只有个人数据里才有的词。", "",
                "| 模型 | 不加个人数据命中 | 加全部个人数据命中 | 只加相关历史（rag）命中 |", "|---|---|---|---|"]
        for t, (_, prow, _) in data.items():
            if prow:
                out.append(f"| {t} | {sum(p['hit_base'] for p in prow)}/{len(prow)} | {sum(p['hit_personal'] for p in prow)}/{len(prow)} | {sum(p.get('hit_rag', False) for p in prow)}/{len(prow)} |")
        out.append("")
        out += ["副作用：40 条普通前文加了个人数据后，续写里冒出个人词库里的词（前文里没有）的条数。"
                "按完整续写（24 token）和按实际显示的灰字（≤12 字）分别统计。", "",
                "| 模型 | 加全部：完整续写里串入 | 加全部：灰字里串入 | rag：灰字里串入 | 例子（加全部） |", "|---|---|---|---|---|"]
        for t, (rows, prow, _) in data.items():
            if not prow:
                continue
            full = [(r, leaked(r["prefix"], r["personal"]["text"])) for r in rows if "personal" in r]
            shown = [(r, leaked(r["prefix"], display(r["prefix"], r["personal"]["text"]))) for r in rows if "personal" in r]
            ex = next((f"{r['id']}：{display(r['prefix'], r['personal']['text'])}" for r, l in shown if l), "")
            rag = [leaked(r["prefix"], display(r["prefix"], r["rag"]["text"])) for r in rows if "rag" in r]
            out.append(f"| {t} | {sum(1 for _, l in full if l)}/{len(full)} | {sum(1 for _, l in shown if l)}/{len(shown)} | "
                       f"{sum(1 for l in rag if l)}/{len(rag)} | {ex} |")
        out.append("")
        for t, (_, prow, _) in data.items():
            if not prow:
                continue
            out += [f"### {t}", "", "| id | 前文 | 期望 | 不加 | 加全部 | rag |", "|---|---|---|---|---|---|"]
            for p in prow:
                d = lambda m: display(p["prefix"], p[m]["text"]) if m in p else "—"
                out.append(f"| {p['id']} | {p['prefix']} | {p['expect']} | {d('base')} | {d('personal')} | {d('rag')} |")
            out.append("")

    # 人工评分
    if judg:
        out += ["## 人工评分（2 = 通顺且贴合，1 = 能用但一般 / 偏题，0 = 不能用）", "",
                "| 模型 | 模式 | 中文 2/1/0 | 中英混写 2/1/0 | 能用率（≥1） | 好用率（=2） |", "|---|---|---|---|---|---|"]
        for t, (rows, _, _) in data.items():
            for mode in ("cold", "personal"):
                sc = {"zh": [], "mix": []}
                for r in rows:
                    j = judg.get((r["id"], t, mode))
                    if j:
                        sc[r["lang"]].append(j[0])
                if not sc["zh"] and not sc["mix"]:
                    continue
                allv = sc["zh"] + sc["mix"]
                c = lambda v: f"{v.count(2)}/{v.count(1)}/{v.count(0)}"
                out.append(f"| {t} | {mode} | {c(sc['zh'])} | {c(sc['mix'])} | "
                           f"{sum(1 for x in allv if x >= 1)}/{len(allv)} | {allv.count(2)}/{len(allv)} |")
        out.append("")

    # 置信度门槛
    if judg:
        out += ["## 置信度门槛：没把握就不显示", "",
                "按显示部分的 token 几何平均概率设门槛，低于门槛的不显示。看能挡掉多少「0 分」、会误伤多少「2 分」。", "",
                "| 模型 | 门槛 | 显示条数 | 显示的里面 2/1/0 | 挡掉的里面 2/1/0 |", "|---|---|---|---|---|"]
        for t, (rows, _, _) in data.items():
            sc = []
            for r in rows:
                j = judg.get((r["id"], t, "cold"))
                c = confidence({**r["cold"], "_prefix": r["prefix"]})
                if j and c is not None:
                    sc.append((c, j[0]))
            if not sc:
                continue
            for th in (0.0, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4):
                shown = [v for c, v in sc if c >= th]
                hid = [v for c, v in sc if c < th]
                f = lambda v: f"{v.count(2)}/{v.count(1)}/{v.count(0)}"
                out.append(f"| {t} | {th} | {len(shown)}/{len(sc)} | {f(shown)} | {f(hid)} |")
        out.append("")

    # 逐条对照
    out += ["## 逐条续写（cold 模式，贪心解码，遇到换行停）", "",
            "表里是**实际会显示的灰字**：只取第一行、去掉和前文重复的开头、最多 12 个字并尽量在标点处断开"
            "（规则同原型的 `logic::clean_suggestion`）。完整的模型输出见各目录的 raw.jsonl。方括号里是人工评分。", ""]
    first = next(iter(data.values()))[0]
    hdr = "| id | 前文 | 参考 | " + " | ".join(data) + " |"
    out += [hdr, "|" + "---|" * (3 + len(data))]
    for i, r in enumerate(first):
        cells = []
        for t, (rows, _, _) in data.items():
            txt = display(rows[i]["prefix"], rows[i]["cold"]["text"]).replace("|", "\\|").strip()
            j = judg.get((r["id"], t, "cold"))
            cells.append(f"{txt}" + (f" **[{j[0]}]**" if j else ""))
        prefix = r["prefix"].replace("\n", "⏎")
        out.append(f"| {r['id']} | {prefix} | {r['reference']} | " + " | ".join(cells) + " |")
    out.append("")
    (RES / "summary.md").write_text("\n".join(out))
    print("\n".join(out[:40]))


if __name__ == "__main__":
    main()
