# 阶段 0：本地识别模型中英混说评测

> 状态：2026-12-03 实测完成（公开数据集部分）。个人录音部分等主人录音后补跑，见文末「需要主人做的事」。
> 脚本和复现方法：[eval/README.md](../../eval/README.md)。原始结果：[eval/results/](../../eval/results/)。

## 结论

| 用途 | 推荐 | 理由 |
|---|---|---|
| **精度优先** | **Qwen3-ASR 1.7B**（`-l zh`） | 中英混说最准：MER 6.9%，比第二名低 2.2 个百分点（配对 bootstrap 显著），英文词召回 87%；Mac GPU 上单条 116 毫秒，含权重约 2.6 GB 内存，模型文件 2.2 GB。建议作为 Apple Silicon 和有独显机器的默认 |
| **速度优先** | **Qwen3-ASR 0.6B**（`-l zh`） | MER 9.1%，仍是第二档；单条 69 毫秒，纯 CPU 4 线程也只要 283 毫秒，含权重约 1.3 GB，模型 850 MB。建议作为没有 GPU 加速的机器的默认，以及首次安装时的默认下载（小、快） |
| 极低配 / iPhone 兜底 | SenseVoice Small | 最快（21 毫秒，纯 CPU 73 毫秒）、最小（含权重约 460 MB），但英文词召回只有 58%，混说 MER 12.4%。只在上面两个跑不动时用（iPhone 端还要单独测） |
| 不推荐 | Whisper large-v3-turbo | 混说最差（MER 15.5%），会把中文句子整句翻成英文、输出繁体；纯 CPU 每条要 4 秒 |

Fun-ASR Nano（MER 10.4%）和 Qwen3-ASR 0.6B 差异不显著，体积速度也接近，但英文常被拆成发音近似的词（hardware → how work），有一条整句截断，热词表的收益和抗干扰都不如 Qwen3-ASR，只作备选。

两个 Qwen3-ASR 都支持热词表（个人词库），1.7B 在词表和内容无关时最不容易被带偏，和 PLAN 里「个人词库 + 校正」的路线最配。

**对 PLAN.md 4.1 节的修正**：规划里设想 SenseVoice Small 当默认模型。实测它在中英混说上明显弱于 Qwen3-ASR（0.6B 比它低 3.3 个百分点，显著），英文词经常拼坏，不适合当默认。建议默认改为 Qwen3-ASR（有 GPU 用 1.7B，没有用 0.6B），SenseVoice 降为极低配和 iPhone 的选项。

## 测了什么

### 环境

