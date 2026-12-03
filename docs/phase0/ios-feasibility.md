# 阶段 0：iOS 端可行性验证

> 状态：2026-12-03。读了 hex 的 iOS 代码和文档，在 iOS 模拟器里实际编译运行了 transcribe.cpp 和一个 Rust + UniFFI 的共享库探针。**没有真机**（没有开发者账号签名），所有键盘内存上限、真机速度、后台存活的结论都要上真机确认。
> 探针工程和复现脚本：[eval/ios-probe/](../../eval/ios-probe/README.md)。

证据等级标记：

- **【实测】** 在本机实际编译运行验证过（模拟器的速度和内存不代表真机，见各处说明）
- **【读码】** 读代码和文档得出（hex 源码、transcribe.cpp 源码、Apple 和第三方的公开资料）
- **【待真机】** 需要真机验证，目前是推断

hex 读的是 `anomalyco/hex` 的 `d549417`（2026-12-02），transcribe.cpp 是 `d3276db`（和模型评测同一版）。

## 结论

**能做。** 推荐的 iOS 架构：

| 情况 | 走哪条路 | 模型在哪跑 | 默认 |
|---|---|---|---|
| iOS 26 及以上，键盘内存够（新机型） | **键盘内听写**：键盘里隐藏的 WKWebView 用 `getUserMedia` 录音，拿到原始 PCM，在键盘进程里用 transcribe.cpp（CPU）识别 | 键盘进程，SenseVoice Small（mmap 加载） | **默认，本地** |
| 想要更准（Qwen3-ASR 0.6B） | **热会话**：主应用后台保持麦克风，键盘通过 App Group 发命令、取结果 | 主应用进程，CPU（后台不能用 GPU） | 用户开启 |
| iOS 26 以下，或键盘内存不够 | 点麦克风键跳到主应用录音，录完划回原应用（冷启动交接）；或热会话 | 主应用 | 自动回退 |
| 没下模型、老机型、或用户选了线上 | 键盘直接把音频发给线上识别 | 线上 | 回退 / 用户选择 |

模型选择上，**键盘里只放得下 SenseVoice Small**：模拟器里它加载后常驻约 10 MB、识别短句时峰值 53～60 MB【实测】，而 Qwen3-ASR 0.6B 加载后就占 263 MB、峰值 413 MB【实测】，超过键盘扩展的内存上限（hex 实测 iPhone 17 Pro 上是 177 MB，老机型 60～90 MB【读码】）。SenseVoice 的英文词弱点（评测里英文词召回 58%）用 LLM 校正层补，线上 LLM 走「完全访问」的网络权限。Qwen3-ASR 0.6B 放主应用里跑，作为「高精度模式」。

和 PLAN.md 原设想的差别：

1. **键盘自己就能录音并交给第三方模型**，不止 Apple 自己的识别。hex 的键盘内听写拿到的是原始 PCM，写成 WAV 后交给 Apple Speech 或它自己的 Parakeet 模型，换成 transcribe.cpp 只改一个函数【读码】。原规划写的「模型在主应用里跑」改为「默认在键盘里跑 SenseVoice，主应用跑 Qwen3-ASR」。
2. **hex 的键盘不能打中文**：它的全键盘有 20 多种拉丁、西里尔、希腊、韩文布局，没有拼音输入法【读码】。原规划说「hex 的键盘已有候选栏和输入模型，改动相对小」，对中文不成立，见第 6 节。
3. **hex 已上架 App Store**（v1.0.5，最低 iOS 18），`ios/README.md` 写的「内部 TestFlight」是过时的说法【读码】。

**最大的不确定点**：

1. **键盘录音靠的是没有文档的做法**。iOS 不让键盘扩展直接用 `AVAudioEngine` 录音，hex 和其他几家（Raycast 等）都是用隐藏的 WKWebView 调 `getUserMedia`，让 WebKit 自己的进程录音。这不是 Apple 写明支持的接口，可能被某次 iOS 更新关掉，也可能在审核时被拒【读码】。hex 已经靠它上架，这是目前最强的反证。退路是热会话和跳转主应用，这两条路 hex 在 iOS 26 之前就在用。
2. **各机型键盘的实际内存上限**。hex 文档里同时出现「60～90 MB」和 iPhone 17 Pro 的 177 MB，hex 自己用 131 MB 当门槛决定能不能在键盘里跑 Parakeet【读码】。SenseVoice 短句峰值 53～60 MB（模拟器），加上键盘本身约 20～30 MB、录音的 WebView 约 7～13 MB，新机型上够，4 GB 内存的老机型不一定够【待真机】。
3. **真机上的 CPU 速度**。上游构建脚本给真机编的 iOS 库没有开 ARM 的 dotprod 指令（模拟器切片开了），量化矩阵乘会慢不少，要改编译参数并在真机上测【实测编译参数，速度待真机】。

