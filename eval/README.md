# eval：本地语音识别模型评测

SPEXT v2 阶段 0 的识别模型评测脚本。用 Handy 的推理引擎 [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp)（MIT）跑 GGUF 模型，在中英混说数据上算混合错误率、速度和内存。

结论和结果表见 [docs/phase0/asr-eval.md](../docs/phase0/asr-eval.md)。

## 目录

| 文件 | 作用 |
|---|---|
| `setup.sh` | 克隆并编译 transcribe.cpp（固定 commit），建 Python venv |
| `models.json` | 参评模型和下载地址（都是 handy-computer 发布的 Q8_0 GGUF） |
| `fetch_models.py` | 下载模型，下载前检查磁盘 |
| `fetch_ascend.py` | 下载 ASCEND 测试集，按固定规则挑 200 条句内混说短句 |
| `run_asr.py` | 逐个模型跑 manifest（一次只加载一个模型），记录识别结果、耗时、峰值内存 |
| `score.py` | 归一化 + 算分，输出 `results/<set>/summary.md` 和逐条 `*.tsv` |
| `textnorm.py` | 归一化和 MER 计算 |
| `run_all.sh` | 一键复现 ASCEND 评测 |
| `reference/sensevoice_funasr.py` | 对照实验：用官方 FunASR（PyTorch）跑 SenseVoice，确认 transcribe.cpp 移植没有引入误差（要单独的 venv，见脚本说明） |
| `personal/` | 个人评测集：录音清单 `sentences.md`、录音脚本、manifest 生成脚本、热词表 |
| `results/` | 算分结果（小文件，入库） |

大文件都放在仓库外的工作目录 `$SPEXT_EVAL_HOME`（默认 `~/.cache/spext-eval`）：

```
~/.cache/spext-eval/
  transcribe.cpp/        源码和编译产物
  venv/                  Python 环境
  models/*.gguf          模型（全部约 5.1 GB）
  data/ascend/           test.parquet（106 MB）、wav/、manifest.jsonl
  data/personal/<设备>/  主人的录音（不入库）
  runs/<set>/            每次识别的原始输出和日志
```

## 复现

需要：macOS（Apple Silicon）或 Linux、git、cmake、C++ 编译器、python3（3.11 以上）、ffmpeg（个人评测集用）、约 6 GB 磁盘。

```bash
bash eval/setup.sh       # 编译 transcribe-cli，建 venv（几分钟）
bash eval/run_all.sh     # 下载 5 个模型和数据，逐个跑，算分
cat eval/results/ascend/summary.md
```

只测部分模型：`MODELS="sensevoice-small qwen3-asr-0.6b" bash eval/run_all.sh`。模型 key 见 `python eval/fetch_models.py --list`。

单独跑某一步（都用工作目录里的 venv）：

```bash
PY=~/.cache/spext-eval/venv/bin/python
$PY eval/fetch_models.py qwen3-asr-0.6b
$PY eval/fetch_ascend.py -n 200
$PY eval/run_asr.py --manifest ~/.cache/spext-eval/data/ascend/manifest.jsonl --set ascend \
    --models qwen3-asr-0.6b --langs auto zh
$PY eval/score.py --manifest ~/.cache/spext-eval/data/ascend/manifest.jsonl --set ascend
```

`run_asr.py --extra` 后面的参数原样传给 `transcribe-cli`，例如热词：
`--extra --vocabulary-file eval/personal/vocabulary.txt`，或不用 mmap：`--extra --no-mmap`。

### 文档里的其他几组实验

`run_all.sh` 只跑主评测和内存探测。文档里另外几组的命令（`M` 是 ASCEND manifest，`M20` 是前 20 条）：

