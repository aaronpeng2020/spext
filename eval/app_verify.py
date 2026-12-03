#!/usr/bin/env python3
"""用 SPEXT 应用自己的转写代码识别几条 ASCEND 音频，确认「全新安装的默认设置」真的生效。

不是重新评测：目的是确认应用的识别路径（设置 → 语言选择 → transcribe.cpp → 后处理：
繁简转换、去口头禅……）在默认设置下得到的文本，和阶段 0 评测脚本直接调
transcribe-cli `-l zh` 的结果（eval/results/ascend/<模型>__zh.tsv）基本一致。

做法：
1. 把编好的应用（release 版 `handy` 可执行文件）复制到工作目录，旁边放 `portable` 标记，
   应用就把设置、模型、日志都放在旁边的 Data/ 里，不碰本机已装应用的数据。
2. 每次都删掉 Data/settings_store.json，让应用按「全新安装」生成默认设置，
   并检查生成的默认设置（识别语言 zh、输出简体）。
3. 用应用的命令行 `--transcribe-file <wav> --model <id> --json`（和按快捷键录音后走的是同一个
   TranscriptionManager::transcribe）逐条识别，从应用日志里取「Transcription language」确认语言。
4. 和评测结果逐条比，写 eval/results/app-verify/summary.md。

用法（先 `cd src-tauri && cargo build --release`，模型文件放进 <工作目录>/Data/models/ 或
$SPEXT_EVAL_HOME/models/，音频用 eval/fetch_ascend.py 取）：
    python eval/app_verify.py -n 20 --models qwen3-asr-0.6b qwen3-asr-1.7b
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

from common import DATA_DIR, EVAL_DIR, MODELS_DIR, RESULTS_DIR, WORK, load_models, read_jsonl
from textnorm import edit_ops, en_word_hits, normalize

REPO = EVAL_DIR.parent
DEFAULT_BIN = REPO / "src-tauri" / "target" / "release" / "handy"


def mer(pairs: list[tuple[str, str]]) -> float:
    errs = total = 0
    for ref, hyp in pairs:
        r, h = normalize(ref, drop_fillers=True), normalize(hyp, drop_fillers=True)
        errs += sum(edit_ops(r, h))
        total += len(r)
    return errs / max(total, 1)


def en_recall(pairs: list[tuple[str, str]]) -> float:
    hit = tot = 0
    for ref, hyp in pairs:
        h, t = en_word_hits(normalize(ref, True), normalize(hyp, True))
        hit += h
        tot += t
    return hit / max(tot, 1)


def has_traditional(text: str) -> bool:
    try:
        from opencc import OpenCC  # 评测的 venv 里有
    except ImportError:
        return False
    return OpenCC("t2s").convert(text) != text


def setup_app(bin_path: Path, work: Path, files: list[str]) -> Path:
    work.mkdir(parents=True, exist_ok=True)
    app = work / "handy"
    shutil.copy2(bin_path, app)
    (work / "portable").write_text("Handy Portable Mode")
    models = work / "Data" / "models"
    models.mkdir(parents=True, exist_ok=True)
    for f in files:
        dst = models / f
        if dst.exists():
            continue
        src = MODELS_DIR / f
        if not src.exists():
            sys.exit(f"缺模型文件 {f}：放到 {models} 或 {MODELS_DIR}（eval/fetch_models.py）")
        os.link(src, dst)
    return app


def fresh_settings(work: Path) -> None:
    """删掉设置文件，应用下次启动时按全新安装生成。"""
    (work / "Data" / "settings_store.json").unlink(missing_ok=True)


def read_settings(work: Path) -> dict:
    store = work / "Data" / "settings_store.json"
    return json.loads(store.read_text())["settings"]


def model_ids(app: Path) -> dict[str, str]:
    out = subprocess.run([str(app), "--list-models", "--json"], capture_output=True, text=True, check=True)
    return {m["filename"]: m["id"] for m in json.loads(out.stdout)}


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", type=Path, default=DEFAULT_BIN, help="应用可执行文件（release 版）")
    ap.add_argument("--work", type=Path, default=WORK / "app-verify", help="便携模式的工作目录")
    ap.add_argument("--manifest", type=Path, default=DATA_DIR / "ascend" / "manifest.jsonl")
    ap.add_argument("-n", type=int, default=20, help="取 manifest 前几条（默认 20）")
    ap.add_argument("--models", nargs="+", default=["qwen3-asr-0.6b", "qwen3-asr-1.7b"])
    args = ap.parse_args()

    catalog = {m["key"]: m for m in load_models()}
    models = [catalog[k] for k in args.models]
    app = setup_app(args.bin, args.work, [m["file"] for m in models])
    items = read_jsonl(args.manifest)[: args.n]

    ids = model_ids(app)
    # 每条识别前删设置文件，识别后读回应用按全新安装生成的设置
    # （--list-models 退出太快，设置文件可能来不及落盘，所以在识别之后读）
    seen_defaults: set[str] = set()
    keys = ("selected_language", "chinese_script", "spoken_languages")

    out_dir = RESULTS_DIR / "app-verify"
    out_dir.mkdir(parents=True, exist_ok=True)
    report = [
        "# 应用识别路径验证（默认设置）",
        "",
        f"- 生成：`python eval/app_verify.py -n {args.n} --models {' '.join(args.models)}`，"
        f"{time.strftime('%Y-%m-%d')}",
        "DEFAULTS_LINE",
        f"- 数据：ASCEND manifest 前 {len(items)} 条；对照：阶段 0 评测 `transcribe-cli -l zh` 的结果"
        "（`eval/results/ascend/<模型>__zh.tsv`）",
        "- 「和评测一致」按归一化后（繁转简、去标点、去口头禅）逐字相同计；MER 的算法同 score.py",
        "",
        "| 模型 | 应用日志里的识别语言 | 和评测一致 | 应用 MER | 评测 MER（同几条） | 应用 vs 评测差异（MER） | 英文词召回 应用 / 评测 | 含繁体字的条数 |",
        "|---|---|---|---|---|---|---|---|",
    ]
    detail: list[str] = []
    all_ok = True
    for m in models:
        model_id = ids.get(m["file"])
        if not model_id:
            sys.exit(f"应用里找不到 {m['file']}")
        with open(EVAL_DIR / "results" / "ascend" / f"{m['key']}__zh.tsv", encoding="utf-8") as f:
            ref_hyp = {r["id"]: r for r in csv.DictReader(f, delimiter="\t")}
        rows = []
        langs: set[str] = set()
        for it in items:
            fresh_settings(args.work)  # 每条都是全新安装的默认设置
            p = subprocess.run(
                [str(app), "--transcribe-file", it["wav"], "--model", model_id, "--json"],
                capture_output=True,
                text=True,
            )
            if p.returncode != 0:
                sys.exit(f"{it['id']} 识别失败：{p.stderr[-2000:]}")
            text = json.loads(p.stdout.strip().splitlines()[-1])["text"]
            settings = read_settings(args.work)
            seen_defaults.add(json.dumps({k: settings.get(k) for k in keys}, ensure_ascii=False))
            log = p.stderr + "".join(
                f.read_text(errors="ignore") for f in (args.work / "Data" / "logs").glob("*.log")
            )
            found = re.findall(r"Transcription language: (\S+) \((\w+)\)", log)
            if found:
                langs.add(f"{found[-1][0]} ({found[-1][1]})")
            for f in (args.work / "Data" / "logs").glob("*.log"):
                f.unlink()
            ev = ref_hyp[it["id"]]["hyp"]
            same = normalize(text, True) == normalize(ev, True)
            rows.append((it["id"], it["ref"], ev, text, same))
            print(f"[{m['key']}] {it['id']} {'=' if same else '≠'} {text}")
        app_pairs = [(r[1], r[3]) for r in rows]
        ev_pairs = [(r[1], r[2]) for r in rows]
        same_n = sum(r[4] for r in rows)
        trad = sum(has_traditional(r[3]) for r in rows)
        diff = mer([(r[2], r[3]) for r in rows])
        lang_str = ", ".join(sorted(langs)) or "（日志里没找到）"
        all_ok &= langs == {"zh (Selected)"}
        report.append(
            f"| {m['name']} | {lang_str} | {same_n}/{len(rows)} | {mer(app_pairs) * 100:.1f}% | "
            f"{mer(ev_pairs) * 100:.1f}% | {diff * 100:.1f}% | "
            f"{en_recall(app_pairs) * 100:.0f}% / {en_recall(ev_pairs) * 100:.0f}% | {trad} |"
        )
        diffs = [r for r in rows if not r[4]]
        if diffs:
            detail += ["", f"### {m['name']}：和评测不一致的条目", "", "| id | 参考 | 评测（-l zh） | 应用 |", "|---|---|---|---|"]
            detail += [f"| {r[0]} | {r[1]} | {r[2]} | {r[3]} |" for r in diffs]

    expected = json.dumps(
        {"selected_language": "zh", "chinese_script": "simplified", "spoken_languages": []},
        ensure_ascii=False,
    )
    ok_defaults = seen_defaults == {expected}
    all_ok &= ok_defaults
    shown = "；".join(f"`{d}`" for d in sorted(seen_defaults))
    report[report.index("DEFAULTS_LINE")] = (
        f"- 每条识别时应用按全新安装生成的默认设置：{shown}"
        + ("（符合预期）" if ok_defaults else "（**不符合预期**）")
    )
    (out_dir / "summary.md").write_text("\n".join(report + detail) + "\n", encoding="utf-8")
    print("\n".join(report))
    print(f"\n写出 {out_dir / 'summary.md'}")
    return 0 if all_ok else 1


if __name__ == "__main__":
    sys.exit(main())
