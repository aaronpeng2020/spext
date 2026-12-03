# macOS 联想补全原型（Rust）

SPEXT v2 阶段 0 的验证原型，**不是产品代码**。用 Rust 验证联想补全在 macOS 上要做的三件事：

1. **读上下文**：用辅助功能接口拿到当前输入框光标前的文字和光标的屏幕位置；
2. **画灰字**：透明、不抢焦点、鼠标穿透的悬浮窗，贴在光标后面显示联想；
3. **拦截接受键**：只在灰字显示时拦截 Tab，把联想写进输入框；其他时候 Tab 原样放行。

结论和实测记录见 [docs/phase0/autocomplete-prototype.md](../../docs/phase0/autocomplete-prototype.md)。

## 代码结构

| 文件 | 内容 |
|---|---|
| `src/logic.rs` | 和系统无关的逻辑：光标位置的几级退路、坐标换算、联想文字清理、按词接受、输入法组字判断、密码框判断。`cargo test` 覆盖 |
| `src/ffi.rs` | 直接声明的 C 接口：AXUIElement、CGEventTap / CGEvent、Carbon 的 TIS 和 `IsSecureEventInputEnabled`、CGWindowList |
| `src/ax.rs` | 读焦点元素：`AXFocusedApplication` → `AXFocusedUIElement` → `AXSelectedTextRange` + `AXStringForRange`（不支持就读 `AXValue` 再切）→ `AXBoundsForRange` 取光标矩形；`AXTextInputMarkedRange`、`AXProtectedContent`；对 Chrome / Electron 打开辅助功能树 |
| `src/overlay.rs` | 灰字窗口：`NSPanel`（Borderless + NonactivatingPanel，level 25，`ignoresMouseEvents`，加入所有桌面空间），`orderFrontRegardless` 显示，不调用 `makeKeyWindow` |
| `src/tap.rs` | 会话级 CGEventTap（主动过滤）：所有按键放行并通知工作线程；只有灰字显示中、不带修饰键的 Tab 被吞掉（回调返回 NULL），对应的 Tab 抬起也吞掉 |
| `src/system.rs` | 安全输入、当前输入源、输入法候选窗、两种写入方式（Unicode 合成按键、剪贴板 ⌘V） |
| `src/main.rs` | 子命令和线程编排：主线程跑 AppKit（只管窗口），拦截线程跑 CGEventTap 的 RunLoop，工作线程做停顿计时、读 AX、请求模型 |

依赖只有 `objc2` / `objc2-app-kit` / `objc2-foundation`（AppKit 绑定，MIT/Apache）、`core-foundation`、`ureq`、`serde_json`。辅助功能和 CGEventTap 在 Rust 生态里没有成熟的高层封装，原型里直接写 FFI，200 行左右。

## 编译

需要 Rust（stable）和 Xcode 命令行工具。

```bash
cd prototypes/autocomplete-macos
cargo test            # 纯逻辑单测，不需要任何权限
cargo build --release # 产物 target/release/autocomplete-proto
```

## 子命令

| 命令 | 需要的权限 | 做什么 |
|---|---|---|
| `check` | 无 | 打印辅助功能 / 输入监控是否已授权、安全输入状态、当前输入源 |
| `overlay-demo [--seconds 3] [--snapshot out.png] [--text 文字]` | 无 | 在主屏左上角显示灰字几秒，自检：窗口可见、不是 key window、本进程没变成前台、鼠标穿透、窗口层级；把灰字画成 PNG。最多 30 秒 |
| `probe [--seconds 20] [--enable-web-ax]` | 辅助功能 | 每秒读一次当前焦点：应用、角色、光标前 30 字、选区、光标矩形和它的来源、组字区、读取耗时、安全输入、输入源、输入法候选窗。**不拦截键盘**，用来摸各应用的支持情况 |
| `run [--seconds 60] [选项]` | 辅助功能 + 输入监控 | 完整流程。**到时间自动退出**（默认 60 秒，最长 600 秒） |

`run` 的选项：

| 选项 | 默认 | 说明 |
|---|---|---|
| `--fixed 文字` | — | 用固定字符串当联想（不接模型） |
| `--server http://127.0.0.1:18080` | — | 接 llama-server 的 `/completion`（见下文）；不给 `--fixed` 也不给 `--server` 时用固定的「一下，谢谢」 |
| `--personal 文件.json` | — | 在前文前面加个人词库和最近输入（格式同 `eval/autocomplete/personal_context.json`） |
| `--debounce-ms 150` | 150 | 停顿多久出联想 |
| `--insert unicode\|paste\|ax` | unicode | 写入方式：Unicode 合成按键 / 临时剪贴板 + ⌘V / AX 设置 `AXSelectedText` |
| `--enable-web-ax` | 关 | 对焦点应用设置 `AXManualAccessibility`（被拒再设 `AXEnhancedUserInterface`），让 Chrome / Electron 暴露文字 |
| `--max-units 12` | 12 | 灰字最多几个字（汉字和英文词各算 1） |

每次出联想或跳过都会打印一行，格式如下（示意，数字不是实测）：

```
[show] 备忘录 AXTextArea/ 光标来源 ZeroLengthRange 读上下文 3.2ms 模型 61ms 停顿到显示 228ms："周末要不要一起去爬山？我看天气预报说周六" ⇒ "是晴天"
[skip] Composing（输入法正在组字）
[skip] PasswordField（Safari AXTextField/AXSecureTextField）
[accept] 写入 "是晴天"，方式 unicode，Ok(())，用时 9ms
```

