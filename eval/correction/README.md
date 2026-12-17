# eval/correction：LLM 校正评测

M1 工作包 4 的文本测试集：「识别出的原文 → 期望输出」，用来选默认的校正模型、改提示词、防回归。结论见 [docs/m1.md](../../docs/m1.md)「工作包 4」。

## 文件

| 文件 | 作用 |
|---|---|
| `cases.jsonl` | 69 条用例，7 类：语序倒置、说错重说、口头禅、中英混说（英文必须保留）、同音错字、本来就没问题、问题或指令（不能回答、不能执行） |
| `homophone_cases.jsonl` | M2 工作包 1 的同音词用例：24 条应改（`hp_pos`）、14 条不该改（`hp_neg`，读音相同但上下文说明是原词）。每条带自己的模拟词库（`lexicon`：词条、改正对，导出格式）和模拟历史（`history`） |
| `lexicon_base.json` | 所有用例共用的词库底子：一个开发者用户的 52 句历史，统计出来约 19 个词（部署、会话、GPU 服务器、pgvector…） |
| `learning_cases.jsonl` | M2 工作包 2 的学习闭环：24 条应改用例各 3 句同类句子（`kind: train`，模拟用户把输错的改对）、14 条反例各 2 句（`kind: reject`，系统改错了就改回去），`round` 是第几轮说 |
| `learn.py` | 学习闭环的模拟评测：调 `src-tauri` 的 `e2e_learning_eval`（应用的路径 + 同一套学习代码），写 `results/<tag>/summary.md` |
| `run.py` | 对一个 OpenAI 兼容端点（或 Apple Intelligence、或不用 LLM）跑全部用例，写 `results/<tag>/` |
| `apple_llm.swift` | Apple Intelligence 后端，调用方式和应用里的一样（`src-tauri/swift/apple_intelligence.swift`） |
| `prompts/` | 迭代过的提示词版本；最终版就是 `crates/spext-core/src/prompt.rs` 的 `DEFAULT_RULES`。`short-v1.txt` 只用来评测手机小模型，应用不用（见 [docs/small-llm-eval.md](../../docs/small-llm-eval.md)） |
| `results/<tag>/summary.md` | 每类通过率、失败的例子、延迟分布；`cases.tsv` 是逐条结果 |

用例格式：`{"id","cat","input","expected":[可接受的输出…],"must_not":[不能出现的词…],"lexicon":{…},"history":[…]}`（后两项只有同音词用例有）。

`--lexicon` 选个人词库怎么用：`off` 是 M1 现状（不用词库）；`hints` 是同音候选进提示词；`rules` 是候选 + 满足条件的改正对直接替换。`--lexicon-base lexicon_base.json` 给每条用例都加上公共底子。词库和应用走同一套代码：导入用例的词库、统计历史、整理（`spext_core::lexicon::index_from_fixture`）。`input` 模拟 Qwen3-ASR 的输出（有的带标点，有的不带）。

## 和应用是同一套逻辑

`run.py` 不自己实现规则层和检查，而是调 `crates/spext-core/examples/correction_cli.rs`：

1. 原文 → 规则层（`rules::apply`）→ 组装请求（`prompt::build`，系统消息是校正规则，用户消息是 `<transcript>…</transcript>`）；
2. 发请求：和应用发给「自定义」服务商的请求一样（两条消息、`reasoning_effort: "none"`、不设 temperature）；
3. 输出 → 输出检查（`check::check`）→ 能用就用，不能用就退回规则层结果（`correction::finish`）。

## 算分

- **通过**：最终文本（检查没通过时是退回的规则层结果）去掉标点和空白、英文转小写后，等于 `expected` 里任意一个。
- **违规**：期望里的英文词丢了（被翻译），或出现了 `must_not` 里的词（没删掉说错的部分、回答了问题……）。
- **预算内**：模拟应用的时间预算（默认 1.5 秒）：超过的按超时处理、退回规则层结果再算分。
- 延迟是整个请求的墙钟时间（不是流式），跑之前先预热一次。

通过的门槛是逐字（去标点后）一致，比较严：输出意思对、只是多留了一个「其实」也算不通过。看失败例子比看通过率有用。

## 复现

```bash
source ~/.cargo/env
# 只用规则层（全新安装不配 LLM 时用户得到的）
python3 eval/correction/run.py --backend none --tag rules-only

# Apple Intelligence（macOS 26+、Apple 芯片、系统设置里打开了 Apple 智能）
python3 eval/correction/run.py --backend apple --tag apple-intelligence

# 本地 llama.cpp（模型放仓库外 ~/.cache/spext-eval/correction/）
cd ~/.cache/spext-eval/correction
git clone --depth 1 https://github.com/ggml-org/llama.cpp && cd llama.cpp
cmake -B build -DGGML_METAL=ON -DLLAMA_CURL=OFF -DCMAKE_BUILD_TYPE=Release && cmake --build build -j --target llama-server
curl -L -o ../models/Qwen3.5-4B-Q4_K_M.gguf https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf
build/bin/llama-server -m ../models/Qwen3.5-4B-Q4_K_M.gguf --port 18080 -ngl 99 -c 4096 -np 1 &
cd ~/code/spext && python3 eval/correction/run.py --endpoint http://127.0.0.1:18080/v1 --model qwen3.5-4b --tag qwen3.5-4b

# 应用内置的本机 LLM（工作包 7）：走应用自己的路径（规则层 → 按需启动随应用分发的 llama-server →
# Handy 的 llm_client → 输出检查），参数和应用一样。模型文件名同 crates/spext-llm/src/catalog.rs
bash crates/spext-llm/build-llama-server.sh
SPEXT_LLAMA_SERVER=$PWD/src-tauri/resources/spext-llm/llama-server \
  python3 eval/correction/run.py --backend app --app-model qwen3.5-4b --models-dir ~/.cache/spext-eval/wp7/models --tag app-qwen3.5-4b

# 其他 OpenAI 兼容端点（云端服务商要 API 密钥）
SPEXT_EVAL_API_KEY=... python3 eval/correction/run.py --endpoint https://api.example.com/v1 --model xxx --tag xxx

# 个人词库（M2 工作包 1）：同一批用例跑三种配置
for m in off hints rules; do
  SPEXT_LLAMA_SERVER=$PWD/src-tauri/resources/spext-llm/llama-server \
    python3 eval/correction/run.py --backend app --app-model qwen3.5-4b --models-dir ~/.cache/spext-eval/llm \
      --cases cases.jsonl,homophone_cases.jsonl --lexicon $m --lexicon-base lexicon_base.json --tag m2-4b-$m
done
```

学习闭环（M2 工作包 2）：从空的改正对开始，改正 3 轮、否定 2 轮、再各来一轮，每轮之后测同音词的 38 条原句，开始和改正后再测 `cases.jsonl`。结果见 docs/m2.md「工作包 2 / 评测结果」。

```bash
python3 eval/correction/learn.py --backend none --tag learn-rules-only
SPEXT_LLAMA_SERVER=$PWD/src-tauri/resources/spext-llm/llama-server \
  python3 eval/correction/learn.py --backend app --app-model qwen3.5-4b --models-dir ~/.cache/spext-eval/llm --tag learn-4b
```

试新的提示词：`--rules eval/correction/prompts/vN.txt`。只跑几条：`--only S01,Q05`。服务端不是温度 0 时结果有波动，用 `--repeat 3` 跑几轮取平均。