## 1. 键盘内听写（iOS 26+）是怎么做的

**结论：键盘能拿到原始音频，可以交给任何模型。**【读码】

hex 的做法（`HEXKeyboard/KeyboardWebCapture.swift`、`KeyboardLocalDictation.swift`）：

- 键盘里放一个 2×2 像素的 `WKWebView`，`loadHTMLString` 加载一段内联页面，`baseURL` 设为 `https://keyboard.hex.local/`（`getUserMedia` 只在安全上下文里可用）。配置里 `allowsInlineMediaPlayback = true`、`mediaTypesRequiringUserActionForPlayback = []`（`KeyboardWebCapture.swift:138-149`）。
- `WKUIDelegate.webView(_:requestMediaCapturePermissionFor:...)` 对麦克风直接返回 `.grant`（`:224-231`）。实际录音在 WebKit 的进程里进行，用的是**主应用**的麦克风权限，所以主应用的 Info.plist 要有 `NSMicrophoneUsageDescription`，用户要先在主应用里授权麦克风。
- 页面里用 `getUserMedia` 拿流，`ScriptProcessorNode(4096)` 把每块 Float32 转成 Int16，base64 后经 `webkit.messageHandlers.hex.postMessage` 送回 Swift（`:390-416`）。采样率是 WebAudio 的（通常 48 kHz），Swift 端写成临时 WAV（`KeyboardPCMFile`）。
- 识别入口是 `KeyboardTranscription.transcribe(url:hints:audioSeconds:)`（`HEXKeyboard/KeyboardParakeet.swift:419`）：先试 Parakeet，不行就用 Apple 的 `SpeechAnalyzer`。**接 transcribe.cpp 就是替换这个函数**，输入是 WAV 文件路径，转成 16 kHz 单声道 Float32 后调 `session.run`。
- 需要的配置：键盘 Info.plist 里 `RequestsOpenAccess = true`（「完全访问」），主应用和键盘共享 App Group（`group.anomaly.hex.mobile`），主应用有麦克风权限。iOS 26 起 hex 不再请求「语音识别」权限，因为 `SpeechAnalyzer` 不需要（`docs/dictation.md` 开头），我们用自己的模型更不需要。
- hex 只在 iOS 26 及以上用这条路（`KeyboardLocalDictation.isSupported`）。文档没说清楚 iOS 26 的门槛是因为录音方式还是因为 `SpeechAnalyzer` 只在 iOS 26 有。我们不依赖 `SpeechAnalyzer`，**WebView 录音在 iOS 18～25 上能不能用要真机测**【待真机】。
- 体验细节 hex 都处理过：手指按下就开始录（先于判断是点还是按住），首个音频缓冲到达前显示「准备中」，键盘隐藏时把结果暂存到 App Group 等下一个键盘实例插入。

