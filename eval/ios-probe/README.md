# ios-probe：iOS 端可行性探针

SPEXT v2 阶段 0 的 iOS 探针：一个最小的 App + 自定义键盘，用来确认

- transcribe.cpp（Handy 的推理引擎）能编到 iOS，并在 App 和键盘扩展里跑 SenseVoice Small、Qwen3-ASR 0.6B；
- 一个 Rust + UniFFI 写的共享库（`core/`，拼音键 + SQLite 词库，代表将来的 `spext-core`）能在 App 和键盘里用；
- 真机上键盘扩展的内存上限是多少、模型在键盘里的峰值内存和速度。

结论见 [docs/phase0/ios-feasibility.md](../../docs/phase0/ios-feasibility.md)。这里只有探针自己的代码，transcribe.cpp 和模型在仓库外的 `$SPEXT_EVAL_HOME`（默认 `~/.cache/spext-eval`）。

## 文件

| 文件 | 作用 |
|---|---|
| `setup.sh` | 编 transcribe.cpp 的 iOS xcframework、编 `core/`、生成 Swift 绑定、下载模型、复制音频、生成 Xcode 工程 |
| `run_sim.sh` | 在 iOS 模拟器里跑两个模型（ASCEND 前 41 条）和 `core/` 检查，打印 MER、耗时、内存 |
| `analyze.py` | 算分（复用 `eval/textnorm.py`） |
| `project.yml.in` | XcodeGen 模板 |
| `App/` | App：模拟器里无界面跑（环境变量控制），真机上有按钮 |
| `Keyboard/` | 键盘扩展：显示键盘内存上限，按按钮在键盘进程里跑模型 |
| `Shared/` | App 和键盘共用：跑模型、读 WAV、读内存 |
| `core/` | Rust 探针 crate（UniFFI） |
| `patches/qwen3-asr-kv-prealloc.patch` | 让 transcribe.cpp 的 Qwen3-ASR 按 `n_ctx` 预分配 KV 缓存（上游写死 2048，多占约 235 MB） |

## 准备

需要：Xcode（带 iOS 模拟器）、[XcodeGen](https://github.com/yonaskolb/XcodeGen)、Rust（[rustup](https://rustup.rs)）。

```bash
bash eval/setup.sh                                        # 克隆 transcribe.cpp、建 venv
brew install xcodegen
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
bash eval/ios-probe/setup.sh                              # 约 5 分钟，下载约 1.2 GB
```

`setup.sh` 的选项（环境变量）：

| 变量 | 默认 | 说明 |
|---|---|---|
| `PROBE_MODELS` | `sensevoice-small qwen3-asr-0.6b` | 打进 App 的模型，key 见 `eval/models.json` |
| `PROBE_CLIPS` | `10` | 打进 App 的 ASCEND 条数，另加一段 30 秒的长音频 |
| `PROBE_KV_PATCH` | `1` | 编译前打 KV 补丁，编完还原源码 |
| `IOS_ARM_ARCH` | 空 | 真机切片的 `GGML_CPU_ARM_ARCH`。上游默认不开 dotprod；对比时设 `armv8.2-a+dotprod+fp16` 或 `armv8.6-a+fp16` |
| `PROBE_TEAM` | 空 | 真机签名用的 Team ID（Xcode › Settings › Accounts 里看） |
| `PROBE_BUNDLE_ID` | `ai.spext.probe` | Bundle ID 前缀，免费账号要换成一个没人用过的 |

## 模拟器

```bash
bash eval/ios-probe/run_sim.sh            # SIM_DEVICE="iPhone 17" N=41 THREADS=4 可调
```

模拟器是 Mac 上的进程：用的是 Mac 的 CPU，不限内存，不计 GPU 内存，所以**速度和内存都不代表 iPhone**，只用来确认能编、能跑、识别结果和 Mac 上一致。

## 真机

1. `PROBE_TEAM=<Team ID> PROBE_BUNDLE_ID=<唯一前缀> bash eval/ios-probe/setup.sh`
2. Xcode 打开 `~/.cache/spext-eval/ios-probe/SpextProbe.xcodeproj`，scheme 选 `ProbeApp`，目标选你的 iPhone，Run。第一次要在 iPhone 的设置 › 通用 › VPN 与设备管理里信任开发者。
3. **App 里**：点每个模型的按钮，跑完后右上角分享输出。看每条的 `wall_ms`（耗时）和 `fp_peak`（峰值内存）。
4. **键盘里**：设置 › 通用 › 键盘 › 键盘 › 添加新键盘 › SPEXT Probe，点进去打开「允许完全访问」。在备忘录里切到它：
   - 第一行的 `limit` 是这台手机给键盘扩展的内存上限（footprint + `os_proc_available_memory`）。
   - 点 SenseVoice 的按钮：在键盘进程里跑前 3 条音频，显示加载后内存和每条的峰值。
   - 点 Qwen 的按钮：预期会超过上限被系统结束（键盘消失，切回系统键盘），这本身就是结果。
   - 截图。
5. 用 `IOS_ARM_ARCH=armv8.2-a+dotprod+fp16` 重跑第 1 步再装一次，对比 App 里的耗时，看 dotprod 能快多少。

键盘从宿主 App 的包里读模型（`Bundle.main` 往上两级），这样不用 App Group，免费账号也能装。正式产品里模型放在 App Group 容器。
