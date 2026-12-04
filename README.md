<p align="center">
  <img src="assets/brand/app-icon.svg" width="112" alt="SPEXT" />
</p>

<h1 align="center">SPEXT</h1>

<p align="center">开源的 AI 输入助手：说话就能打字，打字还有联想。默认全部在本机处理。</p>

<p align="center">
  中文 · <a href="README.en.md">English</a> · <a href="https://www.spext.ai/">官网</a> · <a href="docs/user-guide.md">使用说明</a>
</p>

---

SPEXT 是一个覆盖 macOS、Windows 和 iPhone 的输入助手。按住快捷键说话，松开后文字直接输入到光标处；在任何输入框里打字时，它能按你的用词习惯给出灰色的联想，按 Tab 接受。它特别照顾**说中文和中英混说**的人，并且会从你的修改里学习，越用越准。

> **现在是测试版（2.0.0-beta.1）**。还没有正式发布，下面的各平台状态如实写了验证到什么程度。

## 主要功能

- **语音输入**：本机识别（Qwen3-ASR、SenseVoice、Whisper 等，可选），中英混说也准；可选云端识别。
- **自动整理**：用 LLM 去掉口头禅、理顺语序、加标点，改坏原意时退回原文，一键粘贴原文。可以用电脑上内置的模型，也可以接自己的云端服务。
- **输入模式**：每个模式一组快捷键、一套提示词，比如「听写」「听写并校正」「说中文出英文」。
- **个人词库和学习**：人名、术语按拼音匹配同音词；你在历史里改过的字会被记住，下次自动改对。
- **联想补全**：在别的应用里打字时显示灰字联想，Tab 接受（macOS；Windows 实验性）。
- **翻译**：语音直接翻译输出；选中一段文字按快捷键翻译替换。
- **多端同步**：历史、词库、改正记录、模式在设备之间同步，端到端加密，服务器只存密文（服务器自己部署）。
- **iPhone 键盘**：键盘里直接听写，本机识别、校正、翻译、英文联想（开发中，还没有上架）。

## 下载和安装

