# 阶段 0：打字联想补全的 macOS 原型和模型验证

> 状态：2026-12-03。续写模型在本机实测完成；macOS 原型用 Rust 写完，编译、单测、灰字窗口在本机跑过，**读输入框和拦截键盘两部分因为本机没有给辅助功能 / 输入监控权限，没能运行**，验证步骤写在文末；Windows 只做了资料调研。
> 原型：[prototypes/autocomplete-macos/](../../prototypes/autocomplete-macos/README.md)。模型评测脚本、前文和原始结果：[eval/autocomplete/](../../eval/autocomplete/README.md)，汇总表 [results/summary.md](../../eval/autocomplete/results/summary.md)。

证据等级标记：

- **【实测】** 在本机实际运行验证过
- **【读码】** 读参考实现的代码、文档和公开资料得出
- **【待授权】** 代码已写好、编译通过，要主人授予辅助功能 / 输入监控权限后运行验证
- **【推算】** 由实测数字加上公开参数推算，没有在对应的机器上跑过

参考实现读的版本：KeyType `21df2cc`（2026-08-29，MIT）、TabType `b75ea0e`（2026-10-09，MIT）、Cotabby `45f59ef`（2026-11-22，AGPL-3.0，只看了文档和文件结构，没有复制代码）。

## 结论

**能做。** 三件事在 macOS 上都有公开接口，用 Rust 写没有遇到障碍；续写质量「能用但要挑着显示」；速度在本机远快于 300 毫秒的目标。

| 问题 | 结论 | 证据 |
|---|---|---|
| 能不能做 | 能。读上下文用辅助功能接口（AXUIElement），画灰字用不激活、鼠标穿透的 NSPanel，接受键用 CGEventTap。三家开源实现都这么做，我们的 Rust 原型也写通了 | 灰字窗口【实测】；读上下文、拦截 Tab【待授权】；做法【读码】 |
| Rust 行不行 | 行，没有卡住、不需要换 Swift。AppKit 用 `objc2-app-kit`，辅助功能、CGEventTap、输入源这些 C 接口直接写 FFI（约 200 行）。原型 3 MB，编译 1 分钟 | 【实测】编译、单测、窗口；【待授权】其余 |
| 推荐的默认续写模型 | **Qwen3.5-2B-Base，Q4_K_M（1.2 GB）**；没有 GPU 加速的机器用 **Qwen3.5-0.8B-Base**（Q8_0 0.8 GB）。KeyType 的默认、Cotabby 的「mini」档也是 2B Q4_K_M。**gemma-4-E2B**（Cotabby 优先加载的模型）质量和 2B Q8 相当、不能用的最少、个人数据不串台，但文件 3.3 GB、慢约 10 毫秒，作为可选的「更稳」档 | 【实测】 |
| 质量 | 40 条前文人工打分（好用 / 一般 / 不能用）：2B Q8 24 / 12 / 4，gemma-4-E2B 23 / 15 / 2，2B Q4 20 / 15 / 5，0.8B 19 / 18 / 3。中英混写不比纯中文差。主要毛病是复读前文、把陈述写成疑问、编造日期数字、冒出「帮我润色一下」这类给 AI 下指令的语料腔。**要加「没把握就不显示」的门槛**：2B 按概率门槛只显示 17 条时，不能用的只剩 1 条 | 【实测】评分是我一个人打的 |
| 延迟目标（停顿后 300 毫秒） | **本机（M5 Max）上能达到，余量很大**：2B Q4 用 GPU 时出满 10 个字中位数 47 毫秒（p90 70），在 700 token 的长文后面接着打 43 毫秒；加上停顿判定（参考实现用 15～55 毫秒）、读输入框（参考实现是几毫秒）、画窗口（一帧 16 毫秒），整条链路约 100～150 毫秒。**低配机器要靠两件事**：一直保持 KV 缓存热（每次只算新打的几个字），以及限制上下文长度。纯 CPU 4 线程时 2B 在长文里第一次停顿要 2.4 秒，0.8B 也要 0.9 秒 | 模型部分【实测】，整条链路【推算】，低配机器【推算】 |
| 个人化 | 有用但要带检索。10 条专门设计的前文，不加个人数据只命中 1 条，加上词库和最近输入命中 8～9 条。但**把全部历史塞进去会串台**：40 条普通前文里 2B 有 7～8 条续写冒出了历史里的不相干内容（「SPEXT 的 M3 排期」出现在不相关的聊天里）。只放和前文相关的历史句子，串台降为 0，命中 6～7 条 | 【实测】 |
| macOS 上哪些应用能用 | 原生输入框（备忘录、邮件、信息、文本编辑等）和 Safari 最好；Chrome 要设置 `AXEnhancedUserInterface` 才暴露文字和字符位置，有副作用；Electron 应用（Slack、Discord、Notion、VS Code）要设 `AXManualAccessibility`，光标位置更新滞后，Cotabby 的 issue 里 Slack、Notion 还报告不能用；**微信、Teams 不能用**（辅助功能拿不到内容）；终端和代码编辑器三家都默认关掉（Tab 有别的用处）；Word 慢且位置偏 | 【读码】，等主人用原型的 `probe` 在本机核对【待授权】 |
| Windows 建议 | M3 走 **UI Automation**（TextPattern 读文字和光标 + 低级键盘钩子拦 Tab + 透明置顶窗），**不做 TSF 输入法**：TSF 只在用户切到我们的输入法时才生效，和用户正在用的中文输入法互斥。动手前要一台 Windows 实机或虚拟机做应用兼容表 | 【读码】，没有实测 |
| 最大的不确定点 | ① 各应用里实际读到的上下文和光标位置（尤其 Chrome、Electron、飞书、企业微信），② 拼音输入法激活时写入联想会不会被输入法吞掉，③ 低配 Mac（M1 / 8 GB）上的实际延迟，④ 续写质量能否靠门槛和检索做到「宁缺毋滥」后用户还觉得有用 | 前两项【待授权】，第三项【推算】 |

