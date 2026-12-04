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

| 位置                    | 内容                                                                                                                                    |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `project.yml`           | XcodeGen 工程（生成的 `SPEXT.xcodeproj` 不入库）                                                                                        |
| `Config/`               | `Base.xcconfig`；`Signing.example.xcconfig` 复制成 `Signing.xcconfig`（不入库）后填开发者 Team                                          |
| `App/`                  | 主应用：引导、首页、历史、设置、`DictationController`（录音和热会话）                                                                   |
| `Keyboard/`             | 键盘扩展：`KeyboardViewController`、键盘内录音（WKWebView）、打开主应用                                                                 |
| `Shared/`               | 两边共用：`Bridge/`（App Group 通信）、`Audio/`、`Engines/`（识别、校正、历史的协议和实现）、`KeyboardUI/`（键盘的布局和 SwiftUI 视图） |
| `Activity/`、`Widgets/` | 实时活动、控制中心组件                                                                                                                  |
| `Resources/`            | 中英文文字（`en.lproj`、`zh-Hans.lproj`）、图标（占位）                                                                                 |
| `Tests/`、`UITests/`    | 单元测试、XCUITest                                                                                                                      |
| `tools/`                | 生成占位图标的脚本                                                                                                                      |

`SpextCore/`、`scripts/build-core.sh` 归工作包 1（spext-core 的 iOS 绑定），这里还没接。

## 生成工程、构建、测试

要 Xcode 27（iOS 27 SDK；工程最低支持 iOS 18）和 XcodeGen（`brew install xcodegen`）。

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

- Apple 语音识别在模拟器里不能用，设置里把识别引擎换成「占位」（或启动参数 `--placeholder-recognizer`），
  录音后会得到「【占位识别结果：x 秒录音】」，这样「录音 → 识别 → 上屏」能走通。
- 键盘内录音（iOS 26+）在模拟器里用的是模拟麦克风；hex 留下的调试办法还在：往 App Group 放
  `capture-debug.js` 可以往录音页面注入脚本，每次录音另存一份 `capture-debug.wav`（见 `Keyboard/KeyboardLocalDictation.swift`）。
- 这台 Mac 的模拟器没有音频输入时（AVAudioEngine 报输入 0 Hz），加启动参数 `--simulated-microphone`：
  假麦克风，停止时写一段等长的静音 WAV，后面的识别、历史、给键盘的投递都是真的。
- `--demo-keyboard-dictation`：替键盘向热会话发「开始」、3 秒后发「结束」，不用点屏幕就能走一遍键盘听写。
  配合 `--onboarding-page 3`（引导的「试一试」页，输入框自动获得焦点）和已经加进模拟器的 SPEXT 键盘
  （`xcrun simctl spawn <UDID> defaults write -g AppleKeyboards -array ai.spext.ios.keyboard "en_US@sw=QWERTY;hw=Automatic"`）。
- 别的启动参数：`--reset-onboarding`、`--skip-onboarding`、`--onboarding-page N`、`--open settings|history|preview`、`--placeholder-recognizer`。
  这些只在 Debug 的模拟器构建里有效的是 `--simulated-microphone` 和 `--demo-keyboard-dictation`。
