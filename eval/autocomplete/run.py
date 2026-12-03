#!/usr/bin/env python3
"""联想补全续写评测：用 llama-server 跑基座模型，记录续写文本、首字延迟、出满 10 个字的时间、内存。

一次只起一个 llama-server（一个模型），对每条前文发流式 /completion 请求，按收到每个片段的时间打点。

用法：
  python3 run.py --model ~/.cache/spext-eval/autocomplete/models/Qwen3.5-0.8B-Base.Q8_0.gguf --tag q35-0.8b-q8
  python3 run.py ... --ngl 0 --threads 4 --tag q35-0.8b-q8-cpu4     # 纯 CPU

每条前文跑三种情形（--modes 可选）：
  cold      不复用 KV 缓存，整段前文重新算（第一次在某个输入框里停顿）
  warm      先发「前文去掉最后 4 个字」（模拟上一次停顿时已经发过的请求），再发完整前文，复用缓存
  personal  在前文前面加上个人词库和最近的历史输入（见 personal_context.json），不复用缓存
  rag       同上，但只带和前文相关的历史句子（简单的字面重合检索，见 rag_header）
  long      在前文前面加一段约 1000 字的长文（long_context.txt），不复用缓存：在一篇长文档里第一次停顿的情形
  longwarm  长文 + 前文，先发去掉最后 4 个字的版本，再发完整的：长文档里接着往下打
  longback  长文 + 前文，先发「前文 + 两个多打的字」，再发前文：用户删掉了两个字（退格），缓存要回退。
            Qwen3.5 是线性注意力和全注意力混合的结构，状态不能随便回退，要靠 llama-server 的上下文检查点

只用标准库。结果写到 results/<tag>/raw.jsonl 和 meta.json。

--backend app（M3 工作包 1）：走应用里的完整路径（src-tauri 的 spext::autocomplete），见 app_eval.py：
  python3 run.py --backend app --models-dir ~/.cache/spext-eval/autocomplete/models --app-model qwen3.5-2b-base --tag app-2b
"""
import argparse
import json
import os
import re
import signal
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOME = Path(os.environ.get("SPEXT_EVAL_HOME", Path.home() / ".cache/spext-eval")) / "autocomplete"
SERVER = HOME / "llama.cpp/build/bin/llama-server"

CJK = re.compile(r"[㐀-鿿豈-﫿]")
WORD = re.compile(r"[A-Za-z0-9_.%]+")


def units(text: str) -> int:
    """「字数」：一个汉字算 1，一个英文词 / 数字串算 1，标点和空格不算。"""
    return len(CJK.findall(text)) + len(WORD.findall(text))


def personal_header(ctx: dict) -> str:
    lines = ["我常用的词：" + "、".join(ctx["vocabulary"]), "我最近写过的话："]
    lines += ctx["history"]
    return "\n".join(lines) + "\n\n"


def bigrams(t: str) -> set:
    t = t.lower()
    grams = {t[i:i + 2] for i in range(len(t) - 1) if CJK.match(t[i]) and CJK.match(t[i + 1])}
    return grams | {w for w in WORD.findall(t) if len(w) > 1}


def rag_header(ctx: dict, prefix: str) -> str:
    """只带和前文相关的历史：和前文最后 30 个字至少共享 1 个汉字二元组或英文词的历史句子。
    词库只带出现在相关历史里的词。都不相关时返回空串（等于不加个人数据）。"""
    q = bigrams(prefix[-30:])
    hist = [h for h in ctx["history"] if bigrams(h) & q]
    if not hist:
        return ""
    vocab = [v for v in ctx["vocabulary"] if any(v in h for h in hist)]
    lines = (["我常用的词：" + "、".join(vocab)] if vocab else []) + ["我最近写过的话："] + hist
    return "\n".join(lines) + "\n\n"


def rss_mb(pid: int) -> float:
    out = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return round(int(out) / 1024, 1) if out else -1


def footprint_mb(pid: int):
    """macOS 的 phys_footprint（含 Metal 显存这类不计入 RSS 的内存）。拿不到返回 None。"""
    try:
        out = subprocess.run(["footprint", "-p", str(pid)], capture_output=True, text=True, timeout=20).stdout
    except Exception:
        return None
    m = re.search(r"Footprint:\s*([\d.]+)\s*([KMG]B)", out) or re.search(r"phys_footprint:\s*([\d.]+)\s*([KMG]B)", out)
    if not m:
        return None
    v, u = float(m.group(1)), m.group(2)
    return round(v * {"KB": 1 / 1024, "MB": 1, "GB": 1024}[u], 1)