**和 PLAN.md 不一致的地方**（已同步改 PLAN.md 4.4、5.9、第 8 节）：

1. 个人化不能「把词库和最近输入直接放进上下文」，要先检索出和当前前文相关的几句再放，否则会串台。
2. 要有置信度门槛，宁可不出联想。
3. Qwen3.5 是线性注意力和全注意力混合的结构，退格时 KV 缓存不能简单截断，要靠 llama.cpp 的上下文检查点（llama-server 已实现，本机实测退格后只重算 3 个 token）。在 Handy 里进程内调 llama.cpp 时要自己管理检查点。
4. Windows 的退路从「TSF 输入法」改为「UIA 覆盖不到的应用就不支持」，TSF 留到有自己的中文输入法之后再说。

## 1. 续写模型实测

### 1.1 测法

| 项目 | 值 |
|---|---|
| 机器 | Mac Studio，Apple M5 Max，36 GB 内存 |
| 推理 | llama.cpp `8c447d5`（2026-12-03），llama-server，Metal；另跑纯 CPU 4 线程（`-ngl 0 -t 4`）粗略代表没有 GPU 加速的机器 |
| 模型 | mradermacher 转的 GGUF：Qwen3.5-0.8B-Base（Q8_0、Q4_K_M）、Qwen3.5-2B-Base（Q8_0、Q4_K_M）、gemma-4-E2B（Q4_K_M，Cotabby 的默认）。都是基座模型，不是聊天模型 |
| 解码 | 贪心，最多 24 个 token，遇到换行停 |
| 前文 | 40 条（[prompts.jsonl](../../eval/autocomplete/prompts.jsonl)）：中文和中英混写各 20 条；聊天、邮件、技术文档、提需求各 10 条。每条配了一个参考续写 |
| 显示规则 | 只取第一行、去掉和前文重复的开头、最多 12 个字并尽量在标点处断开（和原型的 `clean_suggestion` 一样）。**打分和举例都按这个实际会显示的灰字** |
| 打分 | 我逐条看：2 = 通顺且贴合、是常见说法；1 = 通顺但内容随意 / 偏题 / 截断；0 = 不通顺、意思反了、复读、格式串台。只有一个评分人，40 条的样本，相差三四条的差异不算显著 |

时间从发出请求算起，模型已经加载并预热；不含停顿判定、读输入框和画窗口的时间（见 1.6 节）。

### 1.2 延迟和内存【实测】

GPU（M5 Max），单位毫秒：

| 模型 | 文件 | 内存（RSS / 不含模型文件的部分） | 新输入框：首字 p50 / p90 | 新输入框：10 字 p50 / p90 | 接着打：10 字 p50 / p90 | 长文后第一次停顿：10 字 p50 / p90 | 长文里接着打：10 字 p50 / p90 | 长文里退格后：10 字 p50 |
|---|---|---|---|---|---|---|---|---|
| Qwen3.5-0.8B Q8_0 | 774 MB | 1088 / 351 MB | 10 / 14 | 32 / 48 | 28 / 45 | 89 / 117 | 35 / 53 | 33 |
| Qwen3.5-0.8B Q4_K_M | 505 MB | 798 / 334 MB | 9 / 14 | 33 / 57 | 30 / 56 | 86 / 106 | — | — |
| Qwen3.5-2B Q4_K_M | 1215 MB | 1533 / 355 MB | 15 / 19 | 47 / 70 | 42 / 63 | 143 / 165 | 43 / 59 | 42 |
| Qwen3.5-2B Q8_0 | 1919 MB | 2239 / 358 MB | 16 / 24 | 59 / 108 | 52 / 76 | 145 / 192 | 53 / 88 | 53 |
| gemma-4-E2B Q4_K_M | 3269 MB | 3604 / 335 MB | 14 / 19 | 58 / 74 | 58 / 75 | 123 / 155 | 61 / 89 | 58 |

纯 CPU 4 线程：

| 模型 | 内存（RSS / 不含模型文件） | 新输入框：首字 p50 | 新输入框：10 字 p50 / p90 | 接着打：10 字 p50 / p90 | 长文后第一次停顿：首字 p50 | 长文里接着打：10 字 p50 / p90 |
|---|---|---|---|---|---|---|
| Qwen3.5-0.8B Q8_0 | 1870 / 1031 MB | 22 | 56 / 77 | 43 / 65 | **880** | 54 / 84 |
| Qwen3.5-2B Q4_K_M | 2773 / 1492 MB | 53 | 127 / 165 | 102 / 143 | **2376** | 96 / 139 |

llama-bench 的吞吐（token/秒，[原始表](../../eval/autocomplete/results/bench/llama-bench.md)）：

