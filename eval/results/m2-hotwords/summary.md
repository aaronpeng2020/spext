# M2 热词实测（ASCEND，200 条）

- 音频：ASCEND test 集里 `eval/fetch_ascend.py -n 200` 取的 200 条（港科大学生的中英混说对话）。
- 模拟历史：同一个 test 集里**不在这 200 条里**的另外 1079 句参考文本（去掉带 `[...]` 标记的），当作这个用户以前说过的话。用 `crates/spext-core/examples/lexicon_hotwords.rs` 走应用同一套「从历史统计 → 整理 → 挑热词」，前 N 个当热词表（`related_N`）。
- 对照：`dev_40` 是 eval/correction/lexicon_base.json（一个开发者的历史）挑出的热词（只有 16 个够条件），和这批音频无关，用来看「词表和说的话无关时」的误插。
- 识别：transcribe.cpp 的 transcribe-cli，`-l zh`，`--vocabulary-file`；Qwen3-ASR 1.7B / 0.6B（Q8_0），M5 Max。
- 算分：`eval/hotword_score.py`。MER 去口头禅；命中 = 参考里出现的热词识别出来了几次；误插 = 识别结果里多出来的热词次数；「念词表被丢掉」= 结果按应用里 Handy 的 `echoes_vocabulary` 判为把词表念了出来（应用会丢掉这次结果），算分时当空结果。

| 模型 | 热词表 | 词数 | MER 不传 → 传 | 参考里出现 | 命中 不传 → 传 | 误插 不传 → 传 | 念词表被丢掉 | 耗时 不传 → 传 |
|---|---|---|---|---|---|---|---|---|
| qwen3-asr-1.7b | related_10 | 10 | 6.88% → 6.62% | 26 | 19 → 25 | 1 → 1 | 0 | 25.4s → 25.0s |
| qwen3-asr-1.7b | related_20 | 20 | 6.88% → 6.79% | 41 | 34 → 40 | 1 → 1 | 0 | 25.4s → 25.7s |
| qwen3-asr-1.7b | related_40 | 40 | 6.88% → 6.85% | 55 | 47 → 53 | 1 → 1 | 0 | 25.4s → 26.4s |
| qwen3-asr-1.7b | related_80 | 80 | 6.88% → 6.98% | 103 | 89 → 93 | 2 → 3 | 0 | 25.4s → 27.1s |
| qwen3-asr-1.7b | dev_40 | 16 | 6.88% → 7.01% | 0 | 0 → 0 | 0 → 1 | 0 | 25.4s → 26.1s |
| qwen3-asr-0.6b | related_10 | 10 | 9.07% → 9.20% | 26 | 19 → 25 | 1 → 2 | 2 | 15.5s → 14.6s |
| qwen3-asr-0.6b | related_20 | 20 | 9.07% → 9.04% | 41 | 31 → 37 | 1 → 5 | 1 | 15.5s → 15.4s |
| qwen3-asr-0.6b | related_40 | 40 | 9.07% → 9.30% | 55 | 43 → 50 | 1 → 3 | 1 | 15.5s → 15.7s |
| qwen3-asr-0.6b | related_80 | 80 | 9.07% → 9.36% | 103 | 79 → 88 | 1 → 4 | 1 | 15.5s → 15.9s |
| qwen3-asr-0.6b | dev_40 | 16 | 9.07% → 9.20% | 0 | 0 → 0 | 0 → 2 | 0 | 15.5s → 15.6s |

热词表（related_20）：

```
AI 没错 mean study 校服 Hongkong 男女 Kong Hong year major don sports work time parents tennis 机器人 kind school 
```