```bash
PY=~/.cache/spext-eval/venv/bin/python
M=~/.cache/spext-eval/data/ascend/manifest.jsonl; M20=~/.cache/spext-eval/data/ascend/manifest20.jsonl
# 纯 CPU 4 线程
$PY eval/run_asr.py --manifest $M20 --set ascend-cpu4 --langs zh --extra --backend cpu --threads 4
# 热词表（和内容无关的词表，看副作用）
$PY eval/run_asr.py --manifest $M --set ascend-vocab --models qwen3-asr-0.6b qwen3-asr-1.7b fun-asr-nano \
    --langs zh --extra --vocabulary-file eval/personal/vocabulary.txt
# 合成语音冒烟：用 macOS 的 say 把个人清单读一遍，再走个人评测集流程
D=~/.cache/spext-eval/data/personal/tts-tingting; mkdir -p $D
$PY -c "import sys; sys.path[:0]=['eval','eval/personal']; from make_manifest import parse_sentences as p; [print(s['id']+'\t'+s['ref']) for s in p()]" \
  | while IFS=$'\t' read id txt; do say -v Tingting -o "$D/$id.aiff" "$txt"; done
$PY eval/personal/make_manifest.py --device tts-tingting
$PY eval/run_asr.py --manifest $D/manifest.jsonl --set tts-smoke --langs zh
```

每组跑完都用 `score.py --manifest <同一个 manifest> --set <同一个 set>` 算分。

## 指标怎么算

- **MER（混合错误率）**：中文按字、英文按词切分，`(替换 + 删除 + 插入) / 参考单位数`。算之前参考文本和识别结果做同样的归一化：繁转简、全角转半角、英文小写、去标点、阿拉伯数字转中文读法（`6月` → `六月`，`2019年` → `二零一九年`）、连续单字母合并（`i s m` 和 `ISM` 都算 `ism`）。
  - 主指标「MER（去口头禅）」：参考和识别结果都去掉呃、嗯、啊、哦、uh、um 这类填充词再算。输入法不需要输出口头禅，模型写不写它们不该算错。
  - 「MER（原样）」不去口头禅，供对照。
  - 95% 区间：按句子 bootstrap 重采样 1000 次。
- **英文词召回**：参考里的英文词有多少出现在识别结果里（中英混说里最容易错的部分）。
- **整句全对**：去口头禅后一个字都不错的句子占比。
- **严重漏字 / 多字**：识别结果不足参考一半长度的句数 / 超过 1.5 倍的句数（截断、幻觉）。
- **单条耗时**：transcribe.cpp 报告的 mel + encode + decode 时间，不含读 wav。**首条耗时**是进程里第一条，含 GPU 内核首次编译。
- **RTF（实时率）**：总识别耗时 / 总音频时长，越小越快。
- **加载**：`transcribe-cli` 报告的模型加载耗时。
- **峰值内存**：`/usr/bin/time -l` 的 peak memory footprint。注意 transcribe.cpp 默认 mmap 权重，这部分不计入 footprint；`ascend-nommap` 那组用 `--no-mmap` 把权重拷进内存，数字才包含权重。
- **关键词命中**（只有个人评测集有）：每句标注的关键词归一化后是否完整出现在识别结果里。

## 个人评测集

见 [personal/sentences.md](personal/sentences.md)：60 句清单、录音方法、录完怎么用同一套脚本跑。

## 清理和重新下载

评测做完后模型和数据缓存已删除。要重新跑，按上面「复现」从 `setup.sh` 开始，脚本会重新下载：

- 模型：`fetch_models.py`，地址在 `models.json`（huggingface.co/handy-computer）
- 数据：`fetch_ascend.py`，地址 `https://huggingface.co/datasets/CAiRE/ASCEND`

清理（保留 transcribe.cpp 和 venv，只删大文件）：

```bash
rm -rf ~/.cache/spext-eval/models ~/.cache/spext-eval/data/ascend ~/.cache/spext-eval/runs
# 全部删掉：rm -rf ~/.cache/spext-eval
```

## 数据许可

ASCEND 是 CC BY-SA 4.0（Lovenia et al., *ASCEND: A Spontaneous Chinese-English Dataset for Code-switching in Multi-turn Conversation*, LREC 2022）。`results/ascend/*.tsv` 里含有它的参考文本，按同一许可证（CC BY-SA 4.0）提供。