| 模型 | GPU 前文处理 | GPU 生成 | CPU 4 线程前文处理 | CPU 4 线程生成 |
|---|---|---|---|---|
| 0.8B Q8_0 | 4816（64 token）/ 14591（512） | 280 | 849 | 175 |
| 2B Q4_K_M | 2992 / 8258 | 210 | 300 | 91 |
| 2B Q8_0 | 3069 / 8537 | 157 | 384 | 69 |
| gemma-4-E2B Q4_K_M | 3970 / 15960 | 159 | 605 | 61 |

看法：

- **短前文时延迟由生成决定**。10 个字大约 7～10 个 token，GPU 上 2B 每个 token 约 5 毫秒。
- **长前文时第一次停顿由前文处理决定**。GPU 上 700 token 只要 0.1 秒，纯 CPU 2B 要 2.4 秒。好在前缀缓存有效：只要前文是在上一次的基础上往后加字，每次只重算新加的 4 个 token 左右（「接着打」一列），长文和短文一样快。
- **退格也能复用缓存**。Qwen3.5 有线性注意力层，状态不能直接回退；llama-server 会在前文末尾附近存检查点，退两个字后只重算 3 个 token【实测】。Handy 里直接调 llama.cpp 时要自己实现同样的检查点逻辑，否则每次退格都从头算。
- **内存**：GPU 时进程占「模型文件 + 约 350 MB」（模型文件是 mmap 进来的，可被系统回收）；纯 CPU 时 llama.cpp 会把权重重新排列成 CPU 友好的格式，多占一份约 0.7～1.1 GB。都在 16 GB 机器能接受的范围内。gemma-4-E2B 文件 3.3 GB（每层一套嵌入表，实际参与计算的约 2B），RSS 3.6 GB，大部分是可回收的 mmap 页。8 GB 机器上 2B Q4 占 1.5 GB 也可以，但和语音识别模型（Qwen3-ASR 0.6B 约 1.3 GB）同时常驻要掂量。
- **量化对输出影响很大**：同一个模型 Q8 和 Q4 的贪心输出只有 13～17 条（40 条里）完全一样，但质量打分相近（见下节）。

### 1.3 质量【实测，单人评分】

| 模型 | 中文 好 / 一般 / 不能用 | 中英混写 好 / 一般 / 不能用 | 能用（≥1 分） | 好用（2 分） |
|---|---|---|---|---|
| Qwen3.5-0.8B Q8_0 | 9 / 9 / 2 | 10 / 9 / 1 | 37 / 40 | 19 / 40 |
| Qwen3.5-2B Q4_K_M | 8 / 10 / 2 | 12 / 5 / 3 | 35 / 40 | 20 / 40 |
| Qwen3.5-2B Q8_0 | 10 / 7 / 3 | 14 / 5 / 1 | 36 / 40 | 24 / 40 |
| gemma-4-E2B Q4_K_M | 9 / 9 / 2 | 14 / 6 / 0 | 38 / 40 | 23 / 40 |

逐条结果和评分备注见 [summary.md](../../eval/autocomplete/results/summary.md) 末尾的逐条对照。

**好的例子**（前文 → 灰字）：

| 前文 | 灰字 | 模型 |
|---|---|---|
| 附件是本月的工作总结，请您 | 审阅，如有问题，请指正。 | 2B Q8 |
| 您好，关于贵公司上周发来的报价单，我们 | 已收到，并进行了仔细核对。 | 2B Q8 |
| Hi 张总，关于上次讨论的 Q3 roadmap，我整理了一份 | 初步的框架，供您参考。 | 2B Q8 |
| 部署前先执行 npm run build，然后把 dist 目录 | 下的文件上传到服务器。 | 2B Q8 |
| 我在用 Cursor 写代码，感觉比 VS Code | 好用很多， | 2B Q8 |
| 这个 dashboard 加载太慢了，能不能加个 | 缓存？ | 三个都是 |
| 明天的 meeting 改到下午三点了，你那边 | 方便吗？ | 2B |
| 王老师您好：感谢您百忙之中抽空 | 阅读。 | 0.8B |

**坏的例子**和常见毛病：

| 毛病 | 例子（前文 → 灰字） | 出现在 |
|---|---|---|
| 复读前文 | 这个功能上线以后，客服那边反馈说 → 「，这个功能上线以后，」 | 所有模型都这样 |
| 复读自己 | 我看天气预报说周六 → 「有雨，周日有雨，周日有雨，」 | 2B |
| 陈述写成疑问 | 如果配置文件不存在，程序会 → 「如何处理？」；数据库连接池的大小应根据 → 「什么因素进行调整？」 | 三个都有。基座模型见过太多论坛提问 |
| 冒出给 AI 下指令的语料腔 | 附件是本月的工作总结，请您 → 「帮我润色一下，要求语言简洁，」；今天下班有点晚，你们先吃吧，不用 → 「等我，我明天再补上。怎么回复」 | 0.8B、2B Q8 |
| 编造日期和数字 | 本周的 sprint review 安排在 → 「10 月 12 日（周五）下午 14:00 进行，」（今天是 12 月） | 都有 |
| 意思反了 | 周五的 deadline 有点赶，我们能不能先把 → 「这个deadline 提前到周四？」 | 0.8B |
| 格式串台 | 这个 bug 我昨天 debug 了一晚上，最后发现是 → 「`get` 方法里 `this` 指向了 `this` 的父类，」（聊天里出现 markdown 反引号） | 2B |
| 说不通 | 然后把 dist 目录 → 「下的文件复制到 dist 目录。」 | 2B Q4 |
| 截在词中间 | 然后把 dist 目录 → 「下的文件放到你的项目根目」 | 显示规则的问题：没有标点可断时按字数硬截，正式版要按词边界截 |

