"""两个 llama-server（续写 2B / 0.8B、校正 4B）分别和一起跑时的内存（M3 工作包 1，docs/m3.md）。

参数和应用一致（crates/spext-llm/src/server.rs 的 server_args；续写加 for_completion 的参数）。GPU。
用法：python3 memory.py <续写模型 GGUF> <校正模型 GGUF>
RSS 含 mmap 进来的模型文件（可被系统回收）；footprint 是 macOS 记的物理占用（不含干净的 mmap 页）。
"""
import json, subprocess, sys, time, urllib.request
import os
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent.parent
SERVER = os.environ.get("SPEXT_LLAMA_SERVER") or str(ROOT / "src-tauri/resources/spext-llm/llama-server")
BASE = ["--host", "127.0.0.1", "--parallel", "1", "--temp", "0", "--chat-template-kwargs", '{"enable_thinking":false}',
        "--no-webui", "--no-slots", "--offline", "--cache-ram", "0", "--n-gpu-layers", "99"]
def start(model, port, ctx, extra):
    p = subprocess.Popen([SERVER, "--model", model, "--port", str(port), "--ctx-size", str(ctx)] + BASE + extra,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(600):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=1) as r:
                if r.status == 200: return p
        except Exception: time.sleep(0.1)
    raise SystemExit("server did not start")
def post(port, path, body):
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r: return json.load(r)
def rss(pid): return int(subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()) // 1024
def fp(pid):
    out = subprocess.run(["footprint", "-p", str(pid)], capture_output=True, text=True).stdout
    for l in out.splitlines():
        if "Footprint:" in l: return l.split("Footprint:")[1].strip()
    return "?"
comp_model, corr_model = sys.argv[1], sys.argv[2]
long = open(ROOT / "eval/autocomplete/long_context.txt", encoding="utf-8").read()
res = {}
procs = []
try:
    c = start(comp_model, 18601, 2048, ["--ctx-checkpoints", "8", "--checkpoint-min-step", "16"]); procs.append(c)
    res["completion_loaded"] = (rss(c.pid), fp(c.pid))
    cur = long[:300]
    for ch in long[300:600]:
        cur += ch
        post(18601, "/completion", {"prompt": cur, "n_predict": 1, "cache_prompt": True, "temperature": 0})
    res["completion_after_typing_300"] = (rss(c.pid), fp(c.pid))
    k = start(corr_model, 18602, 4096, []); procs.append(k)
    res["correction_loaded"] = (rss(k.pid), fp(k.pid))
    post(18602, "/v1/chat/completions", {"messages": [{"role": "system", "content": "把用户的口述整理成书面文字，只输出结果。"},
                                                     {"role": "user", "content": "嗯那个我们周三，不对，周四下午开会讨论一下向量数据库的选型"}], "max_tokens": 64})
    res["correction_after_request"] = (rss(k.pid), fp(k.pid))
    res["completion_with_correction"] = (rss(c.pid), fp(c.pid))
finally:
    for p in procs:
        p.terminate(); p.wait()
[print(k, v[0], "MB RSS,", v[1].split(" (")[0], "footprint") for k, v in res.items()]