第一个测试版是 [2.0.0-beta.1](https://github.com/aaronpeng2020/spext/releases/tag/v2.0.0-beta.1)（2026-12-04，未签名）。它标成了预发布，所以 [Releases](https://github.com/aaronpeng2020/spext/releases) 页面上的「Latest」仍是已停止维护的旧版 v1.0.5，不要装错。

| 平台                               | 安装包                               |
| ---------------------------------- | ------------------------------------ |
| macOS（Apple 芯片，macOS 11 以上） | `SPEXT_<版本>_macos-arm64.dmg`       |
| Windows 10 / 11（x64）             | `SPEXT_<版本>_windows-x64-setup.exe` |
| iPhone                             | 还没有，见下面的各平台状态           |

**未签名的版本**：文件名里带 `_unsigned` 的安装包没有经过 Apple 公证或 Windows 代码签名。

- macOS 第一次打开会提示「无法验证开发者」：到「系统设置 → 隐私与安全性」点「仍要打开」；或者在终端执行 `xattr -dr com.apple.quarantine /Applications/SPEXT.app`。
- Windows 会出现 SmartScreen「Windows 已保护你的电脑」：点「更多信息 → 仍要运行」。
- 请用发布页的 `SHA256SUMS.txt` 核对下载的文件。

Intel Mac 暂时没有安装包（本机内置的 LLM 在 Intel 上只能用 CPU，太慢），可以从源码构建。

## 快速上手

1. 打开 SPEXT，按引导授予**麦克风**和**辅助功能**权限（用来把文字输入到其他应用）。
2. 下载推荐的识别模型（说中文推荐 Qwen3-ASR；下载失败时可以改从国内镜像下载）。
3. 按住默认快捷键说话，松开即输入。要自动整理文字，在「模式」里选「听写并校正」，并在设置里下载本机 LLM 或填写云端服务的 API Key（API Key 存在系统钥匙串里）。
4. 更多：[使用说明](docs/user-guide.md)（权限、各功能、快捷键一览、常见问题）。

## 隐私

- **默认全部在本机**：识别、校正（本机 LLM）、联想补全、词库和历史都在你的电脑上，不上传。
- **只有你自己打开的功能才会联网**：云端 LLM / 云端识别（音频或文字发给你填写的服务商）、多端同步（只传密文到你自己部署的服务器）、下载模型（从 Hugging Face 或你选的镜像）。
- **SPEXT 不收集任何数据**：没有统计、没有崩溃上报、没有遥测；自动更新现在是关闭的。
- 详见 [隐私说明](docs/privacy.md)。

## 各平台状态

| 平台                    | 状态                                                                                                                                                                                                           |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **macOS（Apple 芯片）** | 主力平台，开发和自动化测试都在这里做。还没有在真机上完整试用过：联想补全、选中文字翻译、「修正上一句」在各种真实应用里的表现，两台电脑之间的同步，都待实测（见 [发布前检查清单](docs/release-checklist.md)）。 |
| **Windows x64**         | 能构建、能安装，自动化测试在 GitHub Actions 的 Windows 虚拟机上跑；**还没在真机上完整试用过**。联想补全是**实验性**的，只在记事本等少数应用里验证过。                                                          |
| **iPhone**              | 应用和键盘只在**模拟器**里验证过，没有真机测试，没有 TestFlight。                                                                                                                                              |
| Intel Mac、Linux        | 没有安装包。Linux 沿用 Handy 的代码，能从源码构建，但我们没有测试。                                                                                                                                            |

## 从源码构建

需要 Rust stable 和 [Bun](https://bun.sh/)；平台细节见 [BUILD.md](BUILD.md)。

```bash
bun install
bash crates/spext-llm/build-llama-server.sh   # 本机内置 LLM 用的 llama-server（Windows 用 .ps1）
bun run tauri dev                             # 开发模式
bash scripts/spext/check-release-resources.sh source   # 打包前检查必须的资源
bun run tauri build                           # 打包
```

iOS 的构建见 [ios/README.md](ios/README.md)，发布流程见 [docs/release-checklist.md](docs/release-checklist.md)。

## 文档

| 文档                                          | 内容                                                                       |
| --------------------------------------------- | -------------------------------------------------------------------------- |
| [使用说明](docs/user-guide.md)                | 安装、权限、各功能、快捷键、常见问题                                       |
| [隐私说明](docs/privacy.md)                   | 哪些数据在本机、哪些会发给谁                                               |
| [同步设置](docs/sync-setup.md)                | 部署同步服务器、配对设备                                                   |
| [更新记录](CHANGELOG.md)                      | 每个版本改了什么                                                           |
| [规划](docs/PLAN.md)                          | 需求、选型、架构、路线图（M1～M7 的开发记录在 `docs/m1.md`～`docs/m7.md`） |
| [发布前检查清单](docs/release-checklist.md)   | 发版步骤、发版前要在真机上验证的项目                                       |
| [跟进上游](docs/upstream.md)                  | 和 Handy 的关系、改过哪些上游文件                                          |
| [贡献](CONTRIBUTING.md) · [安全](SECURITY.md) | 怎么参与、怎么报告漏洞                                                     |
| [第三方许可证](THIRD_PARTY_NOTICES.md)        | 用到的开源项目和模型的许可证                                               |

## 致谢

- SPEXT 的桌面端 Fork 自 [Handy](https://github.com/cjpais/Handy)（作者 CJ Pais，MIT 许可），仓库保留了 Handy 的提交历史。
- iPhone 端的听写底层来自 [hex](https://github.com/anomalyco/hex)（MIT 许可）。
- 还要感谢 [llama.cpp](https://github.com/ggml-org/llama.cpp)、ggml、Whisper、Qwen、SenseVoice、Silero VAD、jieba 等项目，完整列表见 [第三方许可证](THIRD_PARTY_NOTICES.md)。

**SPEXT 不是 Handy 或 hex 的官方版本**，与它们的作者没有隶属或背书关系。Handy 的名称和图标不在其开源授权范围内，SPEXT 使用自己的名称和图标。

## 旧版本（v1）

旧版是一个基于 OpenAI Whisper API 的 Windows 语音输入工具（C# / WPF），已于 2026-12 归档，不再维护：源码在 [`legacy/v1` 分支](https://github.com/aaronpeng2020/spext/tree/legacy/v1)，最后的安装包是 [Releases](https://github.com/aaronpeng2020/spext/releases) 里的 v1.0.5。

## 许可

[MIT](LICENSE)，其中保留了 Handy 的原始版权声明。第三方组件和模型的许可证见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