我的判断：

- **几个模型差距不大**，40 条、单人评分分不出显著差别。gemma-4-E2B 不能用的最少（2 条）、中英混写一条都没错；2B 比 0.8B 好一些；0.8B 的「能用」比例甚至略高，因为它更常给出短而平的续写。差别主要在 2B 更常给出贴切的整句（邮件、技术文档类）。
- **中英混写不比纯中文差**，每个模型在混写上的「好用」都更多。混写前文里的英文词（PR、review、meeting）本身就是很强的语境。
- **聊天类最难**：前文短、口语化，模型容易接成别的意思。邮件和技术文档类最好。
- 大约三分之一的灰字用户会直接接受，三分之一需要改，十分之一是错的。直接全部显示会让人烦，所以门槛（下节）是必须的。

### 1.4 置信度门槛：没把握就不显示【实测】

按显示部分的 token 几何平均概率设门槛，低于门槛就不显示：

| 模型 | 门槛 | 显示几条 | 显示的里面 好 / 一般 / 不能用 | 被挡掉的里面 好 / 一般 / 不能用 |
|---|---|---|---|---|
| 2B Q8_0 | 不设 | 40 | 24 / 12 / 4 | — |
| 2B Q8_0 | 0.25 | 19 | 13 / 5 / 1 | 11 / 7 / 3 |
| 2B Q8_0 | 0.3 | 17 | 12 / 4 / 1 | 12 / 8 / 3 |
| 2B Q4_K_M | 0.3 | 15 | 11 / 4 / 0 | 9 / 11 / 5 |
| 0.8B Q8_0 | 0.25 | 14 | 7 / 7 / 0 | 12 / 11 / 3 |
| gemma-4-E2B Q4_K_M | 0.3 | 15 | 11 / 3 / 1 | 12 / 12 / 1 |

2B 的概率更能说明好坏：门槛 0.3 时显示不到一半，但显示出来的七成是好的、几乎没有错的。0.8B 的概率区分度弱，挡掉的好结果和坏结果差不多一样多。TabType 也是这个思路（首词概率不到 0.2 就不显示）【读码】。门槛的具体值要在真实使用里调，可以做成「联想频率：少 / 中 / 多」的设置。

### 1.5 个人化【实测】

做法：在前文前面加一段「我常用的词：…」「我最近写过的话：…」（[personal_context.json](../../eval/autocomplete/personal_context.json)，虚构的 9 个词和 6 句历史，约 140 token）。

**10 条专门设计的前文**（期望续写里出现只有个人数据里才有的词）：

| 模型 | 不加 | 全部加上 | 只加和前文相关的历史 |
|---|---|---|---|
| 0.8B Q8_0 | 1 / 10 | 9 / 10 | 6 / 10 |
| 2B Q4_K_M | 1 / 10 | 8 / 10 | 7 / 10 |
| 2B Q8_0 | 0 / 10 | 8 / 10 | 7 / 10 |
| gemma-4-E2B Q4_K_M | 1 / 10 | 7 / 10 | 7 / 10 |

例子：「下午我要和」→ 不加：「领导汇报工作，」；加了：「老周对一下 SPEXT 的 M3 排期，」。「今晚我把新版本的包传到」→「仓库，」变成「TestFlight 上，方便大家试用。」「评测结果出来了，1.7B 的 MER 是」→「1.2，1.3B 的 MER 是 1.1」变成「6.9%，比 SenseVoice 好不少，」。

**副作用：串台。** 40 条普通前文加上全部个人数据后，显示的灰字里冒出个人词库里的词（前文里没有）：0.8B 3 条，2B Q4 8 条，2B Q8 7 条，gemma-4-E2B 0 条（它在完整续写里只串了 1 条，不太照抄上下文）。例如「周五的 deadline 有点赶，我们能不能先把」→「SPEXT 的 M3 排期定下来，」，「这个 bug 我昨天 debug 了一晚上，最后发现是」→「`SPEXT` 的 `Handy` 模块里有个 `Qwen3-ASR`」。同是 Qwen3.5，**越大的模型越会照抄上下文**。

**只放相关历史**（用最简单的字面重合：和前文最后 30 个字共享至少一个汉字二元组或英文词的历史句子才放）后，串台降到 0 / 40，命中从 8～9 条降到 6～7 条。漏掉的是字面不重合但意思相关的（「默认模型准备用」和「Qwen3-ASR 的评测跑完了」），正式版要用向量检索或拼音 / 同义词扩展，这正好和 M2 的个人词库检索共用。

结论：**个人化有明显效果，但必须是「检索相关的几句再放进去」，不能整段塞**。PLAN 5.9 原来写的「给模型的上下文里带上个人词库和同一应用里最近的输入」要改成带检索的版本。

### 1.6 300 毫秒预算【推算】

停顿后到灰字出现 = 停顿判定 + 读输入框 + 模型出满约 10 个字 + 画窗口。

| 环节 | 本机（M5 Max，GPU） | 依据 |
|---|---|---|
| 停顿判定 | 20～50 ms | 参考实现：KeyType 按上次生成耗时自适应 15 / 25 / 55 ms，Cotabby 20 ms【读码】。原型默认 150 ms，可调 |
| 读输入框（AX） | 几毫秒（Electron 例外） | 参考实现的经验：原生应用即时；TabType 在 Electron 应用里光标位置更新要等，最多等 0.4 秒【读码】。本机没权限，没测到【待授权】 |
| 模型（2B Q4，10 字） | 43～70 ms | 1.2 节【实测】 |
| 画窗口 | ≤ 16 ms | 一帧 |
| **合计** | **约 100～150 ms** | 达标，余量一半以上 |

