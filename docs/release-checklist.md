# 发版检查清单

> M7 写成，2026-12-04。发布流水线的设计和实测结果见 [m7.md](m7.md)。标记：【实测】跑过；【读码】读代码和文档；【推断】没验证。

## 一、发一个测试版的步骤

前提：下面「三、需要主人决定或提供的」里至少定了「是否公开发布」；签名不是必需的（没签名会在文件名和发布说明里写明）。

1. **定版本号**，在 main 上开分支：
   ```bash
   scripts/spext/set-version.sh 2.0.0-beta.2     # 改 tauri.conf.json、Cargo.toml/lock、package.json、iOS 的 project.yml
   ```
   在 `CHANGELOG.md` 顶部加 `## [2.0.0-beta.2] - <日期>`（流水线会从这里截发布说明；没有这一节只警告、不失败）。提 PR、CI 全过后合并。
2. **（可选）配签名 Secrets**（仓库 Settings → Secrets and variables → Actions）。哪些 Secret 做什么，见下面「签名和更新需要的 Secrets」。
3. **跑发布构建**（只打包，不发布）：
   ```bash
   gh workflow run spext-release.yml -f version=2.0.0-beta.2
   ```
   或者 Actions → SPEXT Release → Run workflow。macOS 约 30 分钟、Windows 约 40 分钟（llama-server 有缓存时更快，见 m7.md 的实测）。
4. **下载 artifact 检查**：`spext-release-<版本>` 里有安装包、`SHA256SUMS.txt`、`RELEASE_NOTES.md`（以及配了更新签名时的 `latest.json`）。
   - `shasum -a 256 -c SHA256SUMS.txt`
   - macOS：`scripts/spext/check-release-resources.sh app /Volumes/SPEXT/SPEXT.app 2.0.0-beta.2`；签了名的再跑 `spctl -a -vv /Volumes/SPEXT/SPEXT.app`（应显示 `Notarized Developer ID`）。
   - 在干净的机器（或新用户账户）上装一遍，走下面「二、真机验证」里标 P0 的项目。
5. **建 Release 草稿**：同一个版本号再跑一次，加 `-f create_draft_release=true`。会建标签 `v<版本>` 和一个**草稿** Release，附上安装包、校验和、发布说明。草稿不公开，在网页上检查、改发布说明后手动点 Publish。
   - **不要勾 Pre-release**：自动更新用的地址是 `releases/latest/download/latest.json`，GitHub 的 `latest` 不包括预发布。测试版就靠标题和发布说明说明是测试版。（反过来，如果想让测试版不被 `latest` 选中，就要改 `tauri.conf.json` 的更新地址，见 m7.md。）
   - 现在仓库的 `latest` 是 v1.0.5（旧版 Windows 应用）。第一次不带 Pre-release 标记发布 v2 后，Releases 页面的「最新」会变成 v2，`releases/latest/download/<v1 的文件名>` 这样的链接会失效；旧版没有自动更新，不受影响。
   - **2.0.0-beta.1 是例外，标成了 Pre-release**（2026-12-04 公开）：这个版本没有公钥、不会查更新，标不标对更新没有影响；标上以后 `latest` 仍是 v1.0.5，不会碰到官网可能在用的旧版下载链接。第一个带更新公钥的版本起按上一条，不勾 Pre-release。
6. **发布后**：官网的下载链接改到新版本（官网不在本仓库）；关掉这次用到的临时分支。

### 签名和更新需要的 Secrets

