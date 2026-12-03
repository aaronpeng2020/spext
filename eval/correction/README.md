# eval/correction：LLM 校正评测

M1 工作包 4 的文本测试集：「识别出的原文 → 期望输出」，用来选默认的校正模型、改提示词、防回归。结论见 [docs/m1.md](../../docs/m1.md)「工作包 4」。

## 文件

| 文件 | 作用 |
|---|---|
| `cases.jsonl` | 69 条用例，7 类：语序倒置、说错重说、口头禅、中英混说（英文必须保留）、同音错字、本来就没问题、问题或指令（不能回答、不能执行） |
| `run.py` | 对一个 OpenAI 兼容端点（或 Apple Intelligence、或不用 LLM）跑全部用例，写 `results/<tag>/` |
| `apple_llm.swift` | Apple Intelligence 后端，调用方式和应用里的一样（`src-tauri/swift/apple_intelligence.swift`） |
| `prompts/` | 迭代过的提示词版本；最终版就是 `crates/spext-core/src/prompt.rs` 的 `DEFAULT_RULES` |
| `results/<tag>/summary.md` | 每类通过率、失败的例子、延迟分布；`cases.tsv` 是逐条结果 |

用例格式：`{"id","cat","input","expected":[可接受的输出…],"must_not":[不能出现的词…]}`。`input` 模拟 Qwen3-ASR 的输出（有的带标点，有的不带）。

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
```

试新的提示词：`--rules eval/correction/prompts/vN.txt`。只跑几条：`--only S01,Q05`。服务端不是温度 0 时结果有波动，用 `--repeat 3` 跑几轮取平均。