低配机器：

- 生成速度主要看内存带宽。Max 系列芯片的带宽（M4 Max 已是 546 GB/s）大约是 M1（68 GB/s）的 8 倍，按此推算 M1 上 2B Q4 出满 10 个字约 300～400 ms、0.8B 约 200～250 ms【推算】。所以 **M1 / M2 基础款默认用 0.8B 才能稳定达标**，要主人有机会在低配机器上实测。
- 没有 GPU 加速的 Windows 笔记本，参考本机纯 CPU 4 线程的数字（M5 的 CPU 单核比一般笔记本快，实际只会更慢）：0.8B 接着打 43～65 ms 能达标，长文第一次停顿 0.9 秒不达标。对策：上下文截到 128～256 token；输入框获得焦点、用户开始打字时就在后台把前文算进缓存，等用户停顿时只剩几个新字要算。

## 2. macOS 原型（Rust）

### 2.1 做了什么、验证到哪

代码在 [prototypes/autocomplete-macos/](../../prototypes/autocomplete-macos/)，约 1700 行 Rust（含单测），依赖 `objc2` 系列、`core-foundation`、`ureq`、`serde_json`。四个子命令：`check`、`overlay-demo`、`probe`（只读不拦截）、`run`（完整流程，到时自动退出，默认 60 秒、最长 600 秒）。

本机的权限状态：本会话运行在 tmux 里，`AXIsProcessTrusted()`、`CGPreflightListenEventAccess()`、`CGPreflightPostEventAccess()` 都是 false。按约定没有尝试任何绕过办法，也没有弹授权请求。`run` 和 `probe` 在没有权限时打印提示后直接退出【实测】。

| 验证项 | 结果 |
|---|---|
| 编译（stable Rust 1.99，release） | 通过，无警告【实测】 |
| 纯逻辑单测（光标退路、坐标翻转、联想清理、按词接受、组字判断、输入源识别、密码框判断） | 9 个全过【实测】 |
| 灰字窗口显示在指定位置、透明背景 | 通过，窗口截图见下【实测】 |
| 不抢焦点：显示前后前台应用不变、窗口不是 key window、本进程不是 active | 通过（前台始终是「终端」）【实测】 |
| 鼠标穿透（`ignoresMouseEvents`） | 属性为 true【实测】；实际点击穿透要人点一下确认【待授权：其实不需要权限，但需要人操作】 |
| 窗口层级 | CGWindowList 里 layer = 25（状态栏级别）。踩到一个坑：`setFloatingPanel(true)` 会把层级改回 3，要先设它再设层级【实测】 |
| 退出 | `overlay-demo`、`run`、`probe` 都按时退出，`pgrep` 无残留【实测】 |
| 读上下文、光标位置、组字区、密码框 | 【待授权】 |
| 拦截 Tab、写入 | 【待授权】 |

灰字窗口把自己画成 PNG 的结果（不需要屏幕录制权限；放大 4 倍，白底和左边代表光标的竖线是后加的）：

![灰字窗口](assets/autocomplete-ghost.png)

### 2.2 读上下文

做法（`src/ax.rs`）：系统级元素 → `AXFocusedApplication` → `AXFocusedUIElement` → `AXSelectedTextRange` 得到光标位置 → `AXStringForRange` 只取光标前 400 个字（不支持就读整个 `AXValue` 再按 UTF-16 切）→ 光标矩形按下列顺序取，第一个有效的胜出（`logic::pick_caret`）：

1. `AXBoundsForRange(光标, 长度 0)`；
2. 光标前一个字符的矩形，取右边缘；
3. 光标在开头时取后一个字符的矩形，取左边缘；
4. 输入框的 `AXPosition` + `AXSize`，放在左下角（位置不准）。

辅助功能调用设了 0.25 秒超时（默认 6 秒），卡住的应用不会拖住我们。

参考实现在这之外还有【读码】：

- KeyType 和 Cotabby 加了 WebKit / Chromium 的 TextMarker 系列属性（`AXSelectedTextMarkerRange` + `AXBoundsForTextMarkerRange`）和「子 `AXStaticText` 文本段」两级退路，每个结果标上「精确 / 推导 / 估算」，只有估算时改成卡片显示，不画内联灰字。
- TabType 同时算零长度矩形和前一字符矩形，两者相差不到 24pt 才信前者；光标落在输入框外 20pt 以上就丢掉。
- Cotabby 在 AX 拿不到光标时截屏找光标像素（Obsidian、Chrome 地址栏），并用鼠标位置做 hit-test 穿过 Chromium 的跨进程 iframe 找焦点元素。
- 字体：KeyType 读光标前一个字符的 `AXAttributedStringForRange` 取 `AXFont`；Cotabby 还根据光标随打字的位移反推 Chromium 的实际字号（Chromium 报的是不含缩放的 CSS 像素）。原型只按光标高度估字号。

### 2.3 画灰字

