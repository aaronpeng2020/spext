# SPEXT for iPhone

SPEXT 的 iOS 应用和键盘（M6）。设计、取舍、测试结果见 [`docs/m6.md`](../docs/m6.md)。

## 来源

听写的底层（键盘和应用之间的通信、键盘内录音、热会话、冷启动交接、实时活动、控制中心组件）取自
[hex](https://github.com/anomalyco/hex) 的 `ios/`，提交
[`d482f61`](https://github.com/anomalyco/hex/tree/d482f61f3dc6d17c8294c8a0b961b6ca48c0b66a/ios)，
MIT 许可，`Copyright (c) 2026 Christopher Langton`，原文在 [`LICENSE-hex`](LICENSE-hex)。
从 hex 来的文件开头都注明了原路径和改了什么；界面（主应用、键盘）是 SPEXT 自己写的。
没带 hex 的模型、词表、打字数据和反馈服务（清单见 `docs/m6.md`）。

## 目录

| 位置                    | 内容                                                                                                                                                                                                        |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `project.yml`           | XcodeGen 工程（生成的 `SPEXT.xcodeproj` 不入库）                                                                                                                                                            |
| `Config/`               | `Base.xcconfig`；`Signing.example.xcconfig` 复制成 `Signing.xcconfig`（不入库）后填开发者 Team                                                                                                              |
| `App/`                  | 主应用：引导、首页、历史（搜索、筛选、各个版本、编辑和学习）、设置（识别模型、校正、线上识别、个人词库、翻译和模式、联想）、`ModelDownloader`、`DictationController`（录音和热会话）                        |
| `App/Sync/`             | 多端同步（只在主应用）：`SyncService`（引擎和调度）、`SyncKeyStore`（钥匙串）、`SyncLogic`（纯逻辑）、`SyncView`、`QRCode`、`SyncBackground`（`BGAppRefreshTask`）                                          |
| `Keyboard/`             | 键盘扩展：`KeyboardViewController`、键盘内录音（WKWebView）、打开主应用；`KeyboardExtras`（模式切换、文字翻译、联想）                                                                                       |
| `Shared/`               | 两边共用：`Bridge/`（App Group 通信）、`Audio/`、`Engines/`（识别、校正、语音翻译、文字翻译、历史和学习、模式和它们的同步文档、钥匙串、模型目录）、`Autocomplete/`（候选栏联想）、`KeyboardUI/`（键盘视图） |
| `Activity/`、`Widgets/` | 实时活动、控制中心组件                                                                                                                                                                                      |
| `Resources/`            | 中英文文字（`en.lproj`、`zh-Hans.lproj`）、图标（占位）                                                                                                                                                     |
| `Tests/`、`UITests/`    | 单元测试、XCUITest                                                                                                                                                                                          |
| `SpextCore/`            | Swift 包：`SpextCore`（Rust 核心的绑定）、`SpextASR`（transcribe.cpp）；两个 XCFramework 由 `scripts/` 编出来，不入库                                                                                       |
| `tools/`                | 单元测试脚本、同步互通测试脚本（`run-interop.sh`）、占位图标、整条路测试用的假 LLM（`fake-llm.py`）                                                                                                         |

## 生成工程、构建、测试

要 Xcode 27（iOS 27 SDK；工程最低支持 iOS 18）和 XcodeGen（`brew install xcodegen`）。

生成工程之前先编两个 XCFramework（要 Rust 的 `aarch64-apple-ios`、`aarch64-apple-ios-sim` 目标和 cmake）：

```bash
bash ios/scripts/build-core.sh          # Rust 核心 → SpextCore/Frameworks/SpextCoreFFI.xcframework + Swift 绑定（约 1 分钟）
bash ios/scripts/build-asr.sh           # transcribe.cpp → SpextCore/Frameworks/CTranscribe.xcframework
```

```bash
cd ios
xcodegen generate                       # 生成 SPEXT.xcodeproj

# 模拟器构建，不用签名、不用开发者账号
xcodebuild -project SPEXT.xcodeproj -scheme SPEXT \
  -destination 'generic/platform=iOS Simulator' build

# 真机目标只编译、不签名
xcodebuild -project SPEXT.xcodeproj -scheme SPEXT \
  -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO build

# 单元测试：不要宿主的测试包，在模拟器里用 simctl spawn xctest 跑，不启动应用、不附加调试器
# 用你自己建的模拟器：xcrun simctl create "SPEXT test" "iPhone 17 Pro" <iOS 运行时>
tools/run-unit-tests.sh <模拟器 UDID>
# 用真模型的识别测试（RealModelTests；没设就跳过，CI 里跳过）：
#   SIMCTL_CHILD_SPEXT_TEST_MODELS=~/.cache/spext-eval/models \
#   SIMCTL_CHILD_SPEXT_TEST_AUDIO=~/.cache/spext-eval/data/ascend tools/run-unit-tests.sh <UDID>

# 同步互通（先跑过上一条，测试包已经编好；或者 BUILD=1）：本机起参考服务端（127.0.0.1 随机端口，用完按进程号结束），
# Rust 写的「桌面端设备」（crates/spext-ffi/tests/ios_desktop.rs）和模拟器里的 InteropTests 轮流同步，
# 最后跑同步页各个操作的 SyncServiceTests。KEEP=1 留下临时目录看日志
tools/run-interop.sh <模拟器 UDID>

# UI 测试（要 macOS 开发者模式，sudo DevToolsSecurity -enable；CI 里会跑）
TEST_RUNNER_SPEXT_SCREENSHOT_DIR=/tmp/spext-shots \
xcodebuild -project SPEXT.xcodeproj -scheme SPEXT -destination 'id=<模拟器 UDID>' \
  -only-testing:SPEXTUITests test       # 设了这个变量就把截图存到那个目录
```

## 装到自己的 iPhone

1. `cp Config/Signing.example.xcconfig Config/Signing.xcconfig`，填 `DEVELOPMENT_TEAM`。
2. Bundle ID（`ai.spext.ios`、`.keyboard`、`.widgets`）和 App Group（`group.ai.spext.ios`）在每个 Team 下只能注册一次。
   用别的 Team 时，把 `project.yml`、三个 `.entitlements`、`Shared/SpextIdentifiers.swift` 里的前缀一起换掉。
3. `xcodegen generate`，用 Xcode 打开 `SPEXT.xcodeproj`，选 SPEXT scheme 和你的 iPhone，运行。
4. 在「设置 › SPEXT › 键盘」里打开 SPEXT 和「允许完全访问」。

## 模拟器里能做到什么

- SPEXT 本机模型（SenseVoice、Qwen3-ASR）在模拟器里能用：设置 › 识别 › 识别模型里下载，或用下面的 `--install-models-from`。
  Apple 语音识别在模拟器里不能用，没有模型时（真机上退到 Apple 语音识别）模拟器里退到「占位」，也可以直接选它
  （或 `--placeholder-recognizer`）：录音后得到「【占位识别结果：x 秒录音】」。
- 键盘内录音（iOS 26+）在模拟器里用的是模拟麦克风；hex 留下的调试办法还在：往 App Group 放
  `capture-debug.js` 可以往录音页面注入脚本，每次录音另存一份 `capture-debug.wav`（见 `Keyboard/KeyboardLocalDictation.swift`）。
- 这台 Mac 的模拟器没有音频输入时（AVAudioEngine 报输入 0 Hz），加启动参数 `--simulated-microphone`：
  假麦克风，停止时写一段等长的静音 WAV，后面的识别、历史、给键盘的投递都是真的。
- `--simulated-audio <wav>`：和 `--simulated-microphone` 一起用，假麦克风「听到」的是这段固定录音（不是静音），
  后面的识别、校正、历史都是真的。
- `--demo-keyboard-dictation`：替键盘向热会话发「开始」、3 秒后发「结束」，不用点屏幕就能走一遍键盘听写。
  配合 `--onboarding-page 4`（引导的「试一试」页，输入框自动获得焦点）和已经加进模拟器的 SPEXT 键盘
  （`xcrun simctl spawn <UDID> defaults write -g AppleKeyboards -array ai.spext.ios.keyboard "en_US@sw=QWERTY;hw=Automatic"`，
  写完重启一次模拟器才生效；第一次弹出的「滑动输入」提示用
  `defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true` 关掉）。
- `--install-models-from <目录>`：把目录里的识别模型（文件名同模型目录）放进 App Group 的 `Models/`，代替下载。
- `--llm-base-url <地址>`、`--llm-model <名字>`、`--llm-api-key <key>`（经钥匙串存）：校正指向测试用的服务，
  例如 `python3 tools/fake-llm.py 8799 /tmp/llm.jsonl` 起在 127.0.0.1 的假 LLM（按进程号结束它）。
- `--import-lexicon <文件>`：按桌面端的导入格式往词库里加词（`错词 => 对词` 一行一个）。
- App Group 里放一个 `simulator-autodictate` 文件（内容是录几秒）：键盘下次出现时自己做一次键盘内听写（模拟器没有完全访问，
  这条路绕过了访问检查），各阶段的内存写进 `keyboard-capture-probe.log`。
- `--mode <模式 id>`：听写用这个模式（例如 `mode_translate_en`，配合假 LLM 走一遍语音翻译；`tools/fake-llm.py` 认得翻译的提示词）。
- `--sync-link <文件>`：当作从外面打开了文件里的 `spext://sync/join` 链接（`simctl openurl` 后系统会弹「在 SPEXT 中打开？」，脚本点不了）；
  加 `--sync-auto-confirm` 时同步页先预览、停 5 秒（截图）、再加入，代替点「预览」「加入」。
- `--history-entry <file_name>`：和 `--open history` 一起用，直接打开那一条的详情。
- 系统语言是中文时，`AppleKeyboards` 里只写 `ai.spext.ios.keyboard` 一个，不然输入框可能先弹出系统的拼音键盘。
- 别的启动参数：`--reset-onboarding`、`--skip-onboarding`、`--onboarding-page N`、`--open settings|history|preview|models|correction|lexicon|sync|translation|autocomplete`、`--placeholder-recognizer`。
  上面这些除了 `--reset-onboarding`、`--skip-onboarding`、`--onboarding-page`、`--open`、`--placeholder-recognizer` 外都只在 Debug 的模拟器构建里有效。
