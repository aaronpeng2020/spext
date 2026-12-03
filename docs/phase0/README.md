# 阶段 0 选型结论

> 2026-12-03。三个工作包的汇总，细节和证据见各自的文档。

| 事项 | 结论 | 依据 |
|------|------|------|
| 桌面端基座 | Fork Handy，按规划执行 | 没有做 Handy 和 hex 的上手试用对比；M1 直接在 Handy 上开工 |
| 默认识别模型 | 有 GPU 加速用 Qwen3-ASR 1.7B，否则用 0.6B；SenseVoice Small 只做极低配和 iPhone 键盘内的选项 | [asr-eval.md](asr-eval.md)，公开数据集实测 |
| iOS 方案 | 能做。iOS 26 及以上键盘内录音并用 SenseVoice Small 识别；要更准时由主应用跑 Qwen3-ASR 0.6B；更低版本跳转主应用或用线上识别 | [ios-feasibility.md](ios-feasibility.md)，模拟器实测加读代码 |
| 联想补全 | 能做，用 Rust 实现。默认续写模型 Qwen3.5-2B-Base，没有 GPU 加速用 0.8B；要有「没把握就不显示」的门槛 | [autocomplete-prototype.md](autocomplete-prototype.md)，模型实测，系统接口部分未跑 |
| Windows 上的联想补全 | 走 UI Automation，不做 TSF 输入法 | 只查了资料 |

## 还没验证的

这些都需要人来做，做之前相关结论是推断：

1. **个人评测集**：按 `eval/personal/sentences.md` 录 60 句，用同一套脚本跑。公开数据集的说话人口音和场景与实际使用不同。
2. **联想补全的系统接口**：给终端授予「辅助功能」和「输入监控」权限后，按 [autocomplete-prototype.md](autocomplete-prototype.md) 文末的步骤跑一遍。读输入框、拦截 Tab、写入、拼音组字检测都还没跑过。
3. **iPhone 真机**：键盘的内存上限、真机速度、后台保持麦克风能撑多久，步骤在 [ios-feasibility.md](ios-feasibility.md) 文末。需要开发者账号签名。
4. **线上识别模型和校正用的 LLM**：没有 API Key，没测。
5. **Windows**：识别模型和联想补全都没在 Windows 上测过。

第 1、4 项影响 M1 和 M2 的调优，第 2 项影响 M3，第 3 项影响 M6。都不阻塞 M1 开工。