| 用途 | Secrets | 从哪来 |
|------|---------|--------|
| macOS 代码签名 | `APPLE_CERTIFICATE`（Developer ID Application 证书导出的 .p12，base64）、`APPLE_CERTIFICATE_PASSWORD` | Apple Developer 账号 → Certificates → Developer ID Application；钥匙串里导出 .p12 后 `base64 -i cert.p12 \| pbcopy` |
| macOS 公证（二选一） | `APPLE_API_KEY_ID`、`APPLE_API_ISSUER`、`APPLE_API_KEY_P8`（.p8 的 base64） | App Store Connect → 用户和访问 → 集成 → App Store Connect API（推荐，不依赖个人 Apple ID） |
| | 或 `APPLE_ID`、`APPLE_APP_PASSWORD`（App 专用密码）、`APPLE_TEAM_ID` | appleid.apple.com 生成 App 专用密码 |
| Windows 签名（二选一） | Azure Artifact Signing：`AZURE_CLIENT_ID`、`AZURE_CLIENT_SECRET`、`AZURE_TENANT_ID`、`AZURE_SIGNING_ENDPOINT`、`AZURE_SIGNING_ACCOUNT`、`AZURE_SIGNING_PROFILE` | Azure 订阅里建 Artifact Signing 账户和证书配置，给一个服务主体「签名者」角色 |
| | 或 `WINDOWS_CERTIFICATE`（.pfx 的 base64）、`WINDOWS_CERTIFICATE_PASSWORD` | 向 CA 买的 OV 代码签名证书（注意：2023 年起新签发的证书私钥必须在硬件里，多数无法导出成 .pfx，这条路基本只适合老证书） |
| 自动更新签名 | `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 见下一节 |

流水线的行为：有证书没公证凭据时**直接失败**（签了不公证的包照样被 Gatekeeper 拦）；更新签名只配了私钥、`tauri.conf.json` 没填公钥（或反过来）时也失败，避免发出验证不了的更新【读码，`spext-release.yml` 的「Build config」步骤】。

### 打开自动更新（主人来做，一次）

现在自动更新是关闭的：`spext::updater::disabled()` 在公钥为空时返回 true，设置里没有更新选项，也不会联网检查。打开的步骤：

1. 在自己的电脑上生成更新签名的密钥对（**不要在 CI 上生成，不要提交私钥**）：
   ```bash
   bunx tauri signer generate -w ~/.tauri/spext-updater.key
   ```
   设一个密码。私钥文件和密码要备份好：**丢了私钥，已安装的版本就再也收不到更新**，只能让用户手动下载新版。
2. 把私钥文件内容和密码分别存进仓库 Secrets `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。
3. 把公钥（`~/.tauri/spext-updater.key.pub` 的内容）填进 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`，提 PR 合并。更新地址已经填好：`https://github.com/aaronpeng2020/spext/releases/latest/download/latest.json`。
4. 之后的发布构建会自动打出 `.app.tar.gz` / `.sig`、NSIS 的 `.sig`，生成 `latest.json` 一起放进 Release。
5. **只有带公钥的版本才能自动更新**。第一个带公钥的版本要用户手动装；之前的版本（包括 2.0.0-beta.1）不会检查更新。
6. 在两台真机上验证一次：装上 N，发布 N+1，确认 N 能提示并装上 N+1（签名验证失败时应拒绝安装）。

## 二、真机验证（发版前）

P0 每次发版前都要过（可能根本用不了或丢数据），P1 第一次公开发布前过一遍，P2 有空再做或等用户反馈。

汇总自 m1～m6 各工作包的「没验证的」「需要主人做的事」和 m7，去过重；每条后面是出处。全部是【推断】待实测——M1～M7 的测试都在自动化测试、CI 虚拟机和 iOS 模拟器里跑，没有启动过安装版应用。

### macOS（Apple 芯片）

**P0**

