# 个人评测集：录音清单

60 句，主人照着「照读文本」一列读出来录音。用途：选默认模型、改校正提示词、防回归（见 [docs/PLAN.md](../../docs/PLAN.md) 4.5 节）。

怎么录、录完怎么跑，见本文末尾「录音和评测步骤」。

## 读的时候注意

- **照读文本**就是参考答案，按写的念，不要自己改词。英文按平时习惯的读法念（README 念「read me」，PR 念「P R」）。
- **口语类（S 开头）** 要故意带上口头禅和说错重说，照着写的念，「嗯」「呃」要真的发出来，自然一点。「期望终稿」是以后测 LLM 校正用的，现在识别评测只用照读文本。
- 数字按写的读：「2.0.1」念「二点零点一」，「8372104」逐位念。
- 每句录一个文件，前后各留半秒左右安静。用平时用输入法的姿势和麦克风（笔记本内置麦就行），不用找特别安静的房间。
- **关键词**一列是这句里最关心的词，评测时会单独统计命中率（专有词命中率）。

## 清单

<!-- 格式：| 编号 | 类别 | 照读文本 | 关键词（分号隔开） | 期望终稿 |。make_manifest.py 按这个表解析，改的时候别加竖线。 -->

| 编号 | 类别 | 照读文本 | 关键词 | 期望终稿 |
|---|---|---|---|---|
| T01 | 技术词 | 帮我把这个 PR merge 到 main 分支 | PR;merge;main |  |
| T02 | 技术词 | 这个 bug 在 iOS 上能复现，Android 上没问题 | bug;iOS;Android |  |
| T03 | 技术词 | 先跑一下 unit test，看看 CI 有没有过 | unit test;CI |  |
| T04 | 技术词 | 我们用 Tauri 做桌面端，前端是 React 加 TypeScript | Tauri;React;TypeScript |  |
| T05 | 技术词 | 这个 API 的 latency 有点高，大概三百毫秒 | API;latency |  |
| T06 | 技术词 | 把 Docker image 推到 registry 上 | Docker;image;registry |  |
| T07 | 技术词 | 用 transformer 做 encoder，decoder 用 CTC | transformer;encoder;decoder;CTC |  |
| T08 | 技术词 | 这个 feature 下个 sprint 再做 | feature;sprint |  |
| T09 | 技术词 | 记得在 README 里写清楚怎么 build | README;build |  |
| T10 | 技术词 | 这段代码有 memory leak，要用 Instruments 查一下 | memory leak;Instruments |  |
| T11 | 技术词 | 把 config 文件里的 timeout 改成三十秒 | config;timeout |  |
| T12 | 技术词 | 我们的 embedding 存在 Postgres 里面，用 pgvector 做检索 | embedding;Postgres;pgvector |  |
| T13 | 技术词 | 打开 terminal 跑一下 npm install | terminal;npm install |  |
| T14 | 技术词 | 这个 commit 的 diff 太大了，拆成几个小的 | commit;diff |  |
| T15 | 技术词 | 用 WebSocket 做实时推送，断线了要自动 reconnect | WebSocket;reconnect |  |
| N01 | 产品名 | 我用 Claude Code 写代码，用 Cursor 看 diff | Claude Code;Cursor;diff |  |
| N02 | 产品名 | 把这个文档发到 Notion 上，再在 Slack 里说一声 | Notion;Slack |  |
| N03 | 产品名 | 这个模型是在 Hugging Face 上下载的 | Hugging Face |  |
| N04 | 产品名 | 我们的官网部署在 Vercel，域名在 Cloudflare | Vercel;Cloudflare;部署 |  |
| N05 | 产品名 | iPhone 上的 TestFlight 版本今天发出去 | iPhone;TestFlight |  |
| N06 | 产品名 | 用 ChatGPT 翻译一下，再用 DeepSeek 对比一下 | ChatGPT;DeepSeek |  |
| N07 | 产品名 | 这台 MacBook Pro 是 M5 Max 的，内存三十六 G | MacBook Pro;M5 Max |  |
| N08 | 产品名 | 会议改到 Zoom 上开，链接我发在微信群里 | Zoom;微信 |  |
| N09 | 产品名 | GitHub Actions 又挂了，看一下 log | GitHub Actions;log |  |
| N10 | 产品名 | 我在 YouTube 上看到一个讲 Whisper 的视频 | YouTube;Whisper |  |
| N11 | 产品名 | 把截图贴到 Figma 里，让设计改一下 | Figma |  |
| N12 | 产品名 | 用 Ollama 在本地跑 Qwen 的模型 | Ollama;Qwen |  |
| H01 | 同音词 | 这个会话的上下文太长了，要开个新会话 | 会话;上下文 |  |
| H02 | 同音词 | 他周末去上绘画课了 | 绘画 |  |
| H03 | 同音词 | 先把代码部署到测试环境 | 部署 |  |
| H04 | 同音词 | 用户登录以后跳转到首页 | 登录 |  |
| H05 | 同音词 | 这个接口要做权限校验 | 权限;校验 |  |
| H06 | 同音词 | 我们得制定一个发布计划 | 制定 |  |
| H07 | 同音词 | 你指定一下默认的模型 | 指定 |  |
| H08 | 同音词 | 这个问题用户反映了好几次 | 反映 |  |
| H09 | 同音词 | 服务器反应有点慢 | 反应 |  |
| H10 | 同音词 | 把这个进程杀掉再重启 | 进程 |  |
| H11 | 同音词 | 这个函数的返回值是空的 | 函数;返回值 |  |
| H12 | 同音词 | 模型的推理速度还行，但是精度不够 | 推理;精度 |  |
| S01 | 口语 | 嗯那个就是，我想说的是，这个功能呃下周再上线吧 | 上线 | 这个功能下周再上线吧。 |
| S02 | 口语 | 我们明天，不对，后天下午三点开会 | 后天 | 我们后天下午三点开会。 |
| S03 | 口语 | 你帮我看一下那个那个 config 文件，就是放在根目录下面的那个 | config;根目录 | 你帮我看一下根目录下的 config 文件。 |
| S04 | 口语 | 这个价格是一百，啊不是，是两百块一个月 | 两百 | 这个价格是两百块一个月。 |
| S05 | 口语 | 然后呢然后就是说用户点了按钮之后，呃，没有反应 | 按钮;反应 | 用户点了按钮之后没有反应。 |
| S06 | 口语 | 我觉得吧，其实吧，这个方案还可以，就是有点贵 | 方案 | 我觉得这个方案还可以，就是有点贵。 |
| S07 | 口语 | 把那个，什么来着，那个 Redis 的缓存清一下 | Redis;缓存 | 把 Redis 的缓存清一下。 |
| S08 | 口语 | 发给张总，哦不，发给李总确认一下 | 李总 | 发给李总确认一下。 |
| S09 | 口语 | 那个 deadline 是周五，嗯，应该是周五吧，对是周五 | deadline;周五 | deadline 是周五。 |
| S10 | 口语 | 就是说啊，这个 bug 呢，它是偶现的，不是每次都有 | bug;偶现 | 这个 bug 是偶现的，不是每次都有。 |
| S11 | 口语 | 你先 push 上去，等一下，先别 push，我再改一下 | push | 先别 push，我再改一下。 |
| S12 | 口语 | 呃，帮我写一封邮件，嗯，跟客户说一下延期的事情 | 邮件;延期 | 帮我写一封邮件，跟客户说一下延期的事情。 |
| D01 | 数字 | 版本号改成 2.0.1，下周三发布 | 2.0.1 |  |
| D02 | 数字 | 这个月的用户涨了百分之十五 | 百分之十五 |  |
| D03 | 数字 | 订单号是 8372104 | 8372104 |  |
| D04 | 数字 | 会议定在十二月十五号上午十点半 | 十二月十五号;十点半 |  |
| D05 | 数字 | 内存占用从 800 MB 降到了 300 MB | 800 MB;300 MB |  |
| P01 | 纯英文 | Please review my pull request when you have time | pull request |  |
| P02 | 纯中文 | 今天天气不错，我们下午出去走走吧 | 天气 |  |
| P03 | 纯英文 | Let's sync up tomorrow morning about the release plan | sync up;release |  |
| P04 | 纯中文 | 这个周末我想把房间收拾一下 | 收拾 |  |