## 授权

辅助功能和输入监控只能由人在系统设置里手动打开，程序没法替你授权，本原型也不会弹授权请求。

权限是按「负责的进程」算的：在终端里运行时，被检查的是**终端应用**（Terminal、iTerm2、Ghostty 等），不是 `autocomplete-proto` 本身。

1. 系统设置 → 隐私与安全性 → **辅助功能**：点「+」，加入你用的终端应用，打开开关。
2. 系统设置 → 隐私与安全性 → **输入监控**：同样加入终端应用，打开开关。
3. 完全退出并重新打开终端（⌘Q），运行 `./target/release/autocomplete-proto check`，前两行应为 `true`。

验证完后建议把终端从这两个列表里移除：给终端这两个权限意味着终端里跑的任何程序都能读屏幕上的文字、监听键盘。

## 验证步骤（授权后）

每一步都会自动退出；跑完用 `pgrep -fl autocomplete-proto` 确认没有残留进程。

### 1. 读上下文（`probe`，不拦截键盘）

```bash
./target/release/autocomplete-proto probe --seconds 30
```

运行后 30 秒内依次切到下面的应用，在输入框里打几个字停一下，看输出：

| 应用 | 看什么 |
|---|---|
| 备忘录 / 文本编辑 | 角色 `AXTextArea`，光标来源 `ZeroLengthRange`，光标前文字正确 |
| Safari 地址栏、网页里的 `<textarea>`、Gmail / 飞书网页版的编辑器 | 能否拿到文字，光标来源是哪一级 |
| Chrome 同样的页面 | 先不加 `--enable-web-ax` 跑一次，再加上跑一次，对比 |
| VS Code、Slack、Discord、Notion（Electron） | 同上，对比加不加 `--enable-web-ax` |
| 微信 / QQ / 飞书桌面端的聊天输入框 | 能否拿到焦点元素和文字 |
| 系统设置或 Safari 的密码框 | 应显示 `AXSecureTextField`，且 `安全输入=true` |
| 切到拼音输入法，打「nihao」**不要上屏** | 看 `marked=` 是否有长度（只有原生控件会有）、`输入源` 是否是 `com.apple.inputmethod.*`、`输入法候选窗` 里出现的进程名 |

把输出贴回来，我据此补全文档里的「应用支持表」。

### 2. 完整流程，固定联想

```bash
./target/release/autocomplete-proto run --seconds 60 --fixed "一下，谢谢"
```

在备忘录里打「我刚把 PR 提上去了，你有空帮我 review」，停一下：

- 光标后面应出现灰字「一下，谢谢」，位置贴着光标，字号接近正文；
- 按 Tab：灰字消失，文字写进备忘录，**备忘录里不会多出 Tab 缩进**；
- 再打几个字，灰字消失；停一下又出现；按 Esc 消失；
- 灰字不显示时按 Tab：备忘录里正常插入 Tab（放行）；
- Shift+Tab、⌘Tab 不受影响；
- 点击灰字所在的位置：点击穿透到下面的输入框；
- 灰字显示时，备忘录的窗口标题栏保持激活（焦点没被抢走）。

再分别用 `--insert paste` 和 `--insert ax` 各跑一次，在 Chrome 的网页输入框和微信里试写入：记下哪种方式能写进去。

### 3. 拼音输入法下

切到系统拼音输入法，在备忘录里打「nihao」，**不要按空格**，停一秒：应看到 `[skip] Composing`，不出灰字。按空格上屏后停一下：出灰字。按 Tab 接受：检查写入的是联想文字，不是被输入法当成拼音字母吃掉（Unicode 合成按键在输入法激活时可能被截获，这一步就是验证它）。

### 4. 接上模型

先按 [eval/autocomplete/README.md](../../eval/autocomplete/README.md) 编好 llama.cpp、下好模型，然后：

```bash
~/.cache/spext-eval/autocomplete/llama.cpp/build/bin/llama-server \
  -m ~/.cache/spext-eval/autocomplete/models/Qwen3.5-2B-Base.Q4_K_M.gguf \
  --port 18080 -ngl 99 -c 4096 -np 1 --no-webui &
./target/release/autocomplete-proto run --seconds 120 --server http://127.0.0.1:18080 \
  --personal ../../eval/autocomplete/personal_context.json
kill %1   # 用完关掉 llama-server
```

看 `[show]` 行里的「停顿到显示」毫秒数（包含 150 毫秒的停顿判定）。

## 已知限制（原型故意没做的）

- 只在光标位于行尾 / 文末时出联想（光标后面还有字时，灰字会盖住它们）。
- 继续打的字和灰字开头一致时，正式版应该让灰字跟着缩短、不重新请求（`logic::advance_suggestion` 已写好，原型里拿不到按键对应的字符，没接上）。
- 按词接受（`logic::first_word`）只写了占位版，中文分词要接 ICU（`icu_segmenter`）。
- 剪贴板写入只保存和恢复纯文本。
- 不处理多显示器上的坐标细节（只用主屏高度做翻转，副屏在主屏上方时的坐标要再验证）。
- 字号按光标高度估算，没读 `AXAttributedStringForRange` 里的字体。