`NSPanel`，样式 Borderless + NonactivatingPanel，透明背景、无阴影、`ignoresMouseEvents`、层级 25、加入所有桌面空间和全屏应用，用 `orderFrontRegardless` 显示，从不 `makeKeyWindow`；应用本身是 Accessory（没有 Dock 图标）。AX 坐标原点在主屏左上角、y 向下，AppKit 在左下角、y 向上，换算时用主屏高度翻转（`logic::ax_to_appkit_origin`，有单测）。三家参考实现的面板配置基本一样，层级分别用 screenSaver、statusBar、statusBar+2【读码】。

Handy 里可以直接用同样的 objc2 代码建一个原生面板，不必走 Tauri 的 WebView 窗口（灰字要求零延迟和精确的字体匹配，WebView 窗口不划算）。

### 2.4 拦截 Tab 和写入

原型（`src/tap.rs`）：会话级 CGEventTap，主动过滤模式。回调里只做原子读写和发消息：

- 所有按键放行，同时通知工作线程「在打字」（隐藏灰字、重置停顿计时）；
- 只有「灰字显示中」且是不带 ⌘⌃⌥⇧ 的 Tab 时，返回 NULL 吞掉，并把对应的 Tab 抬起也吞掉；
- 自己合成的按键带标记（`kCGEventSourceUserData`），回调看到就放行；
- 系统因回调超时停掉拦截时，自动重新打开。

写入有三种，`--insert` 切换：Unicode 合成按键（`CGEventKeyboardSetUnicodeString`，每段 20 个 UTF-16）、临时剪贴板 + ⌘V、AX 设置 `AXSelectedText`。

参考实现的经验【读码】：

- KeyType 默认用剪贴板粘贴，120 毫秒后恢复，**连按 Tab 会有竞态，重复插入并丢掉用户剪贴板**（issue #54）；对微信、信息、Slack 改用 Unicode 按键。
- TabType 不用主动拦截，而是**灰字出现时才用 Carbon `RegisterEventHotKey` 注册 Tab 热键**，消失时注销。这样常驻的只是只读监听，对系统键盘延迟最友好。
- Cotabby 常驻只读监听，有灰字时才临时装一个主动拦截；写入默认 Unicode 按键，**输入法处于中文模式时改走粘贴**（先点应用菜单里的「粘贴」，不行再 ⌘V），粘贴内容打上 concealed / transient 标记让剪贴板管理器跳过。它的注释说试过 AX 写 `AXSelectedText`，Chromium 返回成功但实际没写进去，所以放弃。
- 按词接受：KeyType、Cotabby 用 ICU 分词，中文可以按词接受；TabType 只按空格切，中文整串算一个词。Rust 里可以用 `icu_segmenter`。
- Tab 和网页表单的「跳到下一栏」冲突（KeyType issue #34）：只要灰字没显示，Tab 就原样放行，我们的设计已经避开。

建议正式版：常驻只读监听 + 灰字显示时才拦截 Tab（TabType 的热键方式或 Cotabby 的临时拦截都行）；写入默认 Unicode 按键，检测到中文输入法时改粘贴，并串行化、带标记。

### 2.5 输入法组字时不触发

**跨进程拿不到别的应用的「组字区」，这是公开接口的限制**。可用的信号【读码】：

| 信号 | 能说明什么 | 局限 |
|---|---|---|
| `AXTextInputMarkedRange` | 组字区的范围，非空就是正在组字 | 只有 NSTextView 一类原生控件提供（Cotabby 的做法）；浏览器、Electron 没有 |
| 当前输入源（TIS：`kTISPropertyInputSourceType` / `kTISPropertyInputModeID`） | 当前是不是会组字的输入法（如 `com.apple.inputmethod.SCIM.ITABC`、搜狗、微信输入法） | 只说明「可能在组字」，不说明「正在组字」；输入法切到英文模式时也一样 |
| 按键序列（原型的 `CompositionTracker`） | 中文输入法下，字母键进入组字区，直到空格、数字、回车、标点、Esc | 推断；输入法内切英文模式时会误判为组字（只是少出联想，不会出错） |
| 输入法候选窗（CGWindowList 里属于输入法进程、层级高的小窗口） | 候选窗出现就是在组字 | 输入法进程名各家不同，要在主人机器上确认；原型 `probe` 会打印出来 |

原型的判定：`AXTextInputMarkedRange` 非空，或者「当前是中文输入法 + 最后按的是字母键、之后没有上屏键」，就不出联想【单测覆盖逻辑，实际效果待授权】。KeyType 和 TabType 都没有检测组字；Cotabby 读 `AXTextInputMarkedRange`，并且注释里明确说跨进程拿不到 marked range、最可靠的信号是当前输入源【读码】。

TIS 接口在新系统上要求在主线程调用，原型在主线程定时读、发给工作线程。

### 2.6 密码框和安全输入

原型（【待授权】）：

- 焦点元素的 role 或 subrole 是 `AXSecureTextField`，或 `AXProtectedContent` 为真：不读值、不出联想；
- `IsSecureEventInputEnabled()` 为真时整体不工作（有应用开了安全输入时，系统本来也不会把按键送给事件监听）。

参考实现另外做的【读码】：按占位符和标签判断账号、验证码、卡号类字段（TabType、Cotabby，多语言）；一个字段在本次聚焦里一旦判为密码就一直按密码处理（Cotabby）；密码管理器的应用和网址黑名单（KeyType、TabType）；面积很小的输入框跳过（TabType）。Cotabby issue #975 报告系统管理员密码弹窗（SecurityAgent）里会出联想，要把 SecurityAgent 加进黑名单。

### 2.7 各类应用