第三方资料也印证了这是社区通用做法：2026-11 一批键盘（Raycast、KeyboardKit 的实验引擎、hex）用的都是隐藏 WKWebView + `getUserMedia`，原因是 WebKit 的录音在它自己的 WebContent / GPU 进程里，不受键盘扩展的限制；Apple 没有对此表态，开发者普遍担心会被关掉（[stephancill/ios-keyboard-dictation](https://github.com/stephancill/ios-keyboard-dictation)、[Daniel Saidi 的文章](https://danielsaidi.com/blog/2026/11/24/some-thoughts-following-the-last-crazy-weekend-of-custom-keyboards)、[FluidAudio #1179](https://github.com/FluidInference/FluidAudio/issues/1179)）【读码】。

## 2. 热会话

**机制**【读码】：

- 主应用 Info.plist 有 `UIBackgroundModes = audio`。用户选「保持麦克风」时长（关 / 5 分钟 / 15 分钟 / 1 小时，`HEXShared/KeyboardBridge.swift:12-25`），主应用起一个 `AVAudioEngine`，在输入节点上装一个丢弃样本的 tap（`HEXMobile/AudioBackend.swift:174-205`），靠「正在录音」让系统不挂起主应用。音频会话是 `.playAndRecord` + `.mixWithOthers`，不打断别的音频。
- 键盘和主应用之间走 App Group 的 `UserDefaults`：键盘写 `keyboard.command`（开始 / 停止 / 取消，带 job ID），主应用写 `keyboard.snapshot`（状态、心跳、过期时间、结果），用 Darwin 通知提醒对方刷新（`KeyboardBridge.swift:494-811`）。
- 主应用录音和识别期间至少每 0.6 秒更新一次心跳；键盘认为心跳 3 秒内的会话是活的，7 秒没心跳的任务算孤儿任务。识别结果在 App Group 里保留 10 分钟供键盘插入（`resultOfferWindow`）。
- 冷启动（没有热会话、iOS 26 以下）：键盘通过响应链找到 `UIApplication`，用 Objective-C 运行时调 `openURL:options:completionHandler:` 打开 `hex-dictation://keyboard/record?...`（`HEXKeyboard/ContainingAppOpener.swift`，这个方法对扩展标记为不可用，所以绕过编译检查），10 秒交接窗口内主应用开始录音，用户自己划回原应用，回去后键盘插入结果。
- iOS 26 上键盘能自己听写时，热会话默认关闭；键盘在 7 天内因为内存不够等原因打开过主应用，就自动恢复 15 分钟的默认值（`HEXShared/KeyboardSelfDictation.swift`）。

**能保持多久、实测数字和已知问题**【读码】：

- 时长是用户选的（最长 1 小时），到点主应用自己结束；hex 的文档**没有**记录真机上热会话在锁屏、切应用、来电时实际能活多久，`docs/verification.md` 明确把「真机上 `AVAudioSession` 后台保活在锁屏和切应用时能否存活」列为只能在真机验证、尚未验证的项。
- 已知问题记录在文档里的有：iOS 27 上重复设置音频会话类别（哪怕不变）会让后台录音失败，所以只在变化时设置（`AudioBackend.swift:281-283`）；iPadOS 18 上回到原应用时键盘常被重建，插入要等新键盘连上输入框，否则文字丢失（TestFlight build 115）；TestFlight build 129 发现键盘会因为说不清的原因打开 hex，于是改成主应用也记录每次被键盘打开。
- 热会话期间状态栏一直有橙色麦克风点，这是用户能感知的代价。

**对我们的意义**：热会话的主应用在后台，**iOS 不给后台应用用 GPU**（hex 文档：GPU「iOS 只在后台角色给键盘」用不了，`docs/dictation.md:452`；Apple 的 Metal 规定后台应用不能提交 GPU 命令【读码】），所以主应用里的 transcribe.cpp 也只能用 CPU。Qwen3-ASR 0.6B 在 Mac 上纯 CPU 4 线程一条 260 ms 左右（模拟器，3 秒短句），手机上要实测。

## 3. 模型放在哪跑

### 键盘扩展的内存上限【读码】

- hex 文档：「iOS 结束超过内存上限的键盘（**约 60～90 MB，看机型**）」；在 iPhone 17 Pro（iOS 27.2）上测到键盘上限 **177 MB**；界面示例里有「This iPhone's keyboard has 118 MB」。上限的测法是 `phys_footprint + os_proc_available_memory`。
- hex 只在键盘上限 ≥ **131 MB** 时把 Parakeet 放进键盘，开始一次听写要求至少剩 32 MB（首次，含 WebView）或 24 MB。
- 键盘本身：全键盘静止 18～19 MB，第一次听写升到 31～33 MB（约 +13 MB，含 WebView 录音）；听写条模式约 +7 MB（模拟器）。
- Parakeet 在键盘里跑在神经网络引擎上，文档称「468 MB 在神经网络引擎上，不计入 footprint」，录音时 56 MB、识别峰值 72 MB，连续 20 次听写峰值 96 MB。**键盘拿不到 GPU**。
- 第三方资料有冲突：FluidAudio #1179 引用 iOS 27.0 的发布说明称神经网络引擎内存开始计入进程，同时在 iPhone 16 上测到键盘上限约 177 MB。各机型的真实上限**要真机测**【待真机】。

### transcribe.cpp 在键盘能承受的内存里吗【实测，模拟器】

在 iOS 27.0 模拟器（iPhone 18 Pro，宿主 Mac M5 Max）里用 transcribe.cpp 的 CPU 后端、4 线程、Q8_0、mmap 加载，跑 ASCEND 前 41 条（第 1 条当预热不计，句长中位 3.0 秒）：

| 模型 | MER | 单条耗时 中位 / P90 | RTF | 加载后 footprint | 识别峰值 footprint |
|---|---|---|---|---|---|
| SenseVoice Small | 13.5% | 64 / 117 ms | 0.022 | **10 MB** | **53 MB**（另两次 60 MB） |
| SenseVoice Small，2 线程 | 13.5% | 109 / 190 ms | 0.035 | 12 MB | 54 MB |
| SenseVoice Small，不用 mmap | — | 约 205 ms（10 秒音频） | — | 257 MB | 298 MB |
| Qwen3-ASR 0.6B | 11.2% | 260 / 390 ms | 0.080 | 263 MB | 413 MB |
| Qwen3-ASR 0.6B，2 线程 | 11.2% | 470 / 668 ms | 0.143 | 263 MB | 414 MB |
| Qwen3-ASR 0.6B，打 KV 补丁，n_ctx 1024 | 11.2% | 290 / 431 ms | 0.091 | 151 MB | 301 MB |
| Qwen3-ASR 0.6B，打 KV 补丁，n_ctx 512 | 11.2% | 263 / 387 ms | 0.082 | 94 MB | 245 MB |

长音频（把 ASCEND 句子拼成 30 秒、60 秒）：

| 模型 | 30 秒 | 60 秒 |
|---|---|---|
| SenseVoice Small | 630 ms，峰值 129 MB | 1430 ms，峰值 272 MB |
| Qwen3-ASR 0.6B（KV 补丁，n_ctx 1024） | 2368 ms，峰值 454 MB | 超出上下文，报错 `inputTooLong` |

要点：

- **mmap 是关键**：权重是只读映射的文件页，不计入 footprint（模拟器和 Mac 上都是这样）。SenseVoice 不用 mmap 时 footprint 是 257 MB，用了只有 10 MB。真机上是否同样不计，要真机确认【待真机】，但 hex 的清理模型（Core ML int8 权重 mmap，「只加 3 MB footprint」）和 FluidAudio #1179（「编译后的 Core ML 权重是干净的文件页，不计入扩展」）都支持这一点。
- **SenseVoice 的峰值随音频长度增长**（短句 53～60 MB、30 秒 129 MB、60 秒 272 MB），在键盘里要按 VAD 切成 10～15 秒以内的段分别识别，或超过一定长度交给主应用 / 线上（hex 对 Parakeet 也是超过 90 秒就交给别的引擎）。
- **Qwen3-ASR 0.6B 进不了键盘**。加载后 263 MB 的大头是 transcribe.cpp 在创建会话时**写死预分配 2048 token 的 F16 KV 缓存**（28 层 × 8 头 × 128 维 × K/V，约 235 MB），不管调用方给的 `n_ctx`（`src/arch/qwen3_asr/model.cpp:311`）。我改了一行让它遵守 `n_ctx`（[patches/qwen3-asr-kv-prealloc.patch](../../eval/ios-probe/patches/qwen3-asr-kv-prealloc.patch)，可以提回上游），n_ctx 512 时加载后降到 94 MB，但识别时的计算缓冲还要 150 MB 左右，峰值 245 MB，仍然超过 177 MB。要放进键盘得继续压编码器的计算缓冲，属于引擎改造，不在阶段 0 做。
- 两个模型在模拟器里的识别结果和 Mac 上 Metal 跑的一致：Qwen3-ASR 0.6B 41 条归一化后全部相同，SenseVoice 41 条里 38 条相同（另 3 条是 CPU 和 GPU 浮点差异导致的个别字不同）。MER 和评测的排名一致。
- **模拟器的速度和内存不代表真机**：模拟器是 Mac 上的进程，用的是 M5 Max 的 CPU；不限内存（`os_proc_available_memory` 返回 0）；不计 GPU 内存。iPhone 的 CPU 慢于 M5 Max，真机耗时会更长。

### 主应用里跑是否现实

- 主应用的内存上限远高于键盘（几个 GB 量级，随机型的 RAM 变化），Qwen3-ASR 0.6B（footprint 263 MB + 850 MB 映射文件）没有内存问题；1.7B（模型文件 2.2 GB，Mac 上含权重约 2.6 GB）在 8 GB 内存的机型上可能放得下【待真机】。
- 速度：热会话和冷启动交接时主应用都在后台（用户已经划回原应用），**只能用 CPU**。Qwen3-ASR 0.6B 在模拟器 CPU 上 3 秒短句约 260 ms、30 秒约 2.4 秒；1.7B 在 Mac 纯 CPU 上一条约 535 ms（模型评测数据），手机上估计 1～2 秒，偏慢。主应用在前台时（比如在 SPEXT 自己的界面里说话）可以用 Metal。
- 所以主应用里**推荐 Qwen3-ASR 0.6B**，1.7B 只作高配机型的可选项，等真机测速再定。

### 什么情况下只能用线上识别

- 没下载模型（首次安装、空间不够）。
- 键盘内存上限太低跑不了 SenseVoice，用户又不想开热会话或跳转主应用（老机型）。
- 很长的听写（超过分段能处理的长度）且不想等主应用 CPU 慢慢算。
- 用户明确选了线上（例如想要比本地更准的结果）。

线上识别和 LLM 校正都要求「完全访问」（键盘才能联网），这和录音要求的权限一样，不额外增加门槛。

## 4. 推理引擎编到 iOS

**transcribe.cpp 可以直接编到 iOS，不需要 sherpa-onnx 退路。**【实测】

- 用它自带的 `scripts/ci/build_xcframework.sh` 编出 `TranscribeCpp.xcframework`：真机 arm64 切片（Metal 内嵌）9.7 MB，模拟器切片（arm64 + x86_64，仅 CPU）8.1 MB。动态 framework，主应用和键盘扩展共用一份（放在 `App.app/Frameworks/`，键盘通过 `@executable_path/../../Frameworks` 找到），不用重复打包。
- 写了一个最小 App + 键盘扩展（[eval/ios-probe/](../../eval/ios-probe/README.md)），用它的 Swift 绑定 `import TranscribeCpp`：**模拟器构建并运行通过，真机 arm64 构建通过**（未签名，装不到手机上）。键盘扩展链接 transcribe.cpp 和 Rust 库都没问题。
- 结果见上一节。两个模型都能在模拟器里加载、识别，结果和 Mac 一致。
- **编译参数要改**：上游脚本给真机切片编的是 ARMv8 基线，cmake 检测 `HAVE_DOTPROD - Failed`、`HAVE_MATMUL_INT8 - Failed`，产物里一条 `sdot` 指令都没有；模拟器切片却开了 dotprod。量化模型的矩阵乘在没有 dotprod 时会明显变慢。加 `-DGGML_CPU_ARM_ARCH=armv8.6-a+fp16` 重编后真机切片有 1117 条 `sdot`、284 条 `smmla`；`armv8.2-a+dotprod+fp16` 有 1117 条 `sdot`【实测】。探针的 `setup.sh` 用 `IOS_ARM_ARCH` 控制这个参数。要选一个兼顾老机型的基线（dotprod 需要 A13 左右及以后的芯片，i8mm 需要更新的芯片），或者分档编译，**速度差多少要真机测**【待真机】。（在模拟器里加 i8mm 没有提速，因为模拟器切片本来就开了 dotprod。）
- Metal 只在主应用前台时有用；键盘和后台主应用都只能用 CPU。transcribe.cpp 默认 Auto 会选 Metal，iOS 上要显式指定 CPU 或在 Metal 失败时回退。
- transcribe.cpp 把 20 多个模型家族都编进去了，真机 framework 9.7 MB；以后可以只编 SenseVoice 和 Qwen3-ASR 来瘦身（需要看它的 CMake 是否支持按家族裁剪，没试）。

sherpa-onnx 没有评估：transcribe.cpp 已经跑通，同一套引擎桌面和 iOS 共用，结果一致，没有理由换。如果以后 transcribe.cpp 在真机上有问题，sherpa-onnx（Apache-2.0，有 iOS 示例和 SenseVoice 的 ONNX 模型）仍是现成的退路，但要另行评测它的中英混说准确率。

## 5. 共享核心库 spext-core（Rust + UniFFI）

**可行，建议做成一个动态 framework 给主应用和键盘共用。**【实测，模拟器运行 + 真机编译】

做了一个代表性的探针 crate（`eval/ios-probe/core/`）：拼音键（`pinyin` crate）+ SQLite 词库（`rusqlite`，内置 SQLite）+ 同音词查询，用 UniFFI 0.29.5 的过程宏导出，`uniffi-bindgen` 生成 Swift 绑定。

- Rust 1.100.1 编 `aarch64-apple-ios` 和 `aarch64-apple-ios-sim` 静态库都通过。
- 生成的 Swift 绑定加进主应用和键盘两个 target，模拟器和真机构建都通过。
- 在模拟器的主应用里运行：`pinyinKey("说的是会话不是绘画 Swift")` 返回 `shuo de shi hui hua bu shi hui hua s w i f t`；词库里加「会话」×2、「绘画」「灰化」后，查「绘画」的同音词返回 `["会话", "灰化"]`（按使用次数排序）。运行时 footprint 只增加约 1 MB。
- 包体：静态链接时每个二进制增加约 2 MB（主应用 2.65 MB、键盘 2.58 MB，含 SQLite、拼音表和 UniFFI 运行时）。两边都静态链接会重复一份，**正式做时把 spext-core 打成 xcframework 动态库**，和 transcribe.cpp 一样两边共用；或者 SQLite 改用系统自带的 `libsqlite3` 省掉约 1 MB。
- 一个坑：Rust crate 同时产出 `staticlib` 和 `cdylib` 时，同一目录里有 `.dylib`，`-l` 会优先链到动态库（产物带上本机绝对路径，真机会崩）。要么只产出 staticlib，要么直接写 `.a` 的完整路径。
- 键盘扩展里的 Rust 代码**只验证了编译和链接，没有在键盘进程里运行**（模拟器里启用自定义键盘要手动操作设置）；内存占用很小，不会是问题【待真机】。
- 并发：主应用和键盘是两个进程，同时打开同一个 SQLite 文件（放在 App Group 容器里）要用 WAL 模式并处理好锁，iOS 上还要注意挂起时持有文件锁会被系统杀掉（`0xdead10cc`），写操作要短、挂起前释放。这是 M5 / M6 实现时的注意点。

## 6. 联想补全（R13）在 iOS 上

【读码】

- hex 的全键盘**有候选栏**（`HEXShared/FullKeyboard/KeyboardStripView.swift`，1225 行），显示正在打的词的候选、下一个词、表情，点一下插入；还有空格时的自动纠错、按字母位置建模的解码器（`TypingDecoder`）、词对语言模型（`HEXKeyboard/TypingModel/*.hextm`，英语、西语、法语、德语、波兰语，共 28 MB）。
- **但它没有中文输入**：`KeyboardLanguage` 支持的是英语、北欧语、西语、德语、意语、法语、葡语、波兰语、捷克语、斯洛伐克语、匈牙利语、荷兰语、罗马尼亚语、俄语、乌克兰语、希腊语、塞尔维亚语（拉丁）和韩语，没有拼音或任何中文输入方式；`zh-Hans.lproj` 只是界面翻译。
- 所以 iOS 上的联想补全分两种情况：
  - **用户用 SPEXT 键盘打英文**：在候选栏加一个「联想」槽位，读 `textDocumentProxy.documentContextBeforeInput`（hex 已经大量使用，34 处），停顿后请求续写，显示在候选栏，点一下插入。要改的地方：`KeyboardStripView` 加一种候选类型；引擎（`FullKeyboardEngine`）在停顿时触发请求；结果回来时检查上下文没变才显示。
  - **用户打中文**：用户会切到系统拼音键盘，那时 SPEXT 键盘不在屏幕上，什么也显示不了。要在中文打字时给联想，SPEXT 键盘得自带拼音输入法，这是一个大工程（可以评估 librime，BSD-3-Clause），建议不放进 M6，先只做「听写后的续写」和英文打字的联想。
- 模型放哪：键盘内存放不下本地 LLM（PLAN 4.4 的 Qwen3.5 0.8B 远超上限），主应用除非开着热会话否则不在运行，iOS 26 的 Apple Foundation Models 在 hex 里只在主应用中用。**iOS 上的联想只能走线上端点**（要完全访问），或者在热会话期间交给主应用。

## 7. 引入 hex 的 iOS 代码

**代码量**【读码】：`ios/` 下 Swift 约 7.4 万行（`HEXMobile` 2.1 万、`HEXKeyboard` 0.46 万、`HEXShared` 4.9 万、两个小组件扩展 200 多行），另有测试 3.4 万行；行为写在 9 份很细的文档里（`dictation.md` 1056 行、`keyboard.md` 1396 行）。没有 CI 编译 iOS 目标，只能本地 `xcodebuild test`。

**hex 特有的依赖**：

| 项目 | 位置 / 数量 | 处理 |
|---|---|---|
| Bundle ID `anomaly.hex.mobile*`、App Group `group.anomaly.hex.mobile`、Darwin 通知名 | 48 处 | 全部改名 |
| URL scheme `hex-dictation://` | 11 处 | 改名 |
| 开发者 Team `5NZ4Q7NXJ4` | `project.yml` | 换成我们的 |
| 反馈服务 Bellhop 的发布密钥 | `HEXMobile/Feedback.xcconfig`、`Feedback/` | 删掉（第三方服务，hex 的密钥） |
| FluidAudio 0.15.5（Parakeet，Apache-2.0） | SwiftPM | 删掉或只留作英文模型 |
| Parakeet 模型下载（Hugging Face 固定版本） | `ParakeetUltraModel.swift` 等 | 换成我们的模型下载（GGUF） |
| 清理模型（Core ML，从 hex 的 GitHub Release 下载） | `scripts/fetch-cleanup-model.sh` | 英文口语清理，中文没用，可删 |
| 打字模型和词表数据 | `HEXKeyboard/TypingModel`（28 MB） | 留英文的，其他语言可删 |
| anoma.ly 网站链接 | 14 处 | 改 |
| Xcode Cloud 发布流程 | `ci_scripts/`、`docs/releasing.md` | 重写 |

**工作量估计**（一个熟悉 Swift 的人）：改名、剥离 hex 特有的东西、能编译装机约 1～2 周；把识别引擎换成 transcribe.cpp（主应用 + 键盘两处，含模型下载和内存门槛）约 1～2 周；中文化整条流水线（hex 的格式化、口语标点、数字、列表等规则大多只针对英语和欧洲语言，中文要走我们的校正层）约 2～3 周；接 spext-core、同步、翻译另算。拼音输入法不在内。hex 的 iOS 代码很多是为英语打字体验写的（滑动输入、自适应触摸、自动纠错），对中文用户价值有限，**可以考虑只取听写相关的部分**（键盘内录音、热会话、App Group 通信、引导和完全访问检测、灵动岛和控制中心），键盘只保留基础的英文布局，这样引入的代码量能少一半以上。

**许可证和署名**【读码】：

- hex 是 MIT，`Copyright (c) 2026 Christopher Langton`。引入的代码要保留这份版权和许可声明（放进 `ios/LICENSE-hex` 或 THIRD_PARTY_NOTICES）。
- 如果保留打字模型和词表，还要带上它们的数据署名：Google Books Ngram（CC BY 3.0）、Leipzig Corpora（CC BY 4.0）、LDNOOBW（CC BY 4.0）、SCOWL、RLA-ES（MPL 1.1，文件级 copyleft）、波兰语的 NKJP / ParlaMint / PoliMorf 等（见 `ios/docs/acknowledgements.md`）。Parakeet 模型是 CC BY 4.0。只取听写部分、不带这些数据，就只需要 MIT 声明。
- 不能用 hex 的名字、图标和品牌。

**发布状态**【读码】：App Store 上有「Hex: voice dictation keyboard」（开发者 Anomaly Innovations, Inc.，版本 1.0.5，最低 iOS 18，免费，仅 iPhone，83 个评分 4.7，描述里写了 iOS 26 起键盘内听写、iOS 18～25 跳主应用录音、听写要完全访问）。`ios/docs/releasing.md` 说明了两条线：TestFlight 内部版本号固定 9.0.0、持续推送；App Store 正式版是 1.0.x。所以 `ROADMAP.md` 说的「已上架」是对的，`ios/README.md` 的「Internal TestFlight」是没更新的旧描述。

## 8. 上架和审核风险

【读码，来源是 App Store 审核指南的公开内容、hex 文档和第三方讨论；没有找到针对听写键盘的公开拒审案例】

| 风险 | 相关条款 | 程度 | 应对 |
|---|---|---|---|
| 键盘内用隐藏 WKWebView 录音 | 没有直接条款，但属于绕过平台限制，Apple 可能在系统更新里关掉，或开始拒审 | 中高 | 保留热会话和跳转主应用两条退路，代码上随时能切；hex 1.0.5、Raycast 已经靠它上架 |
| 键盘打开主应用 | 4.4.1：键盘扩展「不得启动设置以外的其他应用」 | 中 | 只在用户明确点「打开 SPEXT」时打开（hex 的做法：除了这个按钮，什么都不会打开主应用）；iOS 26+ 默认走键盘内听写，尽量不跳 |
| 用运行时调用对扩展不可用的 `openURL` | 2.5.1：只能用公开 API | 中低 | 方法本身是公开的，只是对扩展标记不可用；hex、Wispr Flow 等都在用 |
| 后台保持麦克风（热会话） | 2.5.4：后台模式只能用于它的本来用途 | 中 | 只在用户主动开启时保持，有橙色指示和灵动岛 / 实时活动，有时长上限；审核备注里说明用途 |
| 键盘没有完全访问时必须可用 | 4.4.1：不要求完全访问也要能打字 | 低（会被拒但好满足） | 必须提供基础打字键盘，**不能做成只有听写的键盘**；hex 的全键盘在无完全访问时可以打字 |
| 权限说明 | 5.1.1(iv)：请求权限前的自定义页面不能用「允许」这类字样诱导 | 低 | hex 用「继续」，照做 |
| 录音和文字发到线上识别 / LLM | 5.1.1、5.1.2，隐私标签 | 中 | 默认本地；用线上时明确告知、写进隐私标签和隐私政策；键盘收集的数据只用于键盘功能（4.4.1） |

社区里对「键盘跳主应用录音」的看法是灰色地带，Wispr Flow、Superwhisper、hex 都这样上架了，没找到公开的拒审记录（[safaiyeh/app-store-review-skill 的 4.4.1 摘要](https://github.com/safaiyeh/app-store-review-skill/blob/main/rules/4-design.md)、[verborra #20](https://github.com/dbknv/verborra/issues/20)）。

## 推荐的 M6 路线

1. 先用探针在真机上测三件事（见下一节），确认键盘上限和 SenseVoice 在键盘里的峰值。
2. 从 hex 引入听写相关的部分（不带英文打字的高级功能），改名、剥离 hex 特有依赖。
3. 键盘内识别换成 transcribe.cpp + SenseVoice（mmap、CPU、VAD 分段），主应用热会话换成 Qwen3-ASR 0.6B（CPU）；transcribe.cpp 打 KV 补丁、改 iOS 编译参数，并提回上游。
4. 接 spext-core（动态 framework）做校正和词库，接 LLM 校正补 SenseVoice 的英文。
5. 线上识别作为回退。
6. 候选栏联想先只做英文打字和听写后的续写，中文拼音输入另立项评估。

## 没验证的

| 项目 | 原因 |
|---|---|
| 真机上的一切：键盘内存上限、键盘里跑 SenseVoice 的实际峰值、CPU 速度、WebView 录音在 iOS 18～25 能否用、热会话能活多久 | 没有开发者账号签名，装不到 iPhone 上 |
| 在模拟器里把模型放进键盘进程运行 | 模拟器不限键盘内存，测了也说明不了问题；改为在主应用里测同样的代码，键盘只验证编译链接 |
| WebView 录音 | 模拟器的 WebKit 用模拟麦克风，hex 文档也说只能真机看启动耗时 |
| Qwen3-ASR 1.7B 在 iOS 上 | 键盘肯定放不下，主应用里能否接受要看真机 CPU 速度；没下载 |
| sherpa-onnx | transcribe.cpp 已跑通，不需要退路 |
| 实际提交审核 | 没有账号；也不该在阶段 0 提交 |

## 需要主人做的事

1. **开发者账号**：真机验证最好用付费的 Apple 开发者账号（99 美元 / 年，PLAN 第 7 节待定事项 4）。免费的 Apple ID 也能把应用装到自己手机上跑 7 天，但 App Group 等能力可能受限（我没法验证），探针本身没用 App Group，免费账号大概率够用。要不要买、什么时候买由你定。
2. **真机测键盘内存上限和速度**（约 30 分钟，需要 Mac + iPhone + 数据线）：
   1. 按 [eval/ios-probe/README.md](../../eval/ios-probe/README.md) 跑 `setup.sh`，设置 `PROBE_TEAM=<你的 Team ID>`、`PROBE_BUNDLE_ID=<一个唯一的前缀>`，再跑一遍加 `IOS_ARM_ARCH=armv8.2-a+dotprod+fp16` 的版本做对比。
   2. 用 Xcode 打开 `~/.cache/spext-eval/ios-probe/SpextProbe.xcodeproj`，选你的 iPhone，运行 `ProbeApp`。在 App 里依次点 SenseVoice 和 Qwen 两个按钮，等结果出来后用右上角分享把输出发给我（含每条耗时、footprint）。
   3. 设置 › 通用 › 键盘 › 添加「SPEXT Probe」，打开「允许完全访问」。在任意输入框切到这个键盘：第一行会显示 `limit xxx MB`，就是这台手机键盘扩展的内存上限。点 SenseVoice 按钮，看能不能跑完、峰值多少；再点 Qwen（预期会被系统杀掉，键盘消失，这也是结果）。截图发我。
   4. 告诉我手机型号、内存和 iOS 版本。手头有老一点的 iPhone（4 GB 内存的，比如 iPhone 12）也测一下最好。
3. **体验 hex**：App Store 装「Hex: voice dictation keyboard」（免费），在 iOS 26+ 上试键盘内听写（英文），感受一下按住说话、松开出字的延迟，和热会话（设置里 Keep mic warm）在锁屏、切应用后能不能保持。这能直接回答「热会话能活多久」。
4. 拍板 iOS 的默认识别方式：我的建议是键盘内 SenseVoice + LLM 校正为默认，Qwen3-ASR 0.6B 热会话为高精度模式，线上为回退。

## 复现与清理

```bash
bash eval/setup.sh                 # 克隆 transcribe.cpp、建 venv（模型评测已经用过）
# 另需：rustup target add aarch64-apple-ios aarch64-apple-ios-sim；brew install xcodegen
bash eval/ios-probe/setup.sh       # 编 iOS xcframework 和 spext-core 探针，下载两个模型，生成工程
bash eval/ios-probe/run_sim.sh     # 在模拟器里跑两个模型和 spext-core 检查
```

本次下载约 2.3 GB（hex 仓库浅克隆约 0.2 GB、两个 GGUF 模型 1.1 GB、ASCEND 0.1 GB、Rust 工具链和 crate 约 0.9 GB、xcodegen 10 MB），在 10 GB 预算内。做完已删除 hex、模型、数据、Rust 工具链、探针工程和全部构建产物，只留下模型评测时就有的 transcribe.cpp 源码和 venv；xcodegen 留在 Homebrew 里（复现要用）。
