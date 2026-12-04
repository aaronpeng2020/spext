# 翻译评测（M4）

84 条用例（`cases.jsonl`），走应用自己的代码：`src-tauri` 的 `spext::translate::tests::e2e_translate_eval`
（默认忽略的测试）按需启动随应用分发的 llama-server，语音翻译走 `run_voice`（规则层 → 一次 LLM 调用校正 + 翻译 →
翻译的输出检查 → 不过就再要一次校正），文字翻译走 `translate_text`（长文按 `selection::run` 的规则分段）。
`run.py` 只调它、算分、写报告。

```bash
SPEXT_LLAMA_SERVER=src-tauri/resources/spext-llm/llama-server \
  python3 eval/translation/run.py --models-dir ~/.cache/spext-eval/correction-models --app-model qwen3.5-4b --tag app-4b
python3 eval/translation/run.py --tag app-4b --skip-run   # 只按 results/app-4b/app.jsonl 和 judgments_app-4b.tsv 重写报告
```

模型文件放在 `--models-dir` 里，文件名同应用的模型目录（`Qwen3.5-4B-Q4_K_M.gguf`、`Qwen3.5-2B-Q4_K_M.gguf`）。

## 用例

| 类别 | 条数 | 说明 |
|---|---|---|
| `zh2en` | 35 | 口语中文 → 英文：中英混说、个人术语（SPEXT、Qwen3-ASR、Tauri、GGUF）、口头禅、说错重说、问题和指令（要译不要答）、一段长的口述 |
| `en2zh` | 12 | 口语英文 → 中文：uh、改口、问题、指令 |
| `zh2ja` | 9 | 口语中文 → 日文 |
| `same` | 3 | 已经是目标语言（只校正） |
| `text_zh2en`、`text_en2zh`、`text_zh2ja` | 11、11、2 | 打字的书面句子（文字翻译）：通知、列表、Markdown、代码、「请把下面翻译成法语」「澳大利亚的首都是哪里」 |
| `long` | 1 | 344 字的中文长文 → 英文 |

每条有参考译文（`ref`，可以多个），有的有 `must_not`（出现就算违规：改口前的词、回答的内容）和 `terms`（个人词库里的术语）。

## 指标

- **chrF**（字符 n-gram F 值，n = 1..6，β = 2，和 sacrebleu 的 chrF 默认参数一样，`run.py` 里自己实现）：中日文不用分词，
  对一句话的短输入也稳定；BLEU 在中文上要先分词、短句常常是 0，不适合。参考译文只有一个人写的一种说法，
  chrF 对「换了个说法但意思对」的译文偏低，所以只用来横向比模型，好不好用看人工分。
- **人工分**（0–3）：`judgments_<tag>.tsv`，**只有一个人（Claude）打的**。3 意思对且自然；2 意思对、有小毛病；
  1 漏了或错了一部分；0 错了、没翻译或回答了问题。退回原文的条目不打分，`raw_ok` 标被拦下的原输出能不能用（1 = 误拦）。
- **输出检查**：拦截率、误拦、漏放（检查放过但人工分 0）、违规。
- **延迟**：按原文的语义单位分档；时间预算按应用的公式（3000 ms + 40 ms × 单位）模拟。
