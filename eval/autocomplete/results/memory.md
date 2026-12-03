# 续写和校正两个 llama-server 的内存（M3 工作包 1）

`python3 eval/autocomplete/memory.py <续写模型> <校正模型 Qwen3.5-4B-Q4_K_M>`，M5 Max 36 GB，GPU，llama-server b12948，2026-12-04。
参数同应用：续写上下文 2048、`--ctx-checkpoints 8 --checkpoint-min-step 16`；校正上下文 4096。「打 300 个字后」是逐字预热 300 次（每次一个检查点的机会）。

RSS 含 mmap 进来的模型文件（干净页，内存紧时系统可以回收）；footprint 是 macOS 记的物理占用（`footprint -p`），更接近「真的占了多少」。

| 进程 | 状态 | RSS | footprint |
|---|---|---|---|
| 续写 2B Q4_K_M | 加载完 | 1435 MB | 260 MB |
| 续写 2B Q4_K_M | 打 300 个字后 | 1596 MB | 421 MB |
| 续写 0.8B Q8_0 | 加载完 | 996 MB | 262 MB |
| 续写 0.8B Q8_0 | 打 300 个字后 | 1156 MB | 422 MB |
| 校正 4B Q4_K_M | 加载完 | 2971 MB | 397 MB |
| 校正 4B Q4_K_M | 校正一句后 | 3076 MB | 502 MB |
| 续写 2B（校正进程同时在跑） | 不变 | 1596 MB | 421 MB |

两个都开时合计：2B + 4B 约 4.7 GB RSS、0.9 GB footprint；0.8B + 4B 约 4.2 GB RSS、0.9 GB footprint。两个进程互不影响（续写进程的数字在校正进程起来前后一样）。只开一个功能时只有一个进程。
