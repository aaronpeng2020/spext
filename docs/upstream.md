# 上游 Handy

SPEXT v2 的桌面端 Fork 自 [Handy](https://github.com/cjpais/Handy)（作者 CJ Pais，MIT 许可，Tauri 2：Rust 后端 + React/TS 前端）。仓库根目录就是 Handy 的代码，保留了上游完整提交历史，用普通的 `git merge` 跟进上游（规划 [PLAN.md](PLAN.md) 5.2 节）。

| 项 | 值 |
|----|----|
| 上游仓库 | `https://github.com/cjpais/Handy.git`，远端名 `upstream` |
| 当前基于 | **v0.10.2**（`a822741f`，2026-11-24 发布） |
| 引入方式 | PR #9，`git merge --allow-unrelated-histories v0.10.2`，合并提交 |
| 改名和切断发布通道 | PR #10 |

## 规矩

1. **自己的逻辑写在新文件和新目录里，改上游文件只加调用点。** SPEXT 的代码放在 `src/spext/`、`src-tauri/src/spext/`，以后还有 `crates/spext-core/`、`ios/`、`server/`。上游文件里只出现 `import ... from "@/spext/..."`、`crate::spext::...` 这样的引用。
2. **只改用户看得见的名字和标识符。** Rust crate 名（`handy`、`handy_app_lib`）、模块名、内部变量、`HANDY_*` 环境变量、`handy-recorder` / `handy-keys` 等依赖、`@handy-computer/models` 包都不改。
3. **上游的翻译文件不动。** 界面里的 Handy 在运行时由 `src/spext/branding.ts` 换成 SPEXT；SPEXT 自己的文字放在 `src/spext/locales/`，以 `spext.*` 键名并入；要修正上游的译文，写在 `src/spext/locales/overrides/<语言>.json`（键路径和上游一致），载入时覆盖上去。合并上游后跑 `bun run test:spext`，它会检查覆盖的键在上游还存在。
4. **合并上游的 PR 必须用合并提交**（`gh pr merge --merge`），不能 squash，否则上游历史丢失，下次合并会把所有上游提交当成新冲突。
5. 通用的缺陷修复可以提回上游，但由人来提；不要让 AI 去 Handy 的仓库开 issue / PR / 评论（Handy 明确拒绝 AI 自动提交的 PR）。

## 合并上游新版本

```bash
# 只在第一次需要；tagOpt 防止上游标签混进我们的标签列表
git remote add upstream https://github.com/cjpais/Handy.git
git config remote.upstream.tagOpt --no-tags

# 确认 gh 的默认仓库是我们自己的（加了 upstream 远端后 gh 可能默认指向 Handy）
gh repo set-default aaronpeng2020/spext

# 取上游的发布标签，放进本地的 handy/ 命名空间（我们自己 v1 的标签也叫 v1.0.x，
# 上游以后发 v1.0.x 时会撞名）。这些标签只留在本地，不推给 origin。
gh release list -R cjpais/Handy --limit 5        # 看最新正式版
git fetch upstream 'refs/tags/v*:refs/tags/handy/v*'

git switch main && git pull
git switch -c merge-handy-vX.Y.Z
git merge handy/vX.Y.Z                            # 解决冲突，见下面的清单
# 构建和测试（见 CLAUDE.md），重点看下面「合并后检查」
git push -u origin merge-handy-vX.Y.Z
gh pr create -R aaronpeng2020/spext --base main --title "chore: 合并上游 Handy vX.Y.Z"
gh pr merge <PR号> -R aaronpeng2020/spext --merge  # 必须 --merge

git merge-base main handy/vX.Y.Z                  # 应该输出 vX.Y.Z 的提交号
```

**不要 `git push --tags`。** 上游的标签只留在本地。（引入 v0.10.2 时上游标签是按原名 `v0.x` 取到本地的，同样不要推。）

### 合并后检查

- `.github/workflows/`：上游新加的工作流会直接生效。凡是需要密钥、会签名、打包或发布的，删掉（我们已删掉的见下表，冲突时保持删除）。
- `src-tauri/tauri.conf.json`：确认 `plugins.updater.endpoints` 只有 SPEXT 自己的地址（`https://github.com/aaronpeng2020/spext/releases/latest/download/latest.json`）、`pubkey` 是 SPEXT 的公钥或空串（绝不能是 Handy 的）、`createUpdaterArtifacts` 仍是 `false`（发布流水线按需打开），`identifier` 仍是 `ai.spext.app`，`version` 是 SPEXT 的版本（上游的版本号冲突时保留我们的，用 `scripts/spext/set-version.sh --check` 核对）。
- 图标：上游改了 `src-tauri/icons/`、`src-tauri/resources/*.png` 的，冲突时保留我们的；跑 `scripts/spext/check-release-resources.sh source`，图标和 `assets/brand/generated.sha256` 对不上就重新跑 `scripts/spext/brand.sh`。上游新加了带 Handy 图形的组件（`src/components/icons/`），换成 `src/spext/brand/` 的。
- `src/content/release-notes/`、`public/release-notes/`：上游新加的 Handy 发布说明和截图删掉（保持删除），只留 SPEXT 自己的。
- `settings.rs`：上游新加的 `store.set("settings", ...)` 也要用 `crate::spext::secrets::settings_for_disk`，否则 API Key 会被明文写回设置文件（`spext::secrets` 的测试 `settings_on_disk_have_no_keys` 只测这个函数本身）。
- 全文搜 `cjpais/Handy`、`handy.computer`，看有没有新的「连回 Handy」的地方（更新、统计、反馈、捐赠入口）。
- 新增的用户可见字符串里如果写死了 `Handy`（不走 i18n），改成引用 `APP_NAME`。

## 我们改了上游哪些文件

### 改名（用户可见的名字和标识符）

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/tauri.conf.json` | `productName` → `SPEXT`，`identifier` → `ai.spext.app` | 产品名、Bundle ID；应用数据目录随 identifier 变成 `~/Library/Application Support/ai.spext.app`，不会和装着的 Handy 混在一起 |
| `src-tauri/src/lib.rs` | 加 `pub mod spext;`；主窗口标题用 `spext::APP_NAME` | 窗口标题 |
| `src-tauri/src/tray.rs` | 托盘版本行 / 提示用 `APP_NAME` | 托盘 |
| `src-tauri/src/cli.rs` | `--help` 简介用 `spext::CLI_ABOUT` | 命令行帮助 |
| `src-tauri/src/llm_client.rs` | `Referer`、`User-Agent`、`X-Title` 改为 SPEXT 和本仓库地址 | 这些头会出现在 OpenRouter 等服务商的用量面板里，不能冒充 Handy |
| `index.html` | `<title>` → SPEXT | 窗口标题 |
| `src/i18n/index.ts` | 载入翻译时调用 `brandTranslation()` | 全部 29 种语言里的 Handy 换成 SPEXT，且不改翻译文件 |
| `src/components/Sidebar.tsx` | 侧栏顶部的 Handy 字标换成 `SpextWordmark`（文字） | 产品名 |
| `src/components/settings/about/AboutSettings.tsx` | 去掉 Handy 的捐赠按钮；「源代码」指向本仓库；致谢里加「基于 Handy」一项 | 关于页 |

### 面向中英混说用户的默认体验（M1 工作包 2）

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/lib.rs` | 命令列表加 `spext::mirror::get_model_mirror`、`set_model_mirror` | 模型下载镜像的设置项 |
| `src-tauri/src/settings.rs` | `get_settings` 里新建设置文件（全新安装）时调用 `spext::apply_new_install_defaults` | 新安装默认识别语言中文、输出简体；已有设置文件的不经过这里 |
| `src-tauri/src/managers/model.rs` | `fetch_hf_file` 开头插一段：设置了镜像就先用上游的 `download_from_mirror` 从镜像下载，失败再走原流程 | 中国大陆访问不了 huggingface.co |
| `src/hooks/useModelCatalog.ts` | 推荐结果套一层 `spextPicks`（依赖里加 `tier`、`offered`） | 说中文时按机器推荐 Qwen3-ASR 1.7B / 0.6B，引导和模型页共用 |
| `src/components/onboarding/onboardingStore.ts` | 默认语言套一层 `spextSuggestedLanguages` | 引导第一屏默认勾选普通话 |
| `src/components/onboarding/OnboardingFlow.tsx` | 保存语言时同时写 `selected_language = spextLanguageIntent(...)` | 只说中英时强制中文，否则回到「自动」 |
| `src/components/onboarding/DownloadStatus.tsx` | 下载失败时显示 `ModelMirrorHint`（改从 hf-mirror.com 下载的开关） | 新用户在引导里下载失败时还进不了设置页 |
| `src/components/settings/advanced/AdvancedSettings.tsx` | 「应用」分组加 `ModelMirrorSetting` | 模型下载来源设置项 |
| `src/bindings.ts` | 重新生成（多了两个命令） | tauri-specta 生成 |
| `package.json` | 加 `test:spext` 脚本 | SPEXT 前端逻辑的断言 |
| `.github/workflows/spext-ci.yml` | 跑 `test:keyboard`、`test:spext` | 同上（这个文件本来就是我们的） |

`src-tauri/src/spext.rs` 改成了目录 `src-tauri/src/spext/`（`mod.rs`、`defaults.rs`、`mirror.rs`），`lib.rs` 里的 `pub mod spext;` 不变。

合并上游时重点看：
- `@handy-computer/models` 升级后中文的推荐变了没有（`bun run test:spext` 会断言中文推荐仍是 Qwen3-ASR）。
- `HANDY_RANKING`（`src-tauri/src/catalog/mod.rs`）没改：它只影响 `--list-models` 里的 `[recommended]` 标记和列表排序，引导和模型页的推荐不用它。
- 上游的 `fetch_hf_file` 结构变了的话，镜像那段插入要跟着挪。

### 输入模式和每个模式一组快捷键（M1 工作包 3）

SPEXT 的代码在 `src-tauri/src/spext/{modes,hotkeys,llm,history}.rs`、`src/spext/modes/`。上游文件里只有下面这些调用点（设计见 [m1.md](m1.md) 工作包 3）：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/Cargo.toml`、`Cargo.lock` | 加 `uuid`（`v7` 特性；本来就是间接依赖） | 新建模式的 id 用 UUIDv7 |
| `src-tauri/src/lib.rs` | 命令列表加 `spext::modes::*`（5 个）、`spext::llm::get_llm_ready`、`spext::history::get_history_mode` | 模式页、历史 |
| `src-tauri/src/shortcut/tauri_impl.rs`、`shortcut/handy_keys.rs` | 启动注册时：默认快捷键表套一层 `spext::modes::with_mode_bindings`；「后处理关着就跳过 `transcribe_with_post_process`」换成 `spext::modes::binding_active` | 新建模式的快捷键也要注册；快捷键注册由模式的启用状态决定 |
| `src-tauri/src/shortcut/mod.rs` | 同上两处（`resume_all_shortcuts`、`register_all_shortcuts_for_implementation`）；`change_binding` 开头调 `spext::modes::check_conflict`，保存后调 `drop_if_inactive`；`change_post_process_enabled_setting` 去掉注册/注销 `transcribe_with_post_process` 那段 | 冲突检测；停用模式的快捷键不注册；后处理开关改为 LLM 总开关 |
| `src-tauri/src/secure_input.rs` | macOS 安全输入的兜底注册里同样换成 `binding_active` | 同上 |
| `src-tauri/src/shortcut/handler.rs` | 传给 coordinator 的触发方式换成 `spext::modes::activation_for` | 每个模式可以有自己的触发方式 |
| `src-tauri/src/transcription_coordinator.rs` | `is_transcribe_binding` 认 `mode_*`；`ACTION_MAP` 查找套 `spext::modes::action_id` | 新建模式走 `transcribe` 动作 |
| `src-tauri/src/actions.rs` | 开始录音时 `spext::modes::announce`（悬浮窗显示模式名）；松开时 `spext::modes::session_for` 决定后处理和提示词；`process_transcription_output` 多一个 `prompt_id` 参数，开头用 `spext::modes::with_prompt` 覆盖选中的提示词；保存历史前 `spext::history::record`；`post_process_transcription` 开头 `spext::llm::provider_ready` 不通过就不发请求；测试里的服务商补上 API 密钥 | 按模式处理；没配 LLM 时直接原样粘贴并提示 |
| `src-tauri/src/managers/transcription_jobs.rs` | 历史里重新转写时传 `spext::history::prompt_for` | 用那条记录的模式的提示词 |
| `src/components/Sidebar.tsx` | 加「模式」页 | 模式管理 |
| `src/components/settings/general/GeneralSettings.tsx` | 「转录」快捷键一行换成 `ModeShortcutList`（每个启用的模式一行） | 快捷键属于模式 |
| `src/components/settings/post-processing/PostProcessingSettings.tsx` | 快捷键一组换成 `ModeShortcutList postProcessOnly` | 同上 |
| `src/hooks/useShortcutCapture.ts` | 设置快捷键失败的提示先过 `spextShortcutError` | 冲突时显示「已被「xx」使用」 |
| `src/overlay/RecordingOverlay.tsx` | `useOverlayMode`；录音条圆点旁显示模式名，卡片加 `moded` 类 | 悬浮窗显示当前模式 |
| `src/components/settings/history/HistorySettings.tsx` | 日期旁加 `HistoryModeTag` | 历史显示模式 |
| `src/bindings.ts` | 重新生成 | tauri-specta 生成 |

合并上游时重点看：
- 上游如果新增了「只在某设置打开时才注册」的快捷键，判断要和 `binding_active` 合在一起。
- 上游改了 `ACTION_MAP`、`is_transcribe_binding`、`process_transcription_output` 的签名或调用处，跟着挪。
- 上游历史表加列不受影响（SPEXT 的模式记录在单独的 `spext_entry_modes` 表）。
- 悬浮窗胶囊的宽度：`src/spext/modes/overlayMode.css` 里带模式名时是 248px，要小于 `overlay.rs` 的 `OVERLAY_WIDTH`（现在 266）。

### LLM 校正：规则层、提示词、保护措施、撤销（M1 工作包 4）

逻辑在 `crates/spext-core/`（规则层、提示词组装、输出检查、撤销的退格计算，纯 Rust、不依赖 Tauri）和 `src-tauri/src/spext/{correction,undo,history}.rs`、`src/spext/correction/`。上游文件里只有下面这些调用点（设计见 [m1.md](m1.md) 工作包 4）：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/Cargo.toml`、`Cargo.lock` | 加路径依赖 `spext-core = { path = "../crates/spext-core" }` | 共享核心库 |
| `src-tauri/src/managers/transcription.rs` | `post_process_transcription_text` 里 Handy 的整理（简繁、自定义词、口头禅、空白）之后调 `spext::correction::apply_rules` | 规则层：中文口头禅、全角标点、中英文间距、重复标点、首尾清理。所有模式都过 |
| `src-tauri/src/actions.rs` | `ProcessedTranscription` 加字段 `spext_correction`（Handy 自己的流程填 `None`）；`process_transcription_output` 后处理开头先调 `spext::correction::process`，返回 `Some` 就用它的结果；保存历史时 `spext::history::record` 多传校正结果；粘贴成功后 `spext::undo::remember`；`ACTION_MAP` 里 `spext::undo::register` | 选中 SPEXT 校正提示词时走限时、检查、退回的流水线；历史记校正状态；「粘贴原文」快捷键 |
| `src-tauri/src/managers/transcription_jobs.rs` | 历史里重新转写后 `spext::history::record_correction` | 重新转写后校正状态跟着更新 |
| `src-tauri/src/settings.rs` | `get_default_settings` 的快捷键表里 `spext::undo::add_default_binding`；`get_settings` 里和 `ensure_post_process_defaults` 一起调 `spext::correction::upgrade_prompt` | 「粘贴原文」的默认快捷键（升级的用户由 Handy 的「补上缺的默认快捷键」补上）；把工作包 3 的占位提示词换成正式版（用户改过的不动） |
| `src-tauri/src/lib.rs` | 命令列表加 `spext::history::get_history_correction`、`spext::correction::{get,set}_correction_settings` | 历史、设置 |
| `src/components/settings/post-processing/PostProcessingSettings.tsx` | API 设置下面加 `<CorrectionSettings />` | 时间预算、「粘贴原文」快捷键 |
| `src/bindings.ts` | 重新生成 | tauri-specta 生成 |
| `.github/workflows/spext-ci.yml` | 加 `crates/spext-core` 的 `cargo test`、`cargo clippy` | 核心库的测试也在 macOS、Windows 上跑（这个文件本来就是我们的） |

历史页的校正标签由已有的 `HistoryModeTag`（SPEXT 的文件）一起显示，`HistorySettings.tsx` 没再改。

合并上游时重点看：
- `post_process_transcription_text` 的整理顺序变了（比如上游开始处理中文标点或间距），规则层要跟着调整，避免做两遍或互相打架。上游测试 `mixed_chinese_english_detected_as_english_is_converted` 等会经过规则层，它们的期望值必须不变。
- `process_transcription_output`、`ProcessedTranscription` 的结构或调用处变了，跟着挪；上游改了后处理请求的方式（`llm_client` 的函数签名、Apple Intelligence 的调用），`spext::correction::request` 跟着改。
- `ACTION_MAP`、默认快捷键表的构造方式变了，`spext::undo` 的两个调用点跟着挪。
- 校正状态在同一个 history.db 里单独的 `spext_entry_corrections` 表，不受上游历史表迁移影响。

### 录音悬浮窗的波纹样式（M1 工作包 5）

代码在 `src/spext/wave/`（波形逻辑、canvas、悬浮窗组件、开发用演示页 `demo/`）和 `src-tauri/src/spext/overlay.rs`。上游文件里只有下面这些调用点（设计见 [m1.md](m1.md) 工作包 5）：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/settings.rs` | `OverlayStyle` 加一项 `Wave`（文档注释里注明是 SPEXT 的） | 波纹是悬浮窗的一种样式，存成 `"wave"` |
| `src-tauri/src/shortcut/mod.rs` | `change_overlay_style_setting` 认 `"wave"` | 设置里能选 |
| `src-tauri/src/actions.rs` | 开始录音时 `Wave` 和 `Minimal` 一样 `show_recording_overlay`；粘贴成功、没有提示时把 `hide_recording_overlay` 换成 `spext::overlay::finish`（传入「这次会话还占着悬浮窗」的判断） | 波纹样式先显示「已输入」再隐藏 |
| `src/overlay/RecordingOverlay.tsx` | `useWaveStyle()`；读设置时 `noteOverlayStyle(...)`；样式是波纹、且不是实时面板时 `return <WaveOverlay ... />` | 波纹样式自己渲染胶囊，事件处理仍用 Handy 的 |
| `src/components/settings/ShowOverlay.tsx` | 样式选项套一层 `withWaveOption` | 下拉框加「波纹」 |
| `src/bindings.ts` | 重新生成（`OverlayStyle` 多了 `"wave"`） | tauri-specta 生成 |
| `package.json` | `test:spext` 也跑 `src/spext/wave/wave.test.ts` | 波纹的纯逻辑测试 |

新安装默认用波纹由 `spext::apply_new_install_defaults`（SPEXT 的文件）调 `spext::overlay::apply_new_install_default`，`settings.rs` 里上游的 `default_overlay_style` 没改（上游测试 `default_overlay_style_is_live_when_overlay_defaults_on` 照常通过）。设置说明文字的修改在 `src/spext/locales/overrides/{zh,en}.json`（新加了英文的覆盖文件）。

合并上游时重点看：
- 上游给 `OverlayStyle` 加了新的样式、或者改了 `match settings.overlay_style` 的地方，`Wave` 要跟着处理（编译器会在穷尽匹配处报错）。
- 上游改了悬浮窗的事件名（`show-overlay`、`hide-overlay`、`recording-ready`、`overlay-notice`、`mic-level`）或 `mic-level` 的数据形状（现在是 16 个 0～1 的频段），`src/spext/wave/` 跟着改；演示页的 `traces.json` 用 `demo/make-traces.ts` 按新算法重新生成。
- 上游改了紧凑悬浮窗的尺寸（`overlay.rs` 的 `OVERLAY_WIDTH` / `OVERLAY_HEIGHT`，现在 266×50），波纹胶囊（`wave.css` 的 `--spw-w` / `--spw-h`，256×40）要小于它。
- 上游改了「粘贴成功后隐藏悬浮窗」那段（`actions.rs` 里 `(true, None)` 分支），`spext::overlay::finish` 的调用跟着挪。

### 线上识别（M1 工作包 6）

逻辑在 `crates/spext-core/src/asr.rs`（识别方式、编码、请求体、结果解析）、`src-tauri/src/spext/asr.rs`（设置、发请求、退回本地）、`src-tauri/src/spext/history.rs`（`spext_entry_asr` 表）、`src/spext/asr/`。上游文件里只有下面这些调用点（设计见 [m1.md](m1.md) 工作包 6）：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/actions.rs` | `start()` 开头 `let online = spext::asr::begin(...)`；线上时跳过本地模型的加载和「没有模型」的检查（`!online &&`），不当作流式模型、不开 `start_stream`；`stop()` 里 `tm.transcribe_recording(samples)` 换成 `spext::asr::transcribe(...).await`；粘贴成功时的提示多 `.or(spext_asr_notice)`（退回本地的提示）；识别失败的提示换成 `spext::asr::failure_notice(&err)` | 线上识别不需要本地模型；失败时退回本地或报「线上识别失败」，失败的录音照旧存进历史 |
| `src-tauri/src/managers/transcription_jobs.rs` | `tm.transcribe_in_chunks(...)` 包一层 `spext::asr::retranscribe` | 历史里重试、转写文件也按模式的识别方式 |
| `src-tauri/src/managers/transcription.rs` | `post_process_transcription_text` 改成 `pub(crate)` | 线上识别的文本也过 Handy 的整理（简繁、自定义词、口头禅）和规则层 |
| `src-tauri/src/notices.rs` | `NoticeCode` 加 `OnlineAsrFallback`（Warning）、`OnlineAsrFailed`（Error），托盘标题由 `spext::asr::tray_title` 给 | 走 Handy 唯一的报错通道；标题在 SPEXT 自己的翻译里，不改上游翻译文件 |
| `src-tauri/src/lib.rs` | 命令列表加 `spext::asr::*`（6 个）、`spext::history::get_history_asr` | 设置页、历史 |
| `src/lib/notices.ts` | 两个新代码的标题和说明（`spext.asr.notice.*`） | 同上 |
| `src/components/Sidebar.tsx` | 加「线上识别」页（图标和组件都从 `@/spext/asr/AsrSettings` 引入） | 设置界面 |
| `src/overlay/RecordingOverlay.tsx` | 精简样式的录音行、处理中行的右侧加 `<OnlineBadge />` | 悬浮窗的线上标识（波纹样式在 SPEXT 自己的 `WaveOverlay.tsx` 里加） |
| `src/bindings.ts` | 重新生成（调试版 `handy --list-models`） | tauri-specta 生成 |

依赖：`crates/spext-core` 加了 `serde_json`、`flacenc`（纯 Rust 的 FLAC 编码，Apache-2.0，关掉默认特性），`src-tauri/Cargo.lock` 跟着变。`src-tauri/Cargo.toml` 没改（multipart 请求体自己拼，不开 reqwest 的 `multipart` 特性）。

合并上游时重点看：
- `TranscribeAction::start` 里加载模型、判断流式、`start_stream` 的写法变了，`!online` 的几处判断跟着挪；`stop()` 里 `transcribe_recording` 的调用处、失败时存空历史的逻辑变了，跟着挪。
- `Transcription` 结构、`post_process_transcription_text` 的签名变了，`spext::asr::finish_online` 跟着改。
- 上游给 `NoticeCode` 加了新代码不受影响；上游改了 `tray_title` 的写法（比如不再从翻译文件生成），两个 SPEXT 代码跟着改。
- 上游自己加了线上识别（Handy 目前定位完全离线，可能性不大），要评估两套怎么合。

### 自建识别翻译服务

「线上识别」里类型是 `gateway` 的服务商：设成默认识别方式后，识别、校正、翻译都由它做。逻辑在 `crates/spext-core/src/gateway.rs`（地址、请求体、结果解析、语言编号）、`src-tauri/src/spext/gateway.rs`（取整理稿当校正结果、调翻译接口）、`src/spext/asr/`（`useGateway.ts`、`GatewayStep.tsx`、`GatewayStatus.tsx`）。上游文件里只有下面这些调用点，作用都是启用后不显示用不上的本地模型和 LLM 选项：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/tray.rs` | `MenuInputs` 加 `hide_models`，为真时从菜单里去掉模型子菜单、「卸载模型」和后面的分隔线 | 没有本地模型时托盘不列模型 |
| `src/components/Sidebar.tsx` | 按 `useEngineSettings()` 收起「模型」「后处理」页 | 设置界面 |
| `src/components/footer/Footer.tsx` | 启用时用 `<GatewayStatus />` 代替 `<ModelSelector />` | 底栏显示服务名 |
| `src/components/settings/advanced/AdvancedSettings.tsx` | 「卸载模型」「长录音分段」两项按 `showModels` 显示 | 只对本地模型有用 |
| `src/components/onboarding/OnboardingFlow.tsx` | 启用时跳过 `model`、`correction` 两步，`modelReady` 为真；`model` 这一步可以换成 `<GatewayStep />` | 引导里填地址和密钥 |
| `src/components/onboarding/screens/Model.tsx` | 加 `extra`（选项下面的内容） | 放「有自建的识别翻译服务？」入口 |
| `src/components/onboarding/screens/TryIt.tsx` | `model` 只要 `name`；`onChangeModel` 可以不传，不传就不显示「试试更快的模型」 | 用服务时没有模型可换 |

合并上游时重点看：引导的步骤（`STEP_ORDER`）或「模型就绪」的判断变了，`OnboardingFlow.tsx` 里的两处跟着改；托盘菜单的结构变了，`hide_models` 去掉的几项跟着改。

### 本机内置 LLM（M1 工作包 7）

逻辑在 `crates/spext-llm/`（模型目录、按硬件推荐、启动和守护 llama-server、本机 HTTP）、`src-tauri/src/spext/local_llm.rs`（服务商、按需启动、空闲卸载、预热、下载）、`src/spext/local-llm/`（设置面板、引导步骤、致谢）。llama-server 由 `crates/spext-llm/build-llama-server.sh` / `.ps1` 从固定版本的 llama.cpp 源码编译，放进 `src-tauri/resources/spext-llm/`（不入库，由 Handy 已有的 `resources/**/*` 打包）。上游文件里只有下面这些调用点（设计见 [m1.md](m1.md) 工作包 7）：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/main.rs` | 最前面（识别工作进程的判断之后）加 `spext::local_llm::handle_guard_invocation()` | 应用带 `--spext-llm-guard` 再启动自己当守护进程，应用退出时守护结束 llama-server，不留孤儿进程 |
| `src-tauri/src/lib.rs` | `initialize_core_logic` 里 `spext::local_llm::init(app_handle)`；命令列表加 `spext::local_llm::*`（5 个） | 进程管理和空闲卸载；设置页、引导 |
| `src-tauri/src/settings.rs` | `get_settings` 的补默认值链上加 `spext::local_llm::ensure_provider` | 服务商列表里加「本机内置」（老用户升级后也有） |
| `src-tauri/src/actions.rs` | `post_process_transcription` 取 API 密钥那段换成 `spext::local_llm::resolve(...)`（本机内置时按需启动、换成真实地址和密钥，其他服务商原样返回）；`start()` 里加 `spext::local_llm::prewarm(...)` | Handy 自己的后处理提示词也能用本机内置；开始录音时预热 |
| `src-tauri/src/managers/model.rs` | `mod download` 改成 `pub(crate) mod download` | 复用 Handy 的断点续传下载器 |
| `src-tauri/src/managers/model/download.rs` | `download_http_resumable_with_events`、`HttpDownloadOutcome`、`HttpDownloadEvent` 改成 `pub(crate)` | 同上（校验大小和 sha256、断点续传、取消） |
| `src-tauri/Cargo.toml`、`Cargo.lock` | 加依赖 `spext-llm = { path = "../crates/spext-llm" }` | |
| `src/components/settings/post-processing/PostProcessingSettings.tsx` | 服务商下拉框的选项过一遍 `withLocalProviderLabel`；选「本机内置」时 API 密钥一栏换成 `<LocalLlmSettings />`、不显示模型一栏 | 本机内置没有密钥和模型名，只有自己的模型下载、选用 |
| `src/components/onboarding/onboardingStore.ts`、`OnboardingFlow.tsx` | `OnboardingStep` 和 `STEP_ORDER` 在 `model` 后加 `correction`；`switch` 里加对应的 `<CorrectionModelStep />` | 引导里可跳过的「下载校正模型」 |
| `src/components/settings/about/AboutSettings.tsx` | 致谢里加 `<LocalLlmAcknowledgment />` | llama.cpp（MIT）、Qwen3.5（Apache-2.0） |
| `src/bindings.ts` | 重新生成（调试版 `handy --list-models`） | tauri-specta 生成 |
| `.github/workflows/spext-ci.yml` | 编译 llama-server（按脚本缓存）、`crates/spext-llm` 的测试和 clippy、冒烟测试 | |

合并上游时重点看：
- 上游改了 `post_process_transcription` 取服务商、密钥的写法，`resolve` 的调用跟着挪（它返回的 `provider` 带真实地址，后面的请求要用它）。
- 上游改了 `ModelUnloadTimeout`、`AudioRecordingManager::is_recording`，`local_llm::idle_tick` 跟着改。
- 上游改了模型下载器（`download_http_resumable_with_events` 的签名、事件名 `model-download-*`），`local_llm::download_local_llm_model` 和前端 `useLocalLlm.ts` 跟着改。
- 上游改了 `main.rs` 里识别工作进程的入口，守护进程的判断要留在它旁边（必须在 Tauri 启动之前）。
- 上游改了引导的步骤（`STEP_ORDER`），`correction` 放在选识别模型之后。
- 上游自己加了内置 LLM（Handy 有 Apple Intelligence 和 OpenAI 兼容服务商，目前没有内置），要评估两套怎么合。

### 个人词库（M2 工作包 1）

逻辑在 `crates/spext-core/src/lexicon/`（存储、拼音、分词、候选、直接替换、热词挑选、从历史统计、导入导出）、`src-tauri/src/spext/lexicon.rs`（打开 `spext.db`、命令、流水线里的调用）、`src/spext/lexicon/`（词库页、致谢）。数据在单独的 `spext.db`，Handy 的 `history.db` 只读不写。设计见 [m2.md](m2.md)。上游文件里只有下面这些调用点：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/managers/transcription.rs` | `run_setup` 里 `vocabulary_for_model(...)` 外面包一层 `spext::lexicon::vocabulary(info.supports_vocabulary, ..., settings)` | 识别时在 Handy 的自定义词之后追加词库挑的热词 |
| `src-tauri/src/lib.rs` | `initialize_core_logic` 里 `spext::lexicon::init(app_handle)`；命令列表加 `spext::lexicon::*`（12 个） | 打开词库、统计积压的历史；词库页 |
| `src/components/Sidebar.tsx` | 加「词库」页（图标和组件都从 `@/spext/lexicon/LexiconSettings` 引入） | 设置界面 |
| `src/components/settings/about/AboutSettings.tsx` | 致谢里加 `<LexiconAcknowledgment />` | jieba 词典、pinyin-data（都是 MIT） |
| `src/bindings.ts` | 重新生成（调试版 `handy --list-models`） | tauri-specta 生成 |
| `src-tauri/Cargo.lock` | spext-core 新依赖（`rusqlite` 和 Handy 同版本、`pinyin`、`jieba-rs`） | |

规则层的直接替换、提示词里的候选、保存历史后的增量统计都接在 SPEXT 自己的文件里（`spext/correction.rs` 的 `apply_rules` 和 `process`、`spext/history.rs` 的 `record`），没有新的上游调用点。

合并上游时重点看：
- 上游改了 `run_setup` / `vocabulary_for_model`（比如热词改成别的结构，或不再把自定义词全部传给模型），`spext::lexicon::vocabulary` 跟着改。
- 上游改了 `echoes_vocabulary`（模型把词表念出来时丢掉结果）的判断，看词库热词的条数是否还合适（m2.md「热词实测」）。
- 上游改了 `transcription_history` 表（`id`、`transcription_text`、`post_processed_text` 三列），`spext::lexicon::read_history_since` 跟着改。
- 上游改了 `custom_words` 的存法，`spext::lexicon` 里并入索引的那段跟着改。

### 从修改中学习、历史长期保留（M2 工作包 2）

逻辑在 `crates/spext-core/src/lexicon/learn.rs`（对齐、分类、哪一层、写进词库）、`src-tauri/src/spext/`（`entries.rs` 改后文本和历史页查询、`learning.rs`、`retention.rs` 保留设置和录音清理、`fix.rs`「修正上一句」、`ax.rs` macOS 读输入框）、`src/spext/history/`、`src/spext/fix/`。改后的文本存在 `history.db` 里 SPEXT 自己的表 `spext_entry_edits`，Handy 的历史表一列不改。设计见 [m2.md](m2.md)。上游文件里的调用点：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/lib.rs` | `initialize_core_logic` 里 `spext::retention::init(app_handle)`；命令列表加 `spext::entries::*`（3 个）、`spext::retention::*`（2 个）、`spext::fix::*`（3 个）、`spext::lexicon::set_lexicon_pair_disabled` | 升级用户的保留设置迁移一次、清理过期录音；历史页、录音保留、「修正上一句」、停用改正对 |
| `src-tauri/src/notices.rs` | `NoticeCode` 加 `FixLastCopied`（警告级），托盘标题取 `spext::fix::tray_title` | 「修正上一句」不能在原处替换时提示「改后的文字已复制」 |
| `src-tauri/capabilities/default.json` | `windows` 加 `spext_fix` | 「修正上一句」的编辑框窗口要调命令 |
| `src/components/settings/history/HistorySettings.tsx` | 取一页换成 `commands.getSpextHistoryPage`（带筛选，另外带回改后文本、录音在不在）；加 `HistoryToolbar`；显示和复制的文本换成 `displayText`（改后 > 校正后 > 原文）；每条加编辑按钮、`HistoryEditor`、`HistoryVersions`；录音被清理了的不显示播放器、「重新转写」置灰；有筛选时新条目不插进列表；监听 `spext-history-edited` 刷新 | 搜索筛选、编辑、录音按期限清理 |
| `src/components/settings/advanced/AdvancedSettings.tsx` | 历史分组加 `AudioRetentionSetting` | 录音文件保留天数 |
| `src/lib/notices.ts` | `FixLastCopied` 的标题和说明（文字在 `src/spext/locales/`） | 同上 |
| `vite.config.ts` | `rollupOptions.input` 加 `spext_fix` | 编辑框是单独的页面 |
| `src/bindings.ts` | 重新生成（调试版 `handy --list-models`） | tauri-specta 生成 |

默认值：全新安装 `recording_retention_period = Never`（`spext::defaults` 里调 `retention::apply_new_install_default`）；「修正上一句」的默认快捷键由 `spext::undo::add_default_binding` 一起加（已有调用点）；粘贴后记下文本由 `spext::undo::remember` 转给 `spext::fix::remember`（已有调用点）。「自动删除录音」在中英文界面改叫「自动删除历史记录」（`src/spext/locales/overrides/`），因为 Handy 删的是整条记录。

合并上游时重点看：
- 上游改了 `get_history_entries` 或 `HistoryEntry` 的字段，`spext::entries::page_in` 的查询和 `map_row` 跟着改（它直接读 `transcription_history`）。
- 上游改了 `HistorySettings.tsx` 的分页、条目组件，上面几处调用点重新接。
- 上游改了保留设置的含义（`recording_retention_period`、`history_limit`、`cleanup_*`），`spext::retention` 的迁移条件跟着看。
- 上游改了 `NoticeCode` 或 `notices.ts` 的结构，`FixLastCopied` 跟着改。

### 联想补全的续写引擎（M3 工作包 1）

逻辑在 `crates/spext-core/src/autocomplete/`（取窗口、提示词、清理和截断、按词切分、个人化检索）、`crates/spext-llm/`（续写模型目录、`completion.rs` 流式客户端、`managed.rs` 按需启动的进程）、`src-tauri/src/spext/autocomplete.rs`（设置、引擎、命令）、`src/spext/autocomplete/`（设置页）。续写模型是单独的一个 llama-server 进程，和校正模型互不影响。设置存在 Handy 设置文件的独立键 `spext_autocomplete`。设计见 [m3.md](m3.md)。上游文件里的调用点：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/lib.rs` | `initialize_core_logic` 里 `spext::autocomplete::init(app_handle)`；命令列表加 `spext::autocomplete::*`（6 个） | 引擎初始化（联想关着时什么都不启动）；设置页、模型下载、「试一试」 |
| `src/components/Sidebar.tsx` | `SECTIONS_CONFIG` 加 `autocomplete` 一页 | 联想补全的设置页 |
| `src/bindings.ts` | 重新生成（调试版 `handy --list-models`） | tauri-specta 生成 |

合并上游时重点看：
- 上游改了 `ModelUnloadTimeout` 的取值，`spext::autocomplete::Engine::idle_tick` 跟着看（联想的空闲卸载跟随这个设置，「立即」按 1 分钟算）。
- 上游改了 `transcription_history` 的列，`spext::autocomplete::read_history` 的查询跟着改（和 `spext::entries` 一样直接读表）。

### 联想补全接到别的应用里（M3 工作包 2）

逻辑在 `crates/spext-core/src/autocomplete/assist/`（状态机、按键决定、应用策略、光标几何、写入校验、工作线程）、`src-tauri/src/spext/assist.rs`（设置 → 控制器、启停、命令）、`src-tauri/src/spext/assist_mac.rs`（macOS 的读输入框、灰字窗口、按键拦截、写入）、`src-tauri/src/spext/ax.rs`（扩充）、`src/spext/autocomplete/AssistSettings.tsx`。启动由 `spext::autocomplete::init` 调 `spext::assist::init`，不另加上游调用点。上游文件里的改动：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/lib.rs` | 命令列表加 `spext::assist::*`（5 个） | 设置页的状态、诊断、打开系统设置、清空记录 |
| `src/bindings.ts` | 加 5 个命令、`AssistState`、设置的新字段 | tauri-specta 生成的格式（这次手加，见 m3.md） |

合并上游时重点看：
- 上游改了 `AudioRecordingManager::is_recording`，`spext::assist::init` 里的录音判断跟着改。
- 上游的 `handy-keys` 也建了一个会话级的主动过滤 tap（快捷键）。两个 tap 互不影响（我们的只在有灰字时吞接受键），上游改了快捷键的拦截方式时确认一下 Tab、⌥→ 没被它先吞。

### 联想补全的 Windows 实现（M3 工作包 3）

逻辑在新 crate `crates/spext-assist-win/`（UIA 读输入框、分层窗口灰字、低级键盘 / 鼠标钩子、`SendInput` 写入；不依赖 Tauri，非 Windows 平台编译成空的）。`src-tauri/src/spext/assist.rs`（我们的文件）里加了 Windows 的工厂。上游文件里的改动：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/Cargo.toml`、`Cargo.lock` | `[target.'cfg(windows)'.dependencies]` 加路径依赖 `spext-assist-win`（它用的 `windows` 0.61.3 和上游同一个版本，只多开了几个特性） | Windows 实现 |
| `src/bindings.ts` | `AssistState` 加 `experimental`、`platform` | tauri-specta 生成的格式（这次手加，见 m3.md） |
| `.github/workflows/spext-ci.yml` | 新 job `assist (windows-latest)`：单元测试、clippy、记事本上的桌面测试（必过），中文输入法测试、实验、兼容表（不拦合并） | 这个文件本来就是我们的 |

合并上游时重点看：
- 上游升级 `windows` crate 的版本时，`crates/spext-assist-win/Cargo.toml` 跟着升（两边同一个版本才不多编一份），API 有变化要改代码。
- 上游的 `handy-keys` 在 Windows 上也装低级键盘钩子（快捷键）。后装的钩子先被调用；我们的只在有灰字时吞接受键，上游改了快捷键的拦截方式时确认 Tab、Alt+→ 没被它先吞。
- Handy 用 enigo 粘贴识别结果，enigo 合成的按键 `dwExtraInfo` 是 100（enigo 0.6 的 `EVENT_MARKER`），我们的钩子按它认出「本进程合成的」放行。上游升级 enigo 时确认这个值没变。

### 翻译（M4）

逻辑在 `crates/spext-core/src/translate/`（语言判断、提示词、翻译的输出检查、长文分段、文字翻译「读 → 翻译 → 再确认 → 替换」的流程）、
`src-tauri/src/spext/translate.rs`、`translate_text.rs`、`translate_mac.rs`（我们的文件）和 `crates/spext-assist-win/src/selection.rs`。
语音翻译借用模式的会话把虚拟提示词 id `spext_translate:<目标语言>` 带到 Handy 的 `process_transcription_output`，
由已有的调用点 `spext::correction::process` 转给翻译，不改 Handy 的函数签名。上游文件里的改动：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/actions.rs` | 粘贴后「后处理失败」的提示码改成 `spext::translate::fallback_notice(...)` 给的（翻译没成时是 `TranslationFailed`，其他情况仍是 `PostProcessFailed`） | 翻译失败要提示「翻译失败，已输入原文」，不是「未经后处理」 |
| `src-tauri/src/notices.rs` | `NoticeCode` 加 `TranslationFailed`、`TranslateCopied`、`TranslateFailed`，级别和托盘标题（标题在 `spext::translate_text::tray_title`） | 走 Handy 统一的提示通道（AGENTS.md 的 Error notices） |
| `src/lib/notices.ts` | 三个新提示码的文字（键在 `src/spext/locales/`） | 同上 |
| `src-tauri/src/lib.rs` | 注册 `get_translate_settings`、`set_translate_settings`、`get_history_translation` | 设置页、历史页用 |
| `src/bindings.ts` | 重新生成 | tauri-specta |
| `src/spext/locales/overrides/*.json` | Handy「翻译为英语」开关的说明里加一句「要说中文出英文用『模式』页的翻译模式」 | 上游的开关保留不动（只有部分 Whisper 模型支持，Qwen3-ASR 下本来就不显示），只指个路 |

合并上游时重点看：
- `process_transcription_output` 的签名或 `ProcessedTranscription` 的字段变了，确认 `spext::correction::process` 还在后处理最前面调用。
- 上游如果给 `NoticeCode` 加了码，和我们的三个码一起保持 `level()`、`tray_title()` 的 match 完整。

### 多端同步（M5 工作包 1）

逻辑在 `crates/spext-sync/`（协议、加密、引擎、本地库接入）和 `server/`（参考服务端），都是新目录，**没有改任何上游文件**，也还没接进应用（工作包 2）。
接进应用后会在 Handy 的 `history.db` 里做这些（由 `spext-sync` 在打开库时建，不走 Handy 的迁移、不改 `user_version`）：

- 新表 `spext_sync_*`（同步元数据、改动记录、条目的同步 id）；
- `transcription_history` 上的触发器 `spext_sync_th_ins` / `_upd` / `_del`（同步没开时什么都不记），以及索引 `spext_sync_th_file`（按 `file_name` 查，5 万条时没有它同步慢几十倍）。列一列不加。

跟上游时要注意：

- 上游给 `transcription_history` 加列：`crates/spext-sync/src/local/history.rs` 的 `HANDY_COLUMNS` 要不要加进同步记录（加了要考虑老版本客户端收到多出的字段，按协议是忽略）。
- 上游删列或改列名：`HANDY_COLUMNS` 跟着改，否则打开库时 `install` 报错（它会检查这些列在不在）。
- 上游自己加了按 `file_name` 的索引：可以删掉我们的 `spext_sync_th_file`，不删也只是多一个索引。
- 上游改了删除历史的代码（`managers/history.rs` 的 `delete_entry`）：工作包 2 在那里加了一行 `spext::sync::entry_deleted`（见下一节），合并时保留。

### 多端同步接进应用（M5 工作包 2）

逻辑在 `src-tauri/src/spext/sync/`、`src/spext/sync/`（新目录）。上游文件里的改动：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/src/managers/history.rs` | `delete_entry` 删掉录音后调 `crate::spext::sync::entry_deleted(&conn, &entry.file_name)`；`apply_migrations` 从私有改成 `pub(crate)` | 用户手动删除要传到别的设备（按条数 / 时间清理不调）；集成测试要用 Handy 自己的迁移建库 |
| `src-tauri/src/lib.rs` | 启动时 `spext::sync::init`；注册 17 个 `spext::sync::sync_*` 命令；`RunEvent::Exit` 里调 `spext::sync::shutdown()` | 后台同步线程；退出时停下、最多等 3 秒推完 |
| `src-tauri/src/notices.rs` | `NoticeSource` 加 `Sync`，`NoticeCode` 加 `SyncStopped`（Warning），托盘标题由 `spext::sync::tray_title` 给 | 同步需要用户处理时走 Handy 统一的提示通道 |
| `src-tauri/Cargo.toml`、`Cargo.lock` | 加 `spext-sync`（路径依赖）、`qrcode`、`gethostname`、`keyring`（macOS / Windows 分平台的特性） | 见 m5.md「新依赖和体积」 |
| `src/components/Sidebar.tsx` | 加「同步」页 | |
| `src/components/settings/history/HistorySettings.tsx` | 没有录音时的说明换成 `noAudioKey(extra)`（别的设备来的显示「来自别的设备」）；收到 `spext-sync-changed` 且有历史改动时重新加载；乐观更新的 `extra` 补上 `remote` | 历史页 |
| `src/lib/notices.ts` | `SyncStopped` 的文字（键在 `src/spext/locales/`） | |
| `src/bindings.ts` | 加 17 个命令和相关类型 | tauri-specta |

`history.db` 和 `spext.db` 里的同步表、触发器只在用户打开同步后才建，停止同步时删掉触发器（见 m5.md）。
合并上游时重点看：`delete_entry` 的结构变了，确认钩子仍在删除行**之前**、拿得到 `file_name`；`RunEvent` 的处理改了，确认 `Exit` 里还调 `shutdown`。

### 发布准备（M7）

SPEXT 的代码在 `assets/brand/`（图标的 SVG 源文件）、`scripts/spext/`（生成图标、检查资源、改版本号、发布说明、更新清单、第三方许可证）、`src/spext/brand/`、`src/spext/about/`、`src-tauri/src/spext/{secrets,updater}.rs`、`.github/workflows/spext-release.yml`（设计见 [m7.md](m7.md)）。上游文件的改动：

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/icons/`（全部）、`src-tauri/resources/` 的 12 个托盘 PNG | 内容换成 `scripts/spext/brand.sh` 从 `assets/brand/*.svg` 生成的；删掉 `icons/logo.png`（没有引用） | Handy 的名称和图标不在开源授权范围内。托盘图标沿用上游的文件名（`handy.png`、`tray_idle.png` ……），`tray.rs` 不用改 |
| `src/components/icons/HandyHand.tsx`、`HandyMascot.tsx`、`HandyTextLogo.tsx` | 删除 | Handy 的手形、手套吉祥物、字标 |
| `src/components/Sidebar.tsx`、`FileDropOverlay.tsx` | `HandyHand` 换成 `SpextMark`（`@/spext/brand/SpextMark`） | 侧栏「通用」图标、拖文件进来的提示 |
| `src/components/shared/Mascot.tsx` | `HandyMascot` 换成 `SpextBadge`（应用图标），动画不变 | 引导页的吉祥物 |
| `src/components/onboarding/screens/Welcome.tsx` | `HandyTextLogo` 换成 `SpextWordmark` | 引导第一屏的字标 |
| `src/content/release-notes/0.*.md`、`public/release-notes/`、`sponsor-images/` | 删除；加 `src/content/release-notes/2.0.0.md` | Handy 的发布说明（含 Handy 的截图和 issue 链接）、Handy 赞助商的图片 |
| `src/components/settings/about/AboutSettings.tsx` | 致谢里加 `<ThirdPartyNotices />`；取不到版本号时显示空（上游写死 `0.1.2`） | 关于页能看到第三方许可证 |
| `src-tauri/src/settings.rs` | 5 处 `store.set("settings", serde_json::to_value(...))` 换成 `crate::spext::secrets::settings_for_disk(...)`；`get_settings` 最后调 `spext::secrets::fill_settings`，有明文时再写一次盘 | API Key 存系统安全存储，设置文件里只留空串；老用户的明文迁移 |
| `src-tauri/src/shortcut/mod.rs` | `change_post_process_api_key_setting` 里 Key 清空时调 `spext::secrets::forget_llm_key` | 空串不当作删除（见 `spext::secrets` 的说明），清空要显式删 |
| `src-tauri/src/notices.rs` | `NoticeCode` 加 `ApiKeysUnavailable`（Warning），托盘标题由 `spext::secrets::tray_title` 给 | 读不到钥匙串时提示怎么恢复 |
| `src/lib/notices.ts`、`src/bindings.ts` | 新 notice 的文字；`NoticeCode` 手工加 `"ApiKeysUnavailable"`（和 tauri-specta 生成的格式一致） | 同上 |
| `src-tauri/tauri.conf.json` | `version` → `2.0.0-beta.1`；`bundle` 加 `publisher`、`homepage`、`copyright`、`shortDescription`；`plugins.updater.endpoints` 填 SPEXT 的 `latest.json` 地址（`pubkey` 仍为空，所以更新仍关着） | 版本号；安装包和「关于本机」里的发布者信息；更新通道 |
| `src-tauri/Cargo.toml`、`Cargo.lock` | `version` → `2.0.0-beta.1`；`description` → `SPEXT`；`authors` 加 `SPEXT contributors`（包名 `handy` 不改） | 版本号；Windows 可执行文件的描述 |
| `package.json`、`bun.lock` | `version` → `2.0.0-beta.1`；加 `remark-gfm`（关于页渲染许可证表格） | |
| `CONTRIBUTING.md` | 换成 SPEXT 的 | 上游的是 Handy 的功能冻结和 Discussions 流程；冲突时保留我们的 |
| `README.md` | 重写成 SPEXT 的项目首页（另有 `README.en.md`） | |
| `src-tauri/src/engine_supervisor/supervisor.rs` | 「应用运行中被更新或移动，请重启」的错误文字里的 Handy 换成 `spext::APP_NAME` | 这句会作为识别失败的 notice 详情显示给用户 |

版本号以后一律用 `scripts/spext/set-version.sh` 改。

### 切断上游的发布通道

| 文件 | 改动 | 原因 |
|------|------|------|
| `src-tauri/tauri.conf.json` | `plugins.updater.endpoints` 清空、`pubkey` 置空、`createUpdaterArtifacts: false` | 原来指向 Handy 的 GitHub Releases 和 Handy 的签名公钥。即使有代码绕过开关去检查，也没有地址可查，也没有公钥能验过任何更新包。`createUpdaterArtifacts` 关掉后本地构建不需要更新签名私钥 |
| `src-tauri/src/settings.rs` | `update_checks_forced_disabled()` 加上 `crate::spext::updater_disabled()` | 走上游给 Nix 包用的「强制关闭更新」路径：前端不发起检查、托盘里去掉「检查更新」、设置里的开关锁定 |
| `src-tauri/tauri.conf.json` | 删掉 Windows 的 `signCommand` | 那是 Handy 作者的 Azure 代码签名账号，我们的构建跑不了也不该用 |
| `src/components/update-checker/portableInstaller.ts` | 便携版的「去下载页」地址改成本仓库的 Releases | 原来指向 Handy 的 Releases（更新关闭后走不到，防万一） |
| `.github/workflows/` | 删掉 `release.yml`、`build.yml`、`build-test.yml`、`main-build.yml`、`pr-test-build.yml`、`nix-check.yml`；新增 `spext-ci.yml`（M7 又加了只能手动触发的 `spext-release.yml`） | 前几个是打包、签名、公证、发布，需要 Handy 的密钥，推到 main 就会触发失败的构建；`nix-check` 需要 Cachix 密钥。`spext-ci.yml` 在 macOS 和 Windows 上跑类型检查、lint、`cargo check`、`cargo test`，不需要密钥 |
| `.github/FUNDING.yml`、`ISSUE_TEMPLATE/`、`PULL_REQUEST_TEMPLATE.md` | 删除 | 赞助按钮、issue 模板里的链接都指向 Handy 作者和 Handy 的 Discussions；PR 模板是 Handy 的功能冻结说明 |
| `.prettierignore` | 加 `docs/`、`eval/`、`prototypes/` | 上游的 `format:check` 会检查整个仓库，我们的文档和评测结果不按它的格式 |
| `.gitignore`、`README.md`、`CLAUDE.md`、`LICENSE` | 合并时的冲突处理，见 PR #9 | |

上游保留不动的 `test.yml`（Linux 上的 `cargo test`）、`code-quality.yml`（翻译、模型目录、ESLint、Prettier）、`playwright.yml`（前端端到端测试）都不需要密钥，继续跑。

### 还连回 Handy、但保留的

| 位置 | 用途 | 保留理由 |
|------|------|----------|
| `src-tauri/src/catalog/`、`managers/model.rs`：`huggingface.co/handy-computer/*`、`blob.handy.computer` | 模型下载及其镜像 | 模型文件本身，规划里明确保留。M1 加了用户可选的下载镜像（默认仍是官方地址），见上面的表 |
| `src/components/onboarding/LinuxGuide.tsx`、`SecureInputWarning.tsx`：`handy.computer/docs/...` | 遇到 Linux 配置、macOS 安全输入问题时打开的帮助文档 | 内容对 SPEXT 同样适用，我们还没有自己的文档站；M7 官网上线后换 |
| `CONTRIBUTING.md`、`CONTRIBUTING_TRANSLATIONS.md`、`BUILD.md`、`AGENTS.md`、`flake.nix` | 上游的贡献指南、构建说明、Nix 打包 | 上游文件，原样保留减少冲突；`AGENTS.md` 中针对 Handy 仓库的 GitHub 流程不适用（CLAUDE.md 里已说明） |
| 便携版标记文件内容 `Handy Portable Mode`、Linux 安装路径 `/usr/lib/Handy`、`handy_keys` 键盘实现名 | 内部标识 | 不是给用户看的名字，改了反而和上游的安装器、迁移逻辑对不上 |

没有发现统计上报、崩溃上报之类的遥测代码。除了上面几项，应用只会连接用户自己配置的 LLM 服务商。

## 已知的小问题

- **Bundle ID 以 `.app` 结尾**：按工作包要求用了 `ai.spext.app`，Tauri 构建时会警告「以 `.app` 结尾，和 macOS 应用包的扩展名冲突，不推荐」。目前只是警告，构建和启动都正常。Bundle ID 决定应用数据目录和系统权限记录，**正式发布后再改就要做数据迁移、用户要重新授权**，所以要换（比如 `ai.spext.desktop`）最好在首次公开发布前定下来。M7 没有改，列在 [release-checklist.md](release-checklist.md)「需要主人决定」里。
- **可执行文件名还是 `handy`**：`SPEXT.app/Contents/MacOS/handy`，来自 Cargo 包名。Dock、菜单栏、权限弹窗里显示的是 `CFBundleName`（SPEXT），但活动监视器里进程名是 `handy`。可以用 `tauri.conf.json` 的 `mainBinaryName` 改，不用动 crate 名；要连同 Windows 安装器、命令行用法一起验证。M7 按规矩保持不改（Windows 上进程名是 `handy.exe`，安装目录和开始菜单显示 SPEXT），同样列在 release-checklist 里。
- **Windows 上跑 `cargo test`**：transcribe-cpp 在 Windows 上是动态库，`build.rs` 把 DLL 放在 `src-tauri/transcribe-libs/`，测试程序要把这个目录加进 `PATH` 才能启动（`spext-ci.yml` 里已处理）。Windows 构建还要 Vulkan SDK 和 SPIRV-Headers，做法同上游的 `build.yml`（已删，可在上游历史里查）。
