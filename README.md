# SPEXT

> 🚧 **重构中** — SPEXT 正在重新设计和构建，本仓库 `main` 分支已清空，新版本将在这里开发。
>
> 官网：<https://www.spext.ai/>

## v2 规划

新版是一个覆盖 Windows、macOS、iOS 的开源 AI 输入助手：语音输入加打字时的 Tab 联想补全，主打中英混说识别、结合个人历史的自动校正、翻译和多端同步。详见 [docs/PLAN.md](docs/PLAN.md)。

## 旧版本（v1，已停止维护）

旧版是一个基于 OpenAI Whisper API 的 Windows 语音输入工具（C# / WPF / .NET Core 3.1），已于 2026-12 归档，不再维护。

- 完整源码：[`legacy/v1` 分支](https://github.com/aaronpeng2020/spext/tree/legacy/v1)
- 最终快照标签：[`v1-legacy-final`](https://github.com/aaronpeng2020/spext/tree/v1-legacy-final)
- 历史安装包：[Releases](https://github.com/aaronpeng2020/spext/releases)（最后一版 v1.0.5）

## 基于 Handy

SPEXT v2 的桌面端 Fork 自 [Handy](https://github.com/cjpais/Handy)（作者 CJ Pais，MIT 许可），仓库根目录就是 Handy 的代码并保留了上游提交历史。我们跟进上游的方式和对上游文件的改动记录在 [docs/upstream.md](docs/upstream.md)。

感谢 Handy 及其贡献者，也感谢 Handy 所依赖的 Whisper、ggml、Silero VAD 等项目。Handy 原来的说明文档见上游仓库的 [README](https://github.com/cjpais/Handy/blob/main/README.md)。

SPEXT 不是 Handy 的官方版本，与 Handy 及其作者没有隶属或背书关系。Handy 的名称、Logo、图标等品牌素材不属于开源授权范围，SPEXT 正式发布前会全部换成自己的。

## 许可

MIT，见 [LICENSE](LICENSE)。其中保留了 Handy 的原始版权声明。