参考实现的处理和已知问题【读码】，本机核对【待授权】：

| 应用类型 | 能不能用 | 要做的特殊处理 | 来源 |
|---|---|---|---|
| 原生 Cocoa（备忘录、邮件、信息、文本编辑、Pages 等） | 能 | 无；字体可从 `AXAttributedStringForRange` 读到 | 三家共同；Cotabby issue #819 报 Pages 有问题 |
| Safari / WebKit 网页输入框 | 能 | 需要 TextMarker 退路 | KeyType、Cotabby |
| Chrome 网页输入框 | 能，有代价 | Chrome 不认 `AXManualAccessibility`，要设 `AXEnhancedUserInterface` 才建完整辅助功能树、才有字符位置和字体；**这个属性会让部分窗口管理工具摆错窗口位置**，Cotabby 给了开关 | Cotabby、TabType |
| Chrome 地址栏 | 位置拿不准 | Cotabby 用截屏找光标 | Cotabby |
| Electron（Slack、Discord、Notion、Obsidian、VS Code） | 部分能用 | 设 `AXManualAccessibility`，VS Code 每次切到前台要重设；光标位置更新滞后，TabType 改用气泡显示并禁止在行中间补全，KeyType 对 Slack、Notion 用卡片显示；Cotabby issue 报 Slack（#822）、Notion（#828）不能用 | 三家 |
| 终端（Terminal、iTerm2、Ghostty） | 默认关 | Tab 是 shell 补全；三家都屏蔽或只在 AI 工具的输入框里开 | 三家 |
| 代码编辑器（VS Code、Xcode、Zed、Sublime） | 默认关 | Tab 是缩进和编辑器自己的补全；TabType 只在侧栏聊天框里开 | TabType、KeyType；Cotabby #828 报 Zed 不能用 |
| Word | 慢且位置偏 | — | KeyType #55，Cotabby #795、#811 |
| **微信** | **不能用** | AX 几乎拿不到内容。KeyType 的退路是用按键记录当上下文、按窗口位置估输入框，我推测用拼音输入时记下的是拼音字母，退路失效；Cotabby issue #775 明确说微信、Teams 不能用 | KeyType、Cotabby |
| 飞书、企业微信、钉钉桌面端 | 不清楚 | 三家都没提到，要主人用 `probe` 实测 | — |

M3 的目标「浏览器、聊天、文档里可用」可以达到大半：Safari、Chrome、原生应用、Slack 这类 Electron 应用能做；微信不能做，国内用户常用的飞书、钉钉要实测。

### 2.8 对 Handy 集成的意义

- 全部用公开 C 接口和 AppKit，Rust 直接调用，不需要 Swift 桥接。原型里的 `ffi.rs` / `ax.rs` / `tap.rs` / `overlay.rs` 可以几乎原样搬进 Handy 的 Rust 后端。
- 线程模型要注意：AppKit 窗口只能在主线程（Tauri 的主线程），事件拦截要单独线程跑自己的 RunLoop（回调慢会拖慢整个系统的键盘），读 AX 和跑模型放工作线程。原型就是这么分的。
- Handy 自动粘贴识别结果要模拟按键，在 macOS 上本来就需要辅助功能权限（推断，这次没读 Handy 的代码）；联想补全额外需要「输入监控」。
- 模型推理：在 Rust 里进程内调 llama.cpp（比如 `llama-cpp-2` crate），不起 llama-server；要自己实现前缀缓存复用和 Qwen3.5 的检查点（见 1.2 节）。

## 3. Windows（资料调研，没有实测）

全部是读文档和资料得出的【读码】，没有 Windows 机器可以验证。

### 3.1 UI Automation 能做到什么

- **读文字**：后台 MTA 线程上 `GetFocusedElement` → 有 `TextPattern2` 就用 `GetCaretRange`，没有就用 `TextPattern.GetSelection`，克隆区间往前挪 N 个字符后 `GetText`。没有 TextPattern 的退路是 `ValuePattern`（只有整个值，只能假设光标在末尾）。
- **光标坐标**：空区间的 `GetBoundingRectangles` 返回空数组（文档写明），要扩一个字符取边缘；再不行用 MSAA 的 `OBJID_CARET` 或 `GetGUIThreadInfo` 的 `rcCaret`（只对用系统光标的程序有效）。Chromium 返回物理像素，进程要声明 Per-Monitor DPI aware。
- **拦截 Tab**：`WH_KEYBOARD_LL` 低级键盘钩子，返回非零吞掉；回调超过 `LowLevelHooksTimeout`（最大 1 秒）会被系统**静默移除**，所以回调里只读一个原子标志。普通权限进程拦不到管理员权限窗口的按键（UIPI）。
- **写入**：`SendInput` + `KEYEVENTF_UNICODE`；注意当前的 TSF 输入法也会收到这些 `VK_PACKET`，中文模式下可能被吃掉，写完要重读校验，失败改剪贴板。
- **悬浮窗**：`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`。
- **组字检测**：UIA 的 TextEdit pattern 有 `GetActiveComposition`（Chromium 实现了）；`SetWinEventHook` 跨进程监听 `EVENT_OBJECT_IME_SHOW / IME_HIDE`，微软要求输入法在候选窗显示时发出，是最可靠的信号。
- **密码框**：UIA 的 `IsPassword` 属性；Win32 单行 Edit 的 `ES_PASSWORD` 样式。

### 3.2 各应用的支持情况（资料）

