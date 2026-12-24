# CLAUDE.md

SPEXT v2 是开源 AI 输入助手。桌面端 Fork 自 [Handy](https://github.com/cjpais/Handy)（Tauri 2：Rust 后端 + React/TS 前端），仓库根目录就是 Handy 的代码并保留上游提交历史。

- v2 的规划在 `docs/PLAN.md`：需求、开源基座调研、模型选型、架构、路线图。动手前先读它。
- 跟进上游、我们改过哪些上游文件，见 `docs/upstream.md`。
- 旧版 v1（Windows / C# WPF / .NET Core 3.1 + Whisper API）已归档在 `legacy/v1` 分支和 `v1-legacy-final` 标签，只作参考，不要往里加代码。
- 官网 www.spext.ai 的源码在私有仓库 `noptcha-cloud/spext.ai`（本机 `/Users/mac13/code/spext.ai`，Astro + Cloudflare Workers），2026-12-20 起替换了 Vercel 上的旧站。发新版时改它的 `src/data/release.ts` 再部署，部署令牌和回退方法见那个仓库的 README。

## 跟上游共存的规矩

- **自己的逻辑写在新文件和新目录里，改上游文件只加调用点。** 这样以后 `git merge upstream/...` 冲突最少。
- 不改 Rust crate 名、模块名、内部变量名里的 `handy`，只改用户看得见的名字和标识符。
- 合并上游必须用合并提交（`gh pr merge --merge`），不能 squash，否则上游历史会丢。
- `AGENTS.md` 是上游的文件，原样保留。它的架构说明和代码约定对我们有效；但其中「GitHub workflow for AI coding assistants」一节（PR 模板、功能冻结、去 Handy Discussions 提需求）是针对 Handy 仓库的，**不适用于本仓库**，不要去 Handy 的仓库提 issue / PR / 评论。
- 用 `handy` 命名的东西（`HANDY_*` 环境变量、`handy-recorder` 等依赖、`huggingface.co/handy-computer` 的模型下载）保持不动。

## 目录结构

```
src/                  前端（React + TS + Tailwind，i18n 在 src/i18n/locales/）
  spext/              SPEXT 自己的前端代码：品牌常量、换名、品牌图形（brand/）、关于页的第三方许可证（about/）、模式、校正设置、词库、历史页的搜索和编辑（history/）、
                      「修正上一句」的编辑框（fix/，单独的窗口页面）、联想补全的设置页和诊断面板（autocomplete/）、翻译的目标语言选择、文字翻译设置、历史里的译文（translate/）、同步页（sync/：SyncSettings.tsx 和纯逻辑 syncLogic.ts）、自己的界面文字（locales/）
src-tauri/            Rust 后端和 Tauri 配置（tauri.conf.json）
  src/managers/       音频、模型、转写、历史等核心逻辑
  src/commands/       给前端调用的 Tauri 命令
  src/spext/          SPEXT 自己的 Rust 代码：品牌常量、开关、自动更新开关（updater.rs：配了公钥才打开）、
                      API Key 存系统安全存储（secrets.rs：一个钥匙串条目、迁移明文、读不到时报 notice）、新安装默认值、下载镜像、模式、校正接入、撤销、本机内置 LLM、个人词库、
                      线上识别（asr）、自建识别翻译服务（gateway：设成默认后识别、校正、翻译都由它做，不用本地模型和 LLM）、
                      历史页查询和改后文本（entries）、从修改中学习（learning）、历史保留和录音清理（retention）、「修正上一句」（fix、ax）、
                      联想补全的续写引擎（autocomplete：设置、按需启动续写模型、prewarm / suggest / cancel、调试命令）、
                      联想接到别的应用里（assist：设置 → 控制器、启停、命令；assist_mac：读输入框、灰字窗口、按键拦截、写入；
                      Windows 的实现在 crates/spext-assist-win）、
                      翻译（translate：设置、语音翻译模式的流程、历史里的译文表；translate_text：文字翻译的快捷键动作；
                      translate_mac：macOS 读选区、模拟复制、粘贴替换；
                      多端同步（sync/：后台同步线程和调度 service.rs、密钥存系统钥匙串 secret.rs、同步设置 settings.rs、
                      模式和提示词的同步 docs.rs、Tauri 命令和应用接入 mod.rs、集成测试 tests.rs）
  resources/spext-llm/  随应用分发的 llama-server（不入库，由 crates/spext-llm/build-llama-server.* 编译生成）
tests/                Playwright 端到端测试
scripts/              上游的辅助脚本；scripts/spext/ 是我们的：brand.sh（从 assets/brand 的 SVG 生成全部图标）、
                      check-release-resources.sh（发布前检查 llama-server、VAD 模型、图标）、set-version.sh（统一改版本号）、
                      release-notes.sh、updater-manifest.sh（latest.json）、third-party-licenses.ts（生成第三方许可证清单）
assets/brand/         SPEXT 图标的 SVG 源文件（应用图标、iOS 图标、托盘四种状态）和生成文件的 sha256 清单
.github/workflows/    spext-ci.yml（macOS + Windows + iOS）和 spext-release.yml（只能手动触发的发布构建）是我们的；其余是上游的 Linux 检查
crates/spext-core/    SPEXT 的共享核心库（纯 Rust，不依赖 Tauri）：线上识别的请求和解析（asr.rs）、自建识别翻译服务的接口（gateway.rs）、
                      校正的规则层、提示词组装、输出检查、撤销、
                      个人词库（src/lexicon/：SQLite 存储、拼音、同音候选、直接替换、热词、从历史统计、从用户的修改中学习 learn.rs；
                      data/ 是裁过的 jieba 词典）；联想补全的纯逻辑（src/autocomplete/：取窗口、提示词、清理和截断、
                      按词切分、个人化检索；assist/：接到真实输入框的控制器——状态机、按键和吞放决定、应用策略、
                      光标几何、写入校验、工作线程，平台只实现四个 trait）；翻译（src/translate/：语言判断、提示词、
                      翻译的输出检查、长文分段、文字翻译「读 → 翻译 → 再确认 → 替换」的流程 selection.rs，平台只实现 SelectionHost）
crates/spext-assist-win/  联想补全的 Windows 实现（M3 工作包 3，实验性；不依赖 Tauri，非 Windows 编译成空的）：UIA 读输入框
                      （专用 MTA 线程、带超时）、分层窗口灰字、低级键盘 / 鼠标钩子（被系统摘掉时自己重装）、SendInput 写入；文字翻译的选区读写（selection.rs）；
                      tests/desktop.rs、tests/translate_desktop.rs 是在真实桌面上跑的测试，examples/ 里是 runner 实验和兼容表探测
crates/spext-sync/    多端同步（不依赖 Tauri，iOS 经 crates/spext-ffi 用）：同步密钥和配对链接（key.rs）、逐条加密（crypto.rs）、HLC、
                      线上格式（protocol.rs）、HTTP（transport.rs，ureq 是默认特性，iOS 关掉、改由 Swift 的 URLSession 发）、本地库接入（local/：触发器记改动、同步元数据表、合并；
                      history.rs、lexicon.rs 两个适配器）、模式和提示词这类整份 JSON（docs.rs）、同步引擎（engine.rs）、
                      应用要调的钩子（hooks.rs）、协议一致性检查（conformance.rs）；协议全文在 docs/sync-protocol.md
crates/spext-llm/     本机内置 LLM（不依赖 Tauri）：模型目录（校正模型、续写模型）、按硬件推荐、启动和守护 llama-server、
                      按需启动的进程（managed.rs）、流式可取消的 /completion 客户端（completion.rs）；编译 llama-server 的脚本
crates/spext-ffi/     给 iOS 的 UniFFI 绑定（M6 工作包 1，不依赖 Tauri）：correction、translate、autocomplete、lexicon、
                      history（iOS 自己的 history.db，表结构和桌面端相同）、sync（HTTP 回调给 Swift）；uniffi-bindgen 可执行文件；
                      tests/ 里是多进程同时写、和桌面端的库经参考服务端互相同步的测试；ios_desktop.rs 是 iOS 同步互通测试里的「桌面端设备」
                      （ios/tools/run-interop.sh 带环境变量调用，平时什么都不做）
ios/SpextCore/        Swift 包：SpextCore（生成的绑定 + URLSessionTransport 等便利层）、SpextASR（transcribe.cpp 的 Swift 接口）；
                      Frameworks/ 和 Sources/SpextCore/Generated/ 是构建产物，不入库
ios/scripts/          build-core.sh、build-asr.sh（两个 XCFramework）、test-core.sh（模拟器测试）、link-check.sh（真机切片链接检查）、
                      patches/（transcribe.cpp 的补丁）
ios/（其余）          SPEXT 的 iPhone 应用和键盘（M6；XcodeGen 的 project.yml，最低 iOS 18，生成的 SPEXT.xcodeproj 不入库）：
                      App/（主应用：引导、首页、历史（搜索、筛选、各个版本、编辑和学习）、设置（识别模型下载 ModelDownloader、校正、线上识别、个人词库、
                      翻译和模式 ModesView、联想 AutocompleteSettingsView）、听写控制器和热会话；App/Sync/：多端同步，只在主应用——SyncService 引擎和调度、
                      SyncKeyStore 钥匙串、SyncLogic 纯逻辑、SyncView、QRCode、SyncBackground 后台刷新）、
                      Keyboard/（键盘扩展：键盘控制器（模式按钮、撤销校正、键盘内用哪个识别）、键盘内 WebView 录音、KeyboardExtras（模式切换、文字翻译、联想））、
                      Shared/（App Group 协议 Bridge/、录音 Audio/、键盘界面 KeyboardUI/、Engines/：识别（本机 transcribe.cpp、Apple、线上、
                      选哪个 RecognitionPlanner 和键盘内存门槛）、校正 SpextCorrector、语音翻译 VoiceTranslator、文字翻译 TextTranslation、
                      SQLite 历史和迁移、历史查询 HistoryQuery、编辑和学习 Learning（含键盘撤销的学习队列）、模式 Modes 和它们的同步文档 ModeDocs、
                      钥匙串 SecretStore、模型目录；Autocomplete/：候选栏联想的设置和隐私判断、/v1/completions 客户端、状态机、控制器）、
                      Activity/ 和 Widgets/（实时活动、控制中心按钮）、Resources/（中英文文字、应用图标（scripts/spext/brand.sh 生成））、Tests/（不要宿主的单元测试）、UITests/；
                      听写底层取自 hex（MIT，LICENSE-hex，来源和提交号见 ios/README.md）；Config/Signing.xcconfig 放开发者 Team，不入库
server/               同步的参考服务端 spext-sync-server（Rust + hyper + SQLite，只存密文；Dockerfile、README.md 是部署说明）
  workers/            同一个协议的 Cloudflare Workers + D1 版服务端（TypeScript；README.md 是部署说明，scripts/with-local-worker.sh 起本地 Worker 跑一致性测试）
docs/                 SPEXT 的文档（PLAN.md、phase0/、m1.md ～ m7.md、sync-protocol.md、sync-setup.md（同步的用户文档）、upstream.md、
                      user-guide.md（使用说明）、privacy.md（隐私说明，中英）、release-checklist.md（发版步骤和发版前真机验证清单）、
                      small-llm-eval.md（手机小模型做口语整理的评测）、
                      licenses/（生成的依赖清单和许可证全文））
根目录                README.md / README.en.md、CHANGELOG.md、THIRD_PARTY_NOTICES.md（关于页显示它）、CONTRIBUTING.md、SECURITY.md
eval/                 SPEXT 的评测脚本（音频和模型不入库）；eval/correction/ 是 LLM 校正的文本测试集（含同音词用例、模拟词库、
                      学习闭环的训练句 learning_cases.jsonl）；
                      eval/hotword_score.py 是热词实验的算分；eval/autocomplete/ 是联想补全的评测（阶段 0 + --backend app）；
                      eval/translation/ 是翻译的评测（走应用路径，chrF + 人工分）
prototypes/           SPEXT 阶段 0 的原型
```

`server/` 和 `ios/` 也都是上游没有的新目录。

## 构建和测试

前置：Rust stable（`source ~/.cargo/env`）、[Bun](https://bun.sh/)。平台细节见 `BUILD.md`。

```bash
bun install                      # 依赖
# 开发需要 VAD 模型（仓库里已带 src-tauri/resources/models/silero-vad-v6.2-F32.gguf）
bash crates/spext-llm/build-llama-server.sh   # 编译本机内置 LLM 用的 llama-server（Windows 用 .ps1），约 30 秒，
                                 # 产物在 src-tauri/resources/spext-llm/；不编也能构建，只是「本机内置」不可用

bun run tauri dev                # 开发模式；macOS 上 cmake 报错时加 CMAKE_POLICY_VERSION_MINIMUM=3.5
bun run tauri build              # 发布构建，产物 src-tauri/target/release/bundle/macos/SPEXT.app
bun run tauri build --bundles app  # 只打 .app，不做 dmg

bun run build                    # 前端类型检查 + Vite 构建（tsc && vite build）
bun run lint                     # ESLint
bun run format:check             # Prettier + cargo fmt 检查
bun run check:translations       # 各语言翻译键是否齐全

bun run test:keyboard            # 前端的独立断言脚本（没有 JS 测试框架）
bun run test:spext               # SPEXT 前端逻辑的断言（推荐模型、默认语言、译文修正）
cd src-tauri && cargo test       # Rust 测试
cd crates/spext-core && cargo test   # 共享核心库的测试
cd crates/spext-core && cargo run --release --example lexicon_bench   # 词库的速度实测（候选、替换、热词）
cd crates/spext-llm && cargo test -- --test-threads=1   # 本机 LLM 进程管理；设 SPEXT_LLAMA_SERVER、SPEXT_LLM_TEST_MODEL 时跑冒烟测试
                                 # （SPEXT_LLM_TEST_MODEL 用续写的基座模型也行，0.8B 最快）
python3 eval/correction/run.py --backend app --models-dir <放 GGUF 的目录> --tag app-qwen3.5-4b   # 走应用内置 LLM 的校正评测
python3 eval/correction/run.py --backend none --tag rules-only   # 校正评测（见 eval/correction/README.md）
python3 eval/correction/run.py --backend app --models-dir <目录> --cases homophone_cases.jsonl \
    --lexicon hints --lexicon-base lexicon_base.json --tag <名字>   # 同音词评测：--lexicon off|hints|rules 对应 M1 / 只提示 / 提示 + 直接替换
python3 eval/correction/learn.py --backend app --models-dir <目录> --tag learn-4b   # 学习闭环的模拟评测（--backend none 不用 LLM）
cd src-tauri && cargo test --release history_page_speed -- --ignored --nocapture   # 5 万条历史时一页的查询时间
cd eval/autocomplete && python3 run.py --backend app --models-dir <放续写模型 GGUF 的目录> --app-model qwen3.5-2b-base --tag app-2b
                                 # 联想补全评测：走应用的引擎（--app-cpu 纯 CPU；--skip-run 只按 judgments_app.tsv 重写报告）
cd crates/spext-core && cargo run --release --example autocomplete_bench   # 5 万条历史时个人化检索的速度
SPEXT_LLAMA_SERVER=src-tauri/resources/spext-llm/llama-server \
  python3 eval/translation/run.py --models-dir <放 GGUF 的目录> --app-model qwen3.5-4b --tag app-4b
                                 # 翻译评测：语音翻译、文字翻译都走应用的路径（--skip-run 只按 judgments_<tag>.tsv 重写报告）
cd src-tauri && cargo run --example ghost_check   # 灰字窗口自检（macOS，不要权限，自己退出）
cd crates/spext-assist-win && cargo test   # Windows 实现的纯函数单测（任何平台）
cd crates/spext-assist-win && cargo test --test desktop -- --ignored --test-threads=1
                                 # 在真实桌面上跑记事本的完整流程（只在 Windows；会启动记事本、合成按键，CI 里跑）
cd crates/spext-assist-win && cargo test --test translate_desktop -- --ignored --test-threads=1
                                 # 文字翻译在记事本里的流程（只在 Windows，固定的假译文，CI 里跑）
cd crates/spext-assist-win && cargo run --example compat   # 兼容表（Windows；记事本、WinForms、WPF、Edge、Chrome）
cd crates/spext-sync && cargo test   # 同步：密钥、加密、合并规则
cd server && cargo test          # 同步服务端：防护、一致性、端到端（起真的服务端进程，只听 127.0.0.1）、随机化、小规模
cd server && SPEXT_SYNC_RANDOM_SEEDS=300 SPEXT_SYNC_RANDOM_STEPS=400 cargo test --release --test random   # 随机化多跑
cd server && cargo test --release --test scale -- --ignored --nocapture   # 5 万条历史的首次同步耗时、流量、服务端库大小
cd crates/spext-sync && SPEXT_SYNC_TEST_SERVER=http://127.0.0.1:8787 cargo test --test conformance   # 对任何服务端跑协议一致性检查
cd server && cargo run --release -- --listen 127.0.0.1:8787 --db /tmp/s.db   # 本机起参考服务端（部署见 server/README.md）
cd src-tauri && cargo test --lib spext::sync   # 应用的同步：起真的参考服务端（会先 cargo build server/，或设 SPEXT_SYNC_SERVER_BIN）
cd crates/spext-ffi && cargo test   # iOS 绑定：各接口、多进程同时写、和桌面端的库互相同步（会编 server/）
bash ios/scripts/build-core.sh   # Rust 核心库 → ios/SpextCore/Frameworks/SpextCoreFFI.xcframework + Swift 绑定（约 1 分钟）
bash ios/scripts/build-asr.sh    # transcribe.cpp 275cd50 → CTranscribe.xcframework（源码缓存在 ~/.cache/spext-ios/）
bash ios/scripts/test-core.sh    # 模拟器里跑 Swift 测试（自己建 SPEXT-Core 模拟器、起参考服务端；参数可选 SpextCoreTests:SyncTests）
                                 # 识别的模型测试：加 SPEXT_ASR_MODELS=<放 GGUF 的目录> SPEXT_ASR_MANIFEST=<ASCEND manifest.jsonl>
bash ios/scripts/link-check.sh   # 真机切片链接进最小的应用 + 键盘扩展（XcodeGen，不签名），报体积
cd src-tauri && cargo clippy     # Rust lint
cd ios && xcodegen generate      # 生成 iOS 工程（brew install xcodegen；要 Xcode 27；先跑 build-core.sh、build-asr.sh）
cd ios && xcodebuild -project SPEXT.xcodeproj -scheme SPEXT -destination 'generic/platform=iOS Simulator' build
                                 # iOS 模拟器构建，不用签名；真机目标只编译：-destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO
cd ios && tools/run-interop.sh <模拟器 UDID>   # iOS 同步互通：参考服务端（127.0.0.1 随机端口）+ Rust 的「桌面端设备」+ 模拟器里的 InteropTests、
                                 # SyncServiceTests（先跑过 run-unit-tests.sh 编好测试包，或 BUILD=1）
cd ios && tools/run-unit-tests.sh <模拟器 UDID>   # iOS 单元测试（simctl spawn xctest，不启动应用、不要调试器）；
                                 # 真模型的识别测试：前面加 SIMCTL_CHILD_SPEXT_TEST_MODELS=~/.cache/spext-eval/models SIMCTL_CHILD_SPEXT_TEST_AUDIO=~/.cache/spext-eval/data/ascend；
                                 # 模拟器用 xcrun simctl create 自己建，别动别人的
```

## 发布

```bash
scripts/spext/set-version.sh 2.0.0-beta.2        # 统一改版本号（tauri.conf.json、Cargo.toml/lock、package.json、iOS）；--check 只检查
scripts/spext/brand.sh                           # 改了 assets/brand/*.svg 后重新生成全部图标
scripts/spext/check-release-resources.sh source  # 打包前检查必须的资源（缺 llama-server / VAD 模型 / 图标不对就失败）
bun scripts/spext/third-party-licenses.ts        # 加了依赖后重新生成第三方许可证清单（--check 只检查）
gh workflow run spext-release.yml -f version=2.0.0-beta.1   # 发布构建（只打包、上传 artifact；create_draft_release 默认 false）
```

发版步骤、签名需要的 Secrets、发版前的真机验证清单见 `docs/release-checklist.md`。本机尽量不做完整的发布构建（产物很大），交给 CI。

**自动更新在配公钥前保持关闭**：`spext::updater::disabled()` 在 `tauri.conf.json` 的 `plugins.updater.pubkey` 为空时返回 true。不要往里填 Handy 的公钥或地址；不要自己生成密钥对（由主人生成，步骤见 release-checklist）。

## 代码约定（来自上游 AGENTS.md）

- Rust：提交前 `cargo fmt` 和 `cargo clippy`；显式处理错误，生产代码少用 `unwrap`。
- TypeScript：严格模式，不用 `any`；函数组件加 hooks；Tailwind；路径别名 `@/` → `./src/`。
- 用户可见的文字一律走 i18next（ESLint 会拦硬编码字符串）：先在 `src/i18n/locales/en/translation.json` 加键，再补其他语言，否则 `check:translations` 失败。
- 后台出错一律用 `notices::raise` 报给用户，不要新加事件、toast 或悬浮窗状态，细节见 `AGENTS.md` 的 Error notices 一节。
- **测试能走到的代码不持有、不调用 `AppHandle`**：要用应用里的东西（设置、录音状态、自定义词）就在 `init` 里做成闭包或 trait 传进去。否则测试程序会链接 Tauri 的窗口运行时，Windows 上一启动就 `STATUS_ENTRYPOINT_NOT_FOUND`（M3 工作包 1 踩过）。
- `src/bindings.ts` 由 tauri-specta 生成，改了 Rust 命令后用 debug 模式跑一次应用重新生成（不开窗口：`cd src-tauri && cargo build && ./target/debug/handy --list-models`）。
- 提交信息用约定式前缀（`feat:`、`fix:`、`docs:`、`refactor:`、`chore:`）。

## iOS 模拟器

- 用 iOS 模拟器（`simctl boot`、`xcodebuild test` 等会开模拟器的操作）测完，必须执行 `xcrun simctl shutdown all` 关掉；不要让模拟器在后台一直开着。
