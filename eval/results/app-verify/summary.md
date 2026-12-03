# 应用识别路径验证（默认设置）

- 生成：`python eval/app_verify.py -n 20 --models qwen3-asr-0.6b qwen3-asr-1.7b`，2026-12-03
- 每条识别时应用按全新安装生成的默认设置：`{"selected_language": "zh", "chinese_script": "simplified", "spoken_languages": []}`（符合预期）
- 数据：ASCEND manifest 前 20 条；对照：阶段 0 评测 `transcribe-cli -l zh` 的结果（`eval/results/ascend/<模型>__zh.tsv`）
- 「和评测一致」按归一化后（繁转简、去标点、去口头禅）逐字相同计；MER 的算法同 score.py

| 模型 | 应用日志里的识别语言 | 和评测一致 | 应用 MER | 评测 MER（同几条） | 应用 vs 评测差异（MER） | 英文词召回 应用 / 评测 | 含繁体字的条数 |
|---|---|---|---|---|---|---|---|
| Qwen3-ASR 0.6B | zh (Selected) | 20/20 | 14.1% | 14.1% | 0.0% | 83% / 83% | 0 |
| Qwen3-ASR 1.7B | zh (Selected) | 20/20 | 11.0% | 11.0% | 0.0% | 86% / 86% | 0 |