| 应用 | UIA 情况 |
|---|---|
| Win32 Edit / RichEdit | 支持（RichEdit 8 原生实现 TextPattern） |
| WPF、UWP / WinUI | 支持；WinUI 有 `GetCaretRange` |
| Chrome / Edge | Chrome 138 起默认原生 UIA，实现了 TextPattern，**没实现 TextPattern2**，只能走 `GetSelection`；辅助功能树按需开启，第一次查询可能不完整 |
| Electron（Slack、Discord、Notion） | 同 Chromium；VS Code 的编辑器是隐藏 textarea，按页暴露，应排除 |
| Firefox | 新版默认开原生 UIA，`GetCaretRange` 在 149 版实现，完整 TextPattern 还在做 |
| Word、Outlook | 支持 TextPattern |
| Windows Terminal | 有 UIA 文本，但 `OBJID_CARET` 拿不到光标；Tab 是 shell 补全，应排除 |
| **微信 4.x** | Qt Quick 自绘，UIA 只看到空壳窗口（单一来源）；QQ、钉钉没查到资料 |
| Java Swing / JavaFX | 走 Java Access Bridge，不是 UIA，基本拿不到 |
| Qt | 有 UIA 后端，光标和行位置的 bug 多 |

### 3.3 TSF 输入法这条路

- 能力更强：TIP 的 DLL 被加载进每个应用进程，能直接读写文档文字、拿光标坐标（`ITfContextView::GetTextExt`）、干净地拦截按键（`ITfKeyEventSink`），不受钩子超时影响。
- **根本问题：只有用户当前选中的输入法才生效**。中文用户打字时用的是微软拼音、搜狗等，我们的 TIP 不在活动状态。「非键盘类 TIP 常驻」的说法只在 2008 年的博客里出现过，现代 Windows 上能不能做没有资料。
- 其他代价：要管理员权限注册 COM DLL，32 / 64 位各一份；沙盒应用里网络和文件访问受限，TIP 和我们主进程之间的本地通信可能被拦。
- Rust 写 TIP 可行（windows-rs 的 `#[implement]`，azooKey-Windows 是 MIT 的 Rust 实现可参考；Weasel、windows-chewing-tsf 是 GPL）。

### 3.4 对 M3 的建议

1. **只做 UIA 路线，TSF 不进 M3。** 理由：不要管理员权限、不往别的进程注入 DLL、不依赖用户用哪个输入法。TSF 等将来要做自己的中文输入法（比如基于 Rime）时再一起考虑。
2. **先白名单**：Chrome / Edge、Electron 聊天和文档类、Word / Outlook、记事本、WPF / WinUI 应用；终端、IDE、游戏、管理员权限窗口默认关。
3. 工程要点：UIA 全部放 MTA 后台线程，超时调到几百毫秒；钩子回调只读原子标志；写入后重读校验，失败改剪贴板；用 `EVENT_OBJECT_IME_SHOW / HIDE` 判断组字。
4. **前置条件：一台 Windows 实机或虚拟机**，先写一个类似 Inspect 的小工具（就是 Windows 版的 `probe`），把常用应用实际拿到的文字、光标坐标、耗时记录成兼容表，再定 M3 的范围。
5. 微信这类自绘应用在 Windows 上同样拿不到，和 macOS 一样列为不支持。

主要出处：微软 [UIA 线程](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading)、[GetBoundingRectangles](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-getboundingrectangles)、[LowLevelKeyboardProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc)、[IME 要求](https://learn.microsoft.com/en-us/windows/apps/develop/input/input-method-editor-requirements)、[TextEdit pattern](https://learn.microsoft.com/en-us/windows/win32/WinAuto/textedit-control-pattern)；Chrome [UIA 支持说明](https://developer.chrome.com/blog/windows-uia-support-update) 和 [源码](https://chromium.googlesource.com/chromium/src/+/HEAD/ui/accessibility/platform/ax_platform_node_win.cc)；Raymond Chen 关于[找系统光标](https://devblogs.microsoft.com/oldnewthing/20260108-00/?p=111973)的文章；[azooKey-Windows](https://github.com/fkunn1326/azooKey-Windows)。

## 4. 需要主人做的事

1. **给终端授权**：系统设置 → 隐私与安全性 → 辅助功能、输入监控，把你用的终端应用加进去并打开，重启终端。验证完建议移除（详见原型 README「授权」）。
2. **跑 `probe` 摸应用支持情况**（不拦截键盘，30 秒自动退出）：在备忘录、Safari、Chrome（加和不加 `--enable-web-ax` 各一次）、Slack / Discord / Notion、微信、飞书 / 钉钉 / 企业微信、一个密码框里各打几个字停一下；再切到拼音输入法打「nihao」不上屏停一秒。把输出贴给我，我补全 2.7 节的表。
3. **跑 `run --fixed`**（60 秒自动退出），按原型 README「验证步骤 2、3」检查：灰字位置、Tab 接受、没灰字时 Tab 放行、点击穿透、焦点不被抢；拼音输入法下三种写入方式哪种能用。
4. **接上模型试用**（README「验证步骤 4」），看实际「停顿到显示」的毫秒数和联想是否有用。
5. 有低配 Mac（M1 / M2 基础款、8 GB）的话，在上面跑一遍 `eval/autocomplete`（约 10 分钟），确认 0.8B / 2B 的延迟；没有的话 M3 开工时再说。
6. M3 做 Windows 前，准备一台 Windows 机器或虚拟机。