- 未签名安装包能打开、内置的 llama-server 能跑：干净的 Mac 上装 dmg，按「仍要打开」或 `xattr` 走一遍，再下载 4B 校正模型说一句。（m1 工作包 7）
- 安装版的完整链路：装到 /Applications、授权麦克风和辅助功能，在备忘录里按 ⌥Space 说一句。（m1 工作包 2、3）
- 新装的引导：界面中文、默认中文 + 英语、简体、推荐 Qwen3-ASR 1.7B，下载后「试一试」出字。用新的 macOS 用户走一遍。（m1 工作包 2）
- 本机内置 LLM：下载 4B（中途取消再续传）→「听写并校正」出校正后的文字；空闲后自动卸载；退出或强制退出后不残留 llama-server。（m1 工作包 7）
- **真实钥匙串**：首次存 API Key 时选「始终允许」；装下一个版本后会不会再弹；点「拒绝」时出现「读不到 API Key」提示、Key 不丢、设置文件里没有明文；同步密钥同样。用先后两个版本的安装包。（m5 工作包 2、m7）
- 从 Handy 或旧版本升级：历史不被删（「自动删除历史」变成「从不」）；设置文件里的明文 Key 启动后搬进钥匙串。（m2 工作包 2、m7）
- 录音清理只删到期的、不删加星的。（m2 工作包 2）
- 「粘贴原文」「修正上一句」不删错内容：备忘录、微信里各试「马上按」和「打了别的字再按」。（m1 工作包 4、m2 工作包 2）
- 联想补全拦截键盘的安全：开着联想打字 10 分钟；关总开关、强制退出后键盘立即恢复；系统停掉事件拦截后能自己恢复。（m3 工作包 2）

**P1**

- 模式：新建、快捷键冲突提示、停用删除、按住 / 切换。（m1 工作包 3）
- 校正的保护：没配 LLM 的提示、服务停掉退回原文、超时、说问题或指令时原样输出。（m1 工作包 4）
- 「粘贴原文」「修正上一句」在 VS Code、终端、Safari、微信 / 飞书里的可靠程度。（m1 工作包 4、m2 工作包 2）
- 线上识别：本机起 whisper-server，测试连接、云朵标识、停服务后退回本机。（m1 工作包 6）
- 词库页（加词、改正对、总是替换、导入导出）、历史页（搜索、筛选、编辑、各个版本、恢复、学到的改正对）。（m2）
- 续写模型从应用里下载；开关联想时第二个 llama-server 跟着起停。（m3 工作包 1）
- 联想在备忘录、Safari、Chrome（打开 Chromium 选项后浏览器会不会变慢）、微信 / 飞书、VS Code / 终端（默认不出）、密码框；中文输入法组字时不出；剪贴板还原。（m3 工作包 2）
- 文字翻译 ⌥⇧S：替换、⌘Z 撤销、只读文字只放剪贴板、中途改选区、超长提示、剪贴板还原；语音翻译 ⌥⇧T 和 ⌥⇧Z 换回原文。（m4）
- 同步（单机）：本机起服务端，开始同步、配对、「设备丢了」「停止并清空」。（m5 工作包 2）
- 中国大陆网络下 hf-mirror 下载、`blob.handy.computer` 能不能访问。（m1 工作包 2、7）
- 关于页：第三方许可证能展开、链接能打开。（m7）

**P2**

- 悬浮窗波纹：真实麦克风的灵敏度、深浅色、减少动态效果、不抢焦点。（m1 工作包 5）
- 8 GB 内存 / M1 上校正、联想、翻译的速度。（m1、m3、m4）
- Apple Intelligence、Ollama 当服务商；Dvorak 等键盘布局下模拟 ⌘C / ⌘V。（m1 工作包 4、m4）
- 睡眠唤醒后同步、退出时推送会不会卡。（m5 工作包 2）

### Windows x64（只在 CI 虚拟机上跑过）

**P0**

- 真机安装、SmartScreen、引导、Ctrl+Shift+Space 说话并粘贴。（m1、m3 工作包 3）
- 默认快捷键在微软拼音、搜狗下能触发，Ctrl+Space 仍能切换输入法。（m1 工作包 3）
- 本机 LLM：Vulkan 加速、显存不够退回 CPU、杀毒软件会不会拦本机端口或子进程、退出后 llama-server 结束。（m1 工作包 7）
- API Key、同步密钥存进凭据管理器后重启仍能读回；设置文件里没有明文。（m5 工作包 2、m7）

**P1**