| 项目 | 值 |
|---|---|
| 机器 | MacBook Pro，Apple M5 Max，36 GB 内存（任务说明里写的是 16 GB，实际这台是 36 GB；内存数字见下文，16 GB 机器跑这些模型都没问题） |
| 推理引擎 | [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) v0.5.2 之后的 main（`d3276db`，2026-12-03），Metal 后端，`transcribe-cli --batch` |
| 模型 | 都是 [handy-computer](https://huggingface.co/handy-computer) 发布的 **Q8_0** GGUF |
| 测法 | 每个模型单独起一个进程，加载一次，200 条逐条识别（不并批）；每个模型分别用「自动语种」和 `-l zh` 跑一遍 |

### 数据：ASCEND 测试集里的 200 条句内混说

- 来源：[CAiRE/ASCEND](https://huggingface.co/datasets/CAiRE/ASCEND)（香港科技大学，自然对话录音，16kHz），**CC BY-SA 4.0**。test 集 1315 条，其中标为 mixed 的 373 条。
- 挑选规则（固定，可复现）：mixed、时长 1.5～12 秒、至少 3 个汉字和 1 个英文词、不含 `[UNK]` 标注；符合的 306 条按 id 等间隔取 200 条。共 14.5 分钟，覆盖 4 个会话（个人、技术、体育、教育话题）。
- 例子：「所以我上学期也学了python」「后来也做了一段时间sentiment analysis」「verification code输进去之后就可以了」。
- 说话人是港科大的学生，口音偏港台和东南亚，是自然对话不是朗读，背景有噪声。**所以绝对错误率偏高，看模型之间的相对排名更有意义。**

### 指标

- **MER（混合错误率）**：中文按字、英文按词。参考和识别结果先做同样的归一化：繁转简、全角转半角、小写、去标点、阿拉伯数字转中文读法、连续单字母合并。主指标还会去掉两边的口头禅（呃、嗯、啊、哦、uh、um 等），因为输入法本来就不该输出这些，模型写不写不该算错；不去口头禅的「原样」MER 也列出来了，排名不变。
- **英文词召回**：参考里的英文词有多少出现在识别结果里。混说里最容易错的就是英文部分。
- **单条耗时**：transcribe.cpp 报告的 mel + encode + decode 时间；**RTF** = 总耗时 / 总音频时长。
- **峰值内存**：`/usr/bin/time -l` 的 peak memory footprint。transcribe.cpp 默认 mmap 权重，mmap 的权重不计入这个数，所以另外用 `--no-mmap` 测了一组「含权重」的内存。
- 详细定义见 [eval/README.md](../../eval/README.md#指标怎么算)。

## 结果（全部实测）

### 主表：ASCEND 200 条，Mac GPU（Metal）

每个模型取两种语言设置里较好的一行；两种设置的完整结果见 [eval/results/ascend/summary.md](../../eval/results/ascend/summary.md)。

| 模型 | 语言 | MER | 95% 区间 | 英文词召回 | 整句全对 | 单条耗时 中位 / P90 | RTF | 峰值内存（mmap / 含权重） | 模型文件 |
|---|---|---|---|---|---|---|---|---|---|
| **Qwen3-ASR 1.7B** | zh | **6.9%** | 5.5–8.4% | **86.6%** | **51.5%** | 116 / 181 ms | 0.028 | 452 MB / 2559 MB | 2185 MB |
| **Qwen3-ASR 0.6B** | zh | 9.1% | 7.4–10.8% | 78.6% | 45.5% | 69 / 113 ms | 0.017 | 448 MB / 1273 MB | 850 MB |
| Fun-ASR Nano (2512) | zh | 10.4% | 8.1–13.1% | 76.7% | 44.0% | 62 / 92 ms | 0.015 | 460 MB / 1320 MB | 891 MB |
| SenseVoice Small | auto | 12.4% | 11.0–14.0% | 58.5% | 21.0% | **21 / 28 ms** | **0.005** | **240 MB / 457 MB** | 253 MB |
| Whisper large-v3-turbo | zh | 15.5% | 13.1–18.0% | 66.6% | 29.0% | 185 / 213 ms | 0.044 | 246 MB / 1098 MB | 886 MB |

语言设置的影响：Qwen3-ASR、Fun-ASR、Whisper 用 `-l zh` 略好（差 0.2～0.3 个百分点，在误差内）；SenseVoice 反而是自动语种略好（12.4% vs 13.0%）。自动语种偶尔会判错：SenseVoice 有一条判成韩语输出了韩文，Whisper 有几条判成英语把中文翻译成了英文。

### 加载耗时

| 模型 | 加载（mmap，文件已在页缓存） | 加载（`--no-mmap`，拷进内存） |
|---|---|---|
| SenseVoice Small | 34～47 ms | 86 ms |
| Qwen3-ASR 0.6B | 70～78 ms | 252 ms |
| Fun-ASR Nano | 75～81 ms | 266 ms |
| Whisper large-v3-turbo | 56～61 ms | 226 ms |
| Qwen3-ASR 1.7B | 94～145 ms | 589 ms |

- **整台机器第一次运行**时，加载多了约 **3.4 秒**：ggml 要编译 Metal 着色器库（`loaded 37 libraries ... in 3.1 sec`），之后系统会缓存，和模型无关。做桌面端时要在启动后后台预热一次，别让用户第一次按快捷键时等 3 秒。
- 每个进程识别的**第一条**会慢一些（编译这个模型用到的 GPU 内核）：Qwen3-ASR 0.6B 第一次跑时首条 430 ms，之后的进程只有 60 ms 左右。
- 上面的加载数字都是文件已在系统页缓存里的情况（刚下载完或刚跑过）。真正冷启动（重启后第一次读盘）要清页缓存，需要 sudo，没测；按 SSD 读速估算 1GB 文件多 0.2～0.5 秒。

### 不用 GPU：纯 CPU 4 线程（前 20 条）

模拟没有可用 GPU 加速的普通笔记本（`--backend cpu --threads 4`，仍在 M5 Max 上，普通机器会更慢）：

| 模型 | 单条耗时 中位 / P90 | RTF |
|---|---|---|
| SenseVoice Small | 73 / 105 ms | 0.022 |
| Fun-ASR Nano | 165 / 215 ms | 0.048 |
| Qwen3-ASR 0.6B | 283 / 383 ms | 0.082 |
| Qwen3-ASR 1.7B | 535 / 760 ms | 0.161 |
| Whisper large-v3-turbo | **4198 / 4231 ms** | 1.18 |

Whisper 每条都按 30 秒窗口算，纯 CPU 下慢到不可用。Qwen3-ASR 1.7B 在纯 CPU 下半秒多一条，能用但已经有明显等待感，所以没有 GPU 的机器默认用 0.6B。（这 20 条的 MER 样本太少，不看。）

### 热词表（个人词库）实验

Qwen3-ASR 和 Fun-ASR 支持 `--vocabulary` 传入热词。拿个人评测集清单里的 64 个英文/产品名关键词（`eval/personal/vocabulary.txt`）当作「个人词库」：

| 模型 | 数据 | 不加热词 | 加热词 |
|---|---|---|---|
| Qwen3-ASR 1.7B | 合成语音的个人清单 60 句（词表和内容相关） | MER 3.4%，关键词命中 87.9% | **MER 2.3%，关键词命中 94.4%** |
| Qwen3-ASR 0.6B | 同上 | MER 4.1%，关键词命中 85.0% | MER 2.5%，关键词命中 93.5% |
| Fun-ASR Nano | 同上 | MER 5.9%，关键词命中 74.8% | MER 5.0%，关键词命中 81.3% |
| Qwen3-ASR 1.7B | ASCEND 200 条（词表和内容无关） | MER 6.9% | MER 7.5% |
| Qwen3-ASR 0.6B | 同上 | MER 9.1% | MER 10.0% |
| Fun-ASR Nano | 同上 | MER 10.4% | MER 11.3% |

- 词表和内容相关时收益很大，Qwen3-ASR 尤其明显。这正是 PLAN 里「个人词库」的用法。
- 词表和内容无关时有副作用：模型会把发音相近的词换成词表里的词（budget → bug、IELTS → iOS、project → PR；Fun-ASR 还出现了 Houston Rockets → Hugging Face）。200 条里 Qwen3-ASR 1.7B 1 次、0.6B 3 次、Fun-ASR 7 次。**做法上不能把整个词库无脑塞进去**，要按当前应用、最近使用挑一小部分，或者交给 M2 的校正层用拼音匹配来做。

### 合成语音冒烟测试（参考价值有限）

主人还没录音，为了先验证个人评测集那套流程，用 macOS 自带的中文合成语音（Tingting）把 60 句读了一遍跑了一次。合成语音太标准、英文发音也怪，**不能代表真人**，只看个大概：

| 模型 | MER | 关键词命中 | 产品名类 MER | 技术词类 MER |
|---|---|---|---|---|
| Qwen3-ASR 1.7B | 3.4% | 87.9% | 5.9% | 2.9% |
| Qwen3-ASR 0.6B | 4.1% | 85.0% | 5.3% | 3.4% |
| Whisper large-v3-turbo | 4.1% | 79.4% | 6.6% | 4.6% |
| Fun-ASR Nano | 5.9% | 74.8% | 6.6% | 12.1% |
| SenseVoice Small | 7.8% | 59.8% | 13.8% | 13.8% |

「数字」类的错误主要是合成语音自己读错（把订单号 8372104 读成「八百三十七万……」、2.0.1 没读「点」），不是模型的问题。完整结果：[eval/results/tts-smoke/](../../eval/results/tts-smoke/summary.md)。

## 各模型的典型错误

逐条结果在 `eval/results/ascend/<模型>__<语言>.tsv`。

- **SenseVoice Small**：中文部分不错，英文词经常拼坏：major → majorjor、semester → semestermester、python → pyython、exchange → exchan、Hong Kong → 红考。英文词召回只有 58%，比其他模型低 20 个百分点。**这是模型本身的问题，不是 transcribe.cpp 移植引入的**：用官方 FunASR（PyTorch）跑同样 200 条做对照，MER 同样是 12.4%，200 条里 182 条归一化后和 transcribe.cpp 的结果一字不差，majorjor、semestermester、pyython 在官方实现里也一样出现（对照结果：[eval/results/ascend-ref/](../../eval/results/ascend-ref/sensevoice-funasr__auto.tsv)，脚本 `eval/reference/sensevoice_funasr.py`；那份 summary 里的耗时是 PyTorch CPU 且含首次下载，不能和别的比）。
- **Qwen3-ASR 1.7B**：剩下的错误大多是真的听不清或标注本身有问题；英文词基本都对，fintech、lunch talk、after class 这类都能写对。
- **Qwen3-ASR 0.6B**：错误最均匀，多是听不清的地方（supervisor → super boy）。偶尔把英文词意译成中文（badminton → 板球、Olympic → 奥林匹克）。输出带标点；数字写成汉字（「十二月十五号」「百分之十五」），两个 Qwen3-ASR 都没有 ITN，要在后处理（M1 的规则层或 LLM 校正）里转成阿拉伯数字。
- **Fun-ASR Nano**：英文常被拆成发音近似的词（hardware → how work、software → so far、fintech → think tag）；有 1 条长句只输出了开头几个字就截断了。不带标点，数字输出汉字（transcribe.cpp 里 Fun-ASR 默认关 ITN）。SenseVoice（默认开 ITN）和 Whisper 输出阿拉伯数字。
- **Whisper large-v3-turbo**：语种判断不稳，混说句子会整句翻成英文（「对所以我们以后可以一起去play basketball」→ "So I mean, okay, you should play basketball."），或输出繁体；会丢掉句中的中文片段。

## 注意事项

- **ASCEND 的标注本身有错**：比如参考是「去使用这个app就直接捅一捅一下就下去」，几个模型不约而同地识别成「直接同意下一步下一步」，后者明显才是对的。这类错误对所有模型一样计分，抬高了绝对 MER，但不影响相对比较。
- 200 条的 95% 区间约 ±1.5～2.5 个百分点。按句配对 bootstrap：1.7B 比 0.6B 好是显著的（差 1.1～3.4 个百分点）；0.6B 和 Fun-ASR 的差距不显著；0.6B 比 SenseVoice 好、SenseVoice 比 Whisper 好都显著。
- ASCEND 的参考文本里英文复合词有时拆开写（fin tech），模型写成 fintech 会被算错，对所有模型一样。
- 只测了 Q8_0 量化。transcribe.cpp 文档给出的 LibriSpeech 数据里 Q8_0 和 F16 基本无差别。
- 只测了离线整句识别（说完一句再识别），没测流式。这几个模型在 transcribe.cpp 里都不支持流式。
- 耗时只算模型推理，不含录音、VAD、把文字粘贴到应用里。Handy 在 Mac 上的实际体感延迟还要加上这些。
- 只在一台高配 Mac 上测。Windows（Vulkan / CPU）、低配 Mac、iPhone 上的速度和内存都没测；上面的纯 CPU 4 线程数据只能作参考。
- Handy 实际集成时可能用不同的参数（语言、ITN、是否 mmap），M1 Fork 后要用 Handy 本身再跑一遍个人评测集确认。

## 没测的

| 项目 | 原因 |
|---|---|
| 线上识别模型（豆包、百炼 Fun-ASR、Soniox、Groq Whisper、gpt-4o-transcribe） | 没有 API Key，按要求不注册、不花钱。之后有 Key 再测，脚本的 manifest 和算分可以复用 |
| FireRedASR2 | 不在 transcribe.cpp 的模型目录里（规划里本来就只作对照） |
| 主人的个人录音 | 需要主人录，清单和脚本已备好，见下一节 |
| Windows、iPhone 上的速度和内存 | 只在本机做 |
| 真正的冷启动加载时间 | 清页缓存要 sudo |

## 需要主人做的事

1. **录个人评测集**：60 句清单在 [eval/personal/sentences.md](../../eval/personal/sentences.md)，用 `python eval/personal/record.py` 逐句录（约 15 分钟），录完按那份文档末尾的三条命令跑。录音只留在本机，不入库。录音脚本我没法实际录音验证（我跑的终端没有麦克风权限，`--list-mics` 列不出设备），如果它不好用，就用任何录音软件一句一个文件，见清单里的「方式二」。跑完后看两个 Qwen3-ASR 的排名是否和 ASCEND 上一致、关键词命中率和同音词类的表现，确认默认模型。
2. **拍板默认模型**：我的建议是有 GPU 的机器默认 Qwen3-ASR 1.7B、没有的默认 0.6B，SenseVoice Small 只做极低配和 iPhone 兜底。录完个人评测集确认后，更新 PLAN.md 4.1 节和 7 节第 5 项。
3. （可选）有线上识别服务的 API Key 时，再补测线上模型。
4. （可选）在 Windows 机器上跑一遍 `eval/run_all.sh`（需要 Git Bash 或 WSL），看看 Vulkan / CPU 下的速度。

## 复现与清理

```bash
bash eval/setup.sh      # 编译 transcribe.cpp、建 venv
bash eval/run_all.sh    # 下载模型（约 5.1 GB）和 ASCEND（106 MB），跑完算分
```

本次评测后已删除模型、数据和运行缓存（`~/.cache/spext-eval/models`、`data`、`runs`、对照用的 `venv-ref` 和 `~/.cache/huggingface/hub/models--FunAudioLLM--SenseVoiceSmall`），只保留编译好的 transcribe.cpp 和小的 Python 环境。重新下载就是再跑一次上面两条命令，模型地址在 [eval/models.json](../../eval/models.json)，数据地址是 <https://huggingface.co/datasets/CAiRE/ASCEND>。本次下载总量约 7 GB（GGUF 模型 5.1 GB、对照用的 SenseVoice PyTorch 模型 0.9 GB、torch 等 Python 包约 0.8 GB、ASCEND 0.1 GB），在 10 GB 预算内。
