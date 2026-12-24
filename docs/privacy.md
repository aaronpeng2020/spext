# 隐私说明（草稿）

[中文](#中文) · [English](#english)

> 草稿，2026-12。适用于 SPEXT 2（桌面端 macOS / Windows、iPhone 应用和键盘）。正式发布前由项目维护者确认。

## 中文

### 一句话

SPEXT 默认在你的设备上处理语音和文字，**不收集任何数据**：没有使用统计、没有崩溃上报、没有遥测，也没有 SPEXT 自己的服务器。只有你自己打开、自己填写地址的功能才会把数据发出去，发给你选的服务。

### 在你设备上处理和保存的

| 内容 | 存在哪 | 说明 |
|------|--------|------|
| 录音 | 应用数据目录 | 桌面端保留录音文件，可以在设置里设保留时间或关掉；iPhone 不保留录音 |
| 识别结果、校正后的文字、你改过的文字、译文 | 本机的 SQLite 数据库（历史） | 可以在历史里删除 |
| 个人词库、改正记录、接受过的联想 | 本机数据库 | 用来让识别和联想更准 |
| 设置、模式和提示词 | 本机设置文件 | 不含 API Key |
| API Key、同步密钥 | 系统钥匙串（macOS / iOS）、凭据管理器（Windows） | 设置文件、日志、导出的内容里都没有 |
| 下载的识别模型、LLM 模型 | 应用数据目录 | |
| 日志 | 本机日志目录 | 只在本机，不上传；API Key 在日志里打码 |

- **识别**默认用本机模型；**校正、翻译、联想补全**可以用电脑上内置的 LLM（llama-server，只在 `127.0.0.1` 上监听，别的设备连不上）。
- **联想补全**和**选中文字翻译**会读取当前输入框里光标前后的文字（macOS 用辅助功能，Windows 用 UI Automation），联想只在本机处理；文字翻译用的是你选的 LLM（本机或云端）。密码框不读：macOS 系统不提供密码框的内容，Windows 上按输入框的「密码」属性跳过。可以按应用关掉联想。
- iPhone 上苹果语音识别作为备用时，只用**设备端**识别（`requiresOnDeviceRecognition`），不会发给苹果的服务器。

### 只有你打开时才会联网的

| 功能 | 发给谁 | 发什么 |
|------|--------|--------|
| 下载模型 | Hugging Face（`huggingface.co`）、Handy 项目的模型服务器（`blob.handy.computer`），或你选的镜像（`hf-mirror.com`） | 下载请求（对方能看到你的 IP 和下载的是哪个模型），不发送你的数据 |
| 云端 LLM（校正、翻译） | 你填写的服务商（OpenAI、Anthropic、Groq、OpenRouter、DeepSeek 等，或你自定义的地址） | 识别出的文字、提示词；开了个人词库提示时还有词库里相关的几个词；选中文字翻译时是选中的文字。请求头里带 SPEXT 的项目地址作为来源标识，不含你的身份信息 |
| 线上识别 | 你填写的识别服务商 | 这次录音的音频 |
| 自建识别翻译服务（桌面端） | 你填写的地址 | 这次录音的音频；语音翻译时识别出的文字，选中文字翻译时选中的文字 |
| iPhone 键盘的联想（桌面端的联想只用本机模型） | 你填写的 `/v1/completions` 地址 | 光标前的一段文字 |
| 多端同步 | **你自己部署**的同步服务器 | 只有密文。服务器看得到：设备数量和设备 id、每条记录的大小和更新时间、同步的时间和你的 IP；看不到内容（加密密钥只在你的设备上，见 [同步协议](sync-protocol.md) 的威胁模型） |
| 自动更新（**现在关闭**） | GitHub（`github.com`） | 打开后会定期请求更新清单，GitHub 能看到你的 IP 和当前版本 |

这些服务商怎么处理你的数据，以它们自己的隐私政策为准。用云端服务前请先看清楚。

### SPEXT 不做的事

- 不收集、不上传使用数据、崩溃报告或任何统计（我们检查过代码，包括从 Handy 继承来的部分，见 [m7.md](m7.md)「隐私检查」）。
- 没有账号，没有 SPEXT 自己的服务器。
- 不出售、不分享任何数据（我们根本拿不到）。

### 你的控制

- 删除历史、词库、录音：应用里的历史页、词库页、设置；或者删除应用数据目录（macOS `~/Library/Application Support/ai.spext.app`，Windows `%APPDATA%\ai.spext.app`）。
- 删除 API Key：在设置里清空；钥匙串里的条目名是 `ai.spext.app`（API Key）和 `ai.spext.app.sync`（同步密钥）。
- 停止同步：同步页「停止同步」；服务器上的数据由你自己的服务器管理。

### 联系

有问题请在 [GitHub Issues](https://github.com/aaronpeng2020/spext/issues) 提出；安全问题见 [SECURITY.md](../SECURITY.md)。

---

## English

### In short

SPEXT processes your speech and text on your device by default and **collects nothing**: no usage statistics, no crash reporting, no telemetry, and SPEXT has no servers of its own. Data only leaves your device for features you turn on, sent to services you choose.

### Processed and stored on your device

| What | Where | Notes |
|------|-------|-------|
| Recordings | App data folder | Kept on desktop, with a configurable retention period; not kept on iPhone |
| Transcripts, corrected text, your edits, translations | Local SQLite database (history) | Can be deleted in History |
| Personal lexicon, corrections, accepted suggestions | Local database | Used to improve recognition and suggestions |
| Settings, modes and prompts | Local settings file | Contains no API keys |
| API keys, sync key | System keychain (macOS / iOS), Credential Manager (Windows) | Never in the settings file, logs or exports |
| Downloaded speech and LLM models | App data folder | |
| Logs | Local log folder | Never uploaded; API keys are redacted |

- **Recognition** uses on-device models by default; **correction, translation and autocomplete** can use the built-in LLM (llama-server listening on `127.0.0.1` only).
- **Autocomplete** and **selection translation** read the text around the cursor in the focused field (Accessibility on macOS, UI Automation on Windows); autocomplete is processed locally, selection translation uses the LLM you chose (built-in or cloud). Password fields are not read: macOS does not expose them, and on Windows fields marked as password are skipped. Autocomplete can be turned off per app.
- On iPhone, Apple speech recognition (fallback only) runs **on-device only** (`requiresOnDeviceRecognition`).

### Network use, only when you turn it on

| Feature | Sent to | What is sent |
|---------|---------|--------------|
| Model downloads | Hugging Face (`huggingface.co`), the Handy project's model server (`blob.handy.computer`), or the mirror you choose (`hf-mirror.com`) | Download requests (they see your IP and which model); none of your data |
| Cloud LLM (correction, translation) | The provider you configured (OpenAI, Anthropic, Groq, OpenRouter, DeepSeek, …, or a custom URL) | The transcript and prompt; with lexicon hints on, a few related lexicon words; for selection translation, the selected text. Requests carry SPEXT's project URL as the source, nothing identifying you |
| Online recognition | The provider you configured | The audio of that recording |
| Self-hosted recognition and translation service (desktop) | The address you entered | The audio of that recording; for voice translation the transcript, for selection translation the selected text |
| iPhone keyboard suggestions (desktop autocomplete is on-device only) | The `/v1/completions` URL you configured | A stretch of text before the cursor |
| Sync | **Your own** sync server | Ciphertext only. The server can see device count and ids, record sizes and update times, sync times and your IP; it cannot see content (keys stay on your devices; see the threat model in the [sync protocol](sync-protocol.md)) |
| Automatic updates (**currently off**) | GitHub (`github.com`) | When enabled, periodic requests for the update manifest; GitHub sees your IP and current version |

How these services handle your data is governed by their own privacy policies.

### What SPEXT does not do

- No collection or upload of usage data, crash reports or statistics (we audited the code, including what came from Handy; see "隐私检查" in [m7.md](m7.md)).
- No accounts and no SPEXT servers.
- No selling or sharing of data (we never receive any).

### Your controls

- Delete history, lexicon and recordings in the app, or delete the app data folder (macOS `~/Library/Application Support/ai.spext.app`, Windows `%APPDATA%\ai.spext.app`).
- Remove API keys by clearing them in Settings; keychain entries are `ai.spext.app` (API keys) and `ai.spext.app.sync` (sync key).
- Stop sync on the Sync page; data on the server is managed by your own server.

### Contact

Questions: [GitHub Issues](https://github.com/aaronpeng2020/spext/issues). Security issues: [SECURITY.md](../SECURITY.md).