- 联想补全（实验性）：记事本里接受整段 / 一个词、Alt 不激活菜单栏、中文输入法、Chrome / Edge / 微信 / 飞书、管理员窗口跳过、杀毒软件会不会把键盘钩子当成键盘记录器。（m3 工作包 3）
- 文字翻译 Ctrl+Alt+Shift+S、语音翻译，在 Word、浏览器、微信里。（m4）
- 只有核显的电脑被当成「有 GPU」时推荐的模型和实际速度。（m1 工作包 2、7）
- 词库、历史、同步界面点一遍。（m2、m5）

**P2**

- 多显示器、125% / 150% 缩放、深色主题下灰字位置；搜狗 / 微信 / 日韩输入法；远程桌面、Windows 10。（m3 工作包 3）

### iPhone（只在模拟器上跑过，需要开发者账号）

**P0**

- 真机签名、App Group、启用键盘、完全访问、麦克风权限，首页显示「键盘已就绪」。（m6 工作包 2）
- 键盘进程的真实内存上限，校准 64 MB / 24 MB 两个门槛；第二次听写会不会被系统杀。（m6 工作包 1、3，M6 总结）
- 三条录音路径：键盘内录音（iOS 26+）、热会话后台保活、冷启动跳主应用。（m6 工作包 2）
- 主应用和键盘共用 App Group 里的数据库，挂起时会不会因为文件锁被杀（`0xdead10cc`）。（m6 工作包 1）
- 钥匙串共享组：键盘能不能读到主应用存的 Key。（m6 工作包 3、4）

**P1**

- SenseVoice、Qwen3-ASR 的真机速度和发热；模型后台下载、只在 Wi-Fi 下。（m6 工作包 1、3）
- Apple 语音识别的中文效果；「撤销校正」的退格表现；真实 LLM 校正和线上识别。（m6 工作包 2、3）
- 同步：扫码加入、和桌面应用互相同步、后台刷新。（m6 工作包 4）
- 键盘里的语音翻译、文字翻译、联想。（m6 工作包 4）

**P2**

- 实时活动、灵动岛、控制中心按钮；Metal 跑 Qwen3-ASR。（m6 工作包 1、2）

### 同步和服务端

- **P0** 两台真电脑经公网 HTTPS 服务器同步：首次全量上传、合并、删除传到别的设备。（m5 工作包 1、2）
- **P1** Dockerfile 真构建、反向代理真跑；Workers 版真部署（D1 限额、CPU 时间、定时任务）；中国大陆访问 workers.dev。（m5）
- **P2** 长时间、高并发、真实网络延迟下的表现。（m5 工作包 1）

## 三、需要主人决定或提供的