def post_stream(port, body):
    """发流式请求，返回 (片段列表[(相对秒, 文本)], 最后的 timings)。"""
    body = dict(body, stream=True)
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}/completion",
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    t0 = time.perf_counter()
    pieces, timings = [], {}
    with urllib.request.urlopen(req, timeout=120) as r:
        for raw in r:
            line = raw.decode("utf-8", "replace").strip()
            if not line.startswith("data:"):
                continue
            d = json.loads(line[5:])
            if d.get("content"):
                lps = [c.get("logprob") for c in d.get("completion_probabilities", [])]
                pieces.append((time.perf_counter() - t0, d["content"], lps))
            if d.get("stop"):
                timings = d.get("timings", {})
                timings["stop_type"] = d.get("stop_type")
                break
    return pieces, timings, time.perf_counter() - t0


def measure(port, prompt, args, cache):
    body = {
        "prompt": prompt,
        "n_predict": args.n_predict,
        "temperature": 0,
        "top_k": 1,
        "stop": ["\n"],
        "cache_prompt": cache,
        "n_probs": 1,  # 顺便记下每个 token 的对数概率，用来试「没把握就不显示」的门槛
    }
    pieces, timings, total = post_stream(port, body)
    text, ttft, t10, acc = "", None, None, ""
    toks = []
    for t, c, lps in pieces:
        toks.append([c, round(lps[0], 3) if lps and lps[0] is not None else None])
        acc += c
        if ttft is None and c.strip():
            ttft = t
        if t10 is None and units(acc) >= 10:
            t10 = t
    text = acc
    return {
        "text": text,
        "ttft_ms": round(ttft * 1000, 1) if ttft is not None else None,
        "t10_ms": round(t10 * 1000, 1) if t10 is not None else None,
        "total_ms": round(total * 1000, 1),
        "units": units(text),
        "prompt_n": timings.get("prompt_n"),
        "prompt_ms": round(timings.get("prompt_ms", 0), 1),
        "predicted_n": timings.get("predicted_n"),
        "predicted_per_second": round(timings.get("predicted_per_second", 0), 1),
        "stop_type": timings.get("stop_type"),
        "tokens": toks,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--backend", choices=["server", "app"], default="server",
                    help="server：自己起 llama-server（阶段 0）；app：走应用的引擎（M3）")
    ap.add_argument("--model", help="--backend server：GGUF 文件")
    ap.add_argument("--tag", required=True)
    ap.add_argument("--models-dir", default=os.environ.get("SPEXT_AC_MODELS_DIR", ""), help="--backend app：放 GGUF 的目录")
    ap.add_argument("--app-model", default="qwen3.5-2b-base", help="--backend app：续写模型 id")
    ap.add_argument("--app-cpu", action="store_true", help="--backend app：纯 CPU")
    ap.add_argument("--threshold", type=float, default=0.3, help="--backend app：置信度门槛")
    ap.add_argument("--skip-run", action="store_true", help="--backend app：不重跑，只用已有的 app.jsonl 重写报告")
    ap.add_argument("--port", type=int, default=18080)
    ap.add_argument("--ngl", type=int, default=99)
    ap.add_argument("--threads", type=int, default=0)
    ap.add_argument("--n-predict", type=int, default=24)
    ap.add_argument("--modes", default="cold,warm,personal,rag,long,longwarm,longback")
    ap.add_argument("--extra", default="", help="额外的 llama-server 参数")
    args = ap.parse_args()
    if args.backend == "app":
        import app_eval
        app_eval.run(args)
        return
    if not args.model:
        sys.exit("--backend server 需要 --model")

    out = HERE / "results" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    prompts = [json.loads(l) for l in open(HERE / "prompts.jsonl")]
    pprompts = [json.loads(l) for l in open(HERE / "personal_prompts.jsonl")]
    pctx = json.load(open(HERE / "personal_context.json"))
    header = personal_header(pctx)
    long_ctx = (HERE / "long_context.txt").read_text()
    modes = args.modes.split(",")

    cmd = [str(SERVER), "-m", args.model, "--port", str(args.port), "-ngl", str(args.ngl),
           "-c", "4096", "-np", "1", "--no-webui",
           # 不要 llama-server 自带的「内存里存多份前文缓存」（默认最多 8 GB）：产品里是进程内直接调 llama.cpp，
           # 只保留当前这一份 KV。内存数字才接近产品。同一份 KV 的前缀复用（cache_prompt）不受影响。
           "--cache-ram", "0"]
    if args.threads:
        cmd += ["-t", str(args.threads), "-tb", str(args.threads)]
    if args.extra:
        cmd += args.extra.split()
    log = open(out / "server.log", "w")
    t_load = time.perf_counter()
    srv = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    try:
        for _ in range(600):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{args.port}/health", timeout=1) as r:
                    if r.status == 200:
                        break
            except Exception:
                time.sleep(0.1)
        else:
            sys.exit("llama-server 没起来，看 server.log")
        load_s = time.perf_counter() - t_load
        mem_loaded = {"rss_mb": rss_mb(srv.pid), "footprint_mb": footprint_mb(srv.pid)}
        # 预热：Metal 编译 kernel 等一次性开销不计入
        for _ in range(2):
            measure(args.port, "你好，今天", args, False)

        rows = []
        for p in prompts:
            r = {"id": p["id"], "lang": p["lang"], "scene": p["scene"], "prefix": p["prefix"], "reference": p["reference"]}
            if "cold" in modes:
                r["cold"] = measure(args.port, p["prefix"], args, False)
            if "warm" in modes:
                measure(args.port, p["prefix"][:-4], args, True)  # 上一次停顿时发过的请求
                r["warm"] = measure(args.port, p["prefix"], args, True)
            if "personal" in modes:
                r["personal"] = measure(args.port, header + p["prefix"], args, False)
            if "rag" in modes:
                r["rag"] = measure(args.port, rag_header(pctx, p["prefix"]) + p["prefix"], args, False)
            if "long" in modes:
                r["long"] = measure(args.port, long_ctx + p["prefix"], args, False)
            if "longwarm" in modes:
                measure(args.port, long_ctx + p["prefix"][:-4], args, True)
                r["longwarm"] = measure(args.port, long_ctx + p["prefix"], args, True)
            if "longback" in modes:
                measure(args.port, long_ctx + p["prefix"] + "了吗", args, True)
                r["longback"] = measure(args.port, long_ctx + p["prefix"], args, True)
            rows.append(r)
            print(p["id"], json.dumps({m: r[m]["text"] for m in modes if m in r}, ensure_ascii=False), flush=True)
        prow = []
        if "personal" in modes:
            for p in pprompts:
                base = measure(args.port, p["prefix"], args, False)
                pers = measure(args.port, header + p["prefix"], args, False)
                rag = measure(args.port, rag_header(pctx, p["prefix"]) + p["prefix"], args, False)
                prow.append({**p, "base": base, "personal": pers, "rag": rag,
                             "hit_base": p["expect"] in base["text"], "hit_personal": p["expect"] in pers["text"],
                             "hit_rag": p["expect"] in rag["text"]})
                print(p["id"], base["text"], "|", pers["text"], flush=True)
        mem_after = {"rss_mb": rss_mb(srv.pid), "footprint_mb": footprint_mb(srv.pid)}
    finally:
        srv.send_signal(signal.SIGINT)
        try:
            srv.wait(10)
        except subprocess.TimeoutExpired:
            srv.kill()

    with open(out / "raw.jsonl", "w") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    with open(out / "personal.jsonl", "w") as f:
        for r in prow:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    meta = {"model": Path(args.model).name, "model_mb": round(Path(args.model).stat().st_size / 2**20),
            "cmd": " ".join(cmd[1:]).replace(str(Path.home()), "~"), "load_s": round(load_s, 2),
            "mem_loaded": mem_loaded, "mem_after": mem_after, "n_predict": args.n_predict}
    json.dump(meta, open(out / "meta.json", "w"), ensure_ascii=False, indent=1)
    print(json.dumps(meta, ensure_ascii=False))


if __name__ == "__main__":
    main()
