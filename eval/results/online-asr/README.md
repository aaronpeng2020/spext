# 线上识别的端到端结果（M1 工作包 6）

本机 whisper.cpp v1.9.6 的 `whisper-server`（OpenAI 兼容接口，模型 ggml-large-v3-turbo-q5_0）识别 ASCEND 前 40 条混说短句，走应用自己的线上路径（`src-tauri/src/spext/asr.rs` 的 `e2e_online` 测试，release 构建）。说明和结论见 [docs/m1.md](../../../docs/m1.md) 工作包 6。

| 文件 | 配置 |
|---|---|
| `whispercpp-turbo-flac.tsv` | FLAC 上传（默认） |
| `whispercpp-turbo-wav.tsv` | WAV 上传 |
| `whispercpp-turbo-flac-zh-prompt.tsv` | FLAC + 中文提示词「以下是普通话和英文混合的句子，使用简体中文和标点。」 |

列：id、参考文本、识别结果（已过 Handy 的整理和 SPEXT 规则层）、请求用时（毫秒，本机回环）、上传字节数、录音秒数。算分：`python3 eval/results/online-asr/score.py eval/results/online-asr/*.tsv`（用 `eval/textnorm.py`，去口头禅后的 MER）。