| 事项 | 用途 | 大致花费 | 不做的后果 |
|------|------|----------|------------|
| **是否公开发布、发到哪** | 决定第一个测试版是只给少数人（Release 草稿、私下发链接）还是公开 | 无 | 不定就一直停在 artifact，别人用不到 |
| **Apple Developer Program** | macOS 签名 + 公证（流水线已支持）；iPhone 真机调试、TestFlight、上架都要它（还要建 App ID、App Group、Keychain Sharing 组 `ai.spext.ios.shared`，见 m6） | 99 美元 / 年（个人或公司账号；公司要 D-U-N-S 编号）【推断，以 Apple 官网为准】 | macOS 用户第一次打开要去「隐私与安全性」点「仍要打开」，很多人会以为是病毒；辅助功能权限在每次更新后可能要重新授权（未签名的应用每次构建的签名不同）；iPhone 只能停在模拟器 |
| **Windows 代码签名** | 去掉 SmartScreen「已保护你的电脑」警告，安装包显示发布者 | Azure Artifact Signing 约 9.99 美元 / 月（基础档）；**个人开发者目前只限部分国家 / 地区**，公司要成立满一定年限【推断，以 Microsoft 文档为准】。或 OV 证书约 200～400 美元 / 年，要硬件密钥或云 HSM | 用户要点「更多信息 → 仍要运行」；部分公司电脑和杀毒软件会直接拦；新签名的程序 SmartScreen 信誉也要积累一段时间 |
| **自动更新的密钥对** | 见上一节 | 无 | 用户只能手动下载新版本；越晚开，没有自动更新的旧版本装得越多 |
| **Bundle ID `ai.spext.app`** | macOS 应用数据目录、钥匙串条目、权限记录都按它区分 | 无 | 它以 `.app` 结尾，Tauri 构建时会警告（不影响运行）。**发布后再改要做数据迁移、用户要重新授权**，要改只能在第一次公开发布前（比如 `ai.spext.desktop`）。iOS 的 `ai.spext.ios` 不受影响 |
| **可执行文件名 `handy`** | 活动监视器、任务管理器里的进程名是 `handy` / `handy.exe` | 无 | 只是不好看。可以用 `tauri.conf.json` 的 `mainBinaryName` 改而不动 crate 名，但要连 Windows 安装器、开机启动项、便携版一起验证；同样最好在首次公开发布前定 |
| **模型的许可证**（见 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)） | SenseVoice Small（**iOS 键盘的默认识别模型**）是 FunASR 模型协议 1.1，第 3 条「仅供参考和学习」能否用于发行的软件有歧义；Handy 的模型目录里还有不能商用的 canary-1b（CC-BY-NC）、granite-nc（CC-BY-NC-SA）和有收入门槛的 Moonshine 非英语版 | 无（可能要问 FunASR 团队） | SPEXT 不卖钱、模型由用户自己下载，风险较低【推断】；但如果将来收费或上架 App Store，要么换掉 iOS 默认模型（Qwen3-ASR 0.6B 是 Apache-2.0，但更大），要么在界面里隐藏 NC 模型 |
| **主题色** | 界面现在还是 Handy 的粉色系（图标已换成靛蓝 / 青绿） | 无，或请设计师 | 品牌不统一；换色要能看界面再调 |
| **正式的图标设计** | 现在的图标是 M7 画的几何图形，可以直接替换 `assets/brand/*.svg` 后跑 `scripts/spext/brand.sh` | 请设计师的费用 | 现在的图标能用，但不够精致 |
| **私密漏洞报告** | `SECURITY.md` 让人用 GitHub 的私密漏洞报告；**仓库现在没打开**（Settings → Code security → Private vulnerability reporting） | 无 | 报告人只能先开一个不含细节的 Issue 等你打开 |
| **Intel Mac** | 流水线有 `intel_mac` 开关，默认不打 | 无 | Intel Mac 用户只能从源码构建；打开前要在 Intel 真机上试本机 LLM 的速度 |
| **官网下载链接** | www.spext.ai 指向哪个 Release | 无 | **已做（2026-12-20）**：新官网（仓库 `noptcha-cloud/spext.ai`）主推 2.0.0-beta.1，v1.0.5 只留旧版链接；发新版时改那个仓库的 `src/data/release.ts` |
| **测试设备和测试用的云端 Key** | 真机验证要一台 Windows 电脑、几种 iPhone、一台 8 GB 的 Mac、一台在中国大陆网络下的机器；LLM / 线上识别 / iOS 联想端点的测试 Key | 设备、按量计费的 API | 对应的条目只能停在【推断】 |
| **iOS 上 TestFlight 前的材料** | 隐私政策链接（可以用 privacy.md）、审核说明和给审核员的测试端点；键盘用 openURL 跳主应用的做法有审核风险 | 无 | 上不了 TestFlight |
| **同步服务器** | 用户要自己部署（Docker 或 Cloudflare Workers）；要不要提供一个官方的 | 自建服务器或 Workers 的费用 | 不懂部署的用户用不了同步 |

## 四、合并上游以后

见 [upstream.md](upstream.md)「合并后检查」：跑 `scripts/spext/check-release-resources.sh source`、`scripts/spext/set-version.sh --check <版本>`，确认更新地址和公钥没被上游覆盖、图标没被换回去、新加的 `store.set("settings", ...)` 用了 `settings_for_disk`。