## 录音和评测步骤

前提：已经按 [eval/README.md](../README.md) 跑过 `setup.sh` 和 `fetch_models.py`。

### 1. 录音

方式一：用脚本逐句录（推荐，Mac 上需要给终端麦克风权限）：

```bash
python eval/personal/record.py            # 从第一句开始
python eval/personal/record.py --from H01 # 从某一句接着录
python eval/personal/record.py --only S04 # 重录某一句
```

脚本会显示要读的句子，按回车开始录、再按回车停止，存成
`~/.cache/spext-eval/data/personal/<设备名>/<编号>.wav`（16kHz 单声道）。设备名默认 `mac`，在别的设备上录用 `--device iphone` 之类区分。

如果 `record.py --list-mics` 在「AVFoundation audio devices」下面什么都没列出来，说明终端没有麦克风权限：系统设置 → 隐私与安全性 → 麦克风，打开你用的终端 App，重开终端再试；不行就用方式二。（这个脚本在准备时只验证到列设备这一步，没真正录过音：准备环境的那个终端会话没有麦克风权限。）

方式二：用任何录音软件（手机语音备忘录、QuickTime 都行）一句一个文件，文件名用编号（`T01.m4a`、`H03.wav`……），放进 `~/.cache/spext-eval/data/personal/<设备名>/`。格式不限，下一步会用 ffmpeg 转成 16kHz 单声道。

**录音不要提交进仓库**（`.gitignore` 已经挡住 wav/m4a）。这是主人的声音，只留在本机。

### 2. 生成 manifest

```bash
python eval/personal/make_manifest.py --device mac
```

它会读本文的表格，和录音文件按编号对上（缺的句子会列出来），转换格式，写出 `~/.cache/spext-eval/data/personal/mac/manifest.jsonl`。

### 3. 跑模型、算分

和公开数据集用的是同一套脚本：

```bash
python eval/run_asr.py --manifest ~/.cache/spext-eval/data/personal/mac/manifest.jsonl --set personal-mac
python eval/score.py   --manifest ~/.cache/spext-eval/data/personal/mac/manifest.jsonl --set personal-mac
```

结果在 `eval/results/personal-mac/summary.md`，比公开集多一列「关键词命中」。逐句结果 `*.tsv` 里有主人读的原文，提交前自己看一眼要不要公开；不想公开就只提交 `summary.md`。
