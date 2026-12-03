# eval/autocomplete：联想补全续写模型评测

SPEXT v2 阶段 0 的联想补全部分：用 llama.cpp 跑续写型的基座模型，量中文和中英混写的续写质量、延迟、内存，试个人化上下文的效果。

结论见 [docs/phase0/autocomplete-prototype.md](../../docs/phase0/autocomplete-prototype.md)，汇总表见 [results/summary.md](results/summary.md)。

## 应用路径（M3 工作包 1）：`--backend app`

```bash
python3 run.py --backend app --models-dir ~/.cache/spext-eval/autocomplete/models --app-model qwen3.5-2b-base --tag app-2b
python3 run.py --backend app --models-dir ... --app-model qwen3.5-0.8b-base --app-cpu --tag app-0.8b-cpu
python3 run.py --backend app ... --tag app-2b --skip-run   # 改了评分后只重写报告
python3 memory.py <续写模型 GGUF> <校正模型 GGUF>          # 两个 llama-server 的内存
```

不自己起 llama-server，而是跑 `src-tauri` 的测试 `spext::autocomplete::tests::e2e_autocomplete_eval`：取窗口 → 个人化检索 → 提示词 → llama-server → 清理 → 置信度门槛，和应用同一份代码（`app_eval.py` 准备输入、算分、写 `results/<tag>/report.md` 和 `app.jsonl`）。情形：热缓存、新输入框、长文、长文接着打、个人化（虚构的 6 条历史；再混进校正评测的 207 句真实句子）、冷启动，以及长文里退格 / 插字 / 换框各重算多少 token。人工评分在 `judgments_app.tsv`（按 tag、id、灰字对上；灰字变了报告里会列出没评的）。结论见 [docs/m3.md](../../docs/m3.md)。

## 文件

| 文件 | 内容 |
|---|---|
| `prompts.jsonl` | 40 条前文：中文 20、中英混写 20；聊天（c）、邮件（e）、技术文档（d）、提需求（r）各 10。每条带一个合理的续写参考（只给人看，不参与打分） |
| `personal_prompts.jsonl` | 10 条个人化测试前文，每条有一个「只有个人数据里才有」的期望词（如 Qwen3-ASR、飞书、老周） |
| `personal_context.json` | 虚构的个人词库和 6 条最近输入 |
| `long_context.txt` | 约 1000 字的长文（取自 PLAN.md），模拟在长文档里续写 |
| `run.py` | 起一个 llama-server，按多种情形发流式请求并打点计时，写 `results/<tag>/` |
| `summarize.py` | 汇总成 `results/summary.md`：延迟分布、内存、个人化命中和串入、人工评分、置信度门槛、逐条对照 |
| `judgments.tsv` | 人工评分（2 = 通顺且贴合，1 = 能用但一般 / 偏题，0 = 不能用），评的是实际会显示的灰字 |
| `setup.sh` | 编 llama.cpp、下模型 |
| `results/<tag>/raw.jsonl` | 每条前文在各情形下的完整输出、每个 token 的时间和对数概率 |
| `results/<tag>/personal.jsonl` | 个人化测试的输出 |
| `results/<tag>/meta.json` | 模型、命令行、加载时间、内存 |
| `results/bench/llama-bench.md` | llama-bench 的前文处理和生成速度 |

## 测法

- 一次只起一个 llama-server，`-ngl 99`（GPU）或 `-ngl 0 -t 4`（纯 CPU 4 线程，粗略代表没有 GPU 加速的机器），`-c 4096 -np 1 --cache-ram 0`。
- 贪心解码（`temperature 0, top_k 1`），最多 24 个 token，遇到换行停，`n_probs 1` 顺带记录概率。
- 时间从发出请求算起，到收到第一个非空白片段（「首字」）、累计满 10 个字（汉字和英文词各算 1，标点不算）。模型已加载、已预热。不含停顿判定和读输入框的时间。
- 情形：

| 情形 | 做法 | 代表的场景 |
|---|---|---|
| cold | 不复用缓存 | 在一个新输入框里第一次停顿 |
| warm | 先发去掉最后 4 个字的前文，再发完整前文 | 接着打字后又停顿（前缀缓存命中） |
| personal | 前面加全部个人词库和最近输入（约 140 token） | 个人化，简单粗暴版 |
| rag | 只加和前文字面相关的历史句子 | 个人化，带检索 |
| long | 前面加约 700 token 的长文，不复用缓存 | 在长文档里第一次停顿 |
| longwarm | 长文 + warm | 长文档里接着打 |
| longback | 先发「前文 + 两个多余的字」，再发前文 | 用户按了退格，缓存要回退 |

## 复现

```bash
bash eval/autocomplete/setup.sh   # 编 llama.cpp（几分钟）、下模型（共约 7.5 GB）
cd eval/autocomplete
M=~/.cache/spext-eval/autocomplete/models
python3 run.py --model $M/Qwen3.5-0.8B-Base.Q8_0.gguf --tag q35-0.8b-q8
python3 run.py --model $M/Qwen3.5-2B-Base.Q4_K_M.gguf --tag q35-2b-q4
python3 run.py --model $M/Qwen3.5-2B-Base.Q4_K_M.gguf --tag q35-2b-q4-cpu4 --ngl 0 --threads 4 --modes cold,warm,long,longwarm,longback
python3 summarize.py
```

每个模型几十秒到两分钟。llama.cpp 用的是 `8c447d5`（2026-12-03）。
