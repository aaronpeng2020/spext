llama-bench（llama.cpp 8c447d5，M5 Max），每个模型前三行是 GPU（-ngl 99），后三行是纯 CPU 4 线程（-ngl 0 -t 4）。pp = 前文处理速度，tg = 生成速度，单位 token/秒。

| model                          |       size |     params | backend    | threads |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | ------: | --------------: | -------------------: |
| qwen35 0.8B Q8_0               | 763.78 MiB |   752.39 M | MTL,BLAS   |       4 |            pp64 |      4815.55 ± 21.76 |
| qwen35 0.8B Q8_0               | 763.78 MiB |   752.39 M | MTL,BLAS   |       4 |           pp512 |     14591.16 ± 46.97 |
| qwen35 0.8B Q8_0               | 763.78 MiB |   752.39 M | MTL,BLAS   |       4 |            tg16 |        279.53 ± 5.95 |
| qwen35 0.8B Q8_0               | 763.78 MiB |   752.39 M | MTL,BLAS   |       4 |            pp64 |       848.72 ± 26.09 |
| qwen35 0.8B Q8_0               | 763.78 MiB |   752.39 M | MTL,BLAS   |       4 |           pp512 |       846.72 ± 35.38 |
| qwen35 0.8B Q8_0               | 763.78 MiB |   752.39 M | MTL,BLAS   |       4 |            tg16 |        175.32 ± 2.79 |
| qwen35 0.8B Q4_K - Medium      | 494.32 MiB |   752.39 M | MTL,BLAS   |       4 |            pp64 |      4669.41 ± 69.87 |
| qwen35 0.8B Q4_K - Medium      | 494.32 MiB |   752.39 M | MTL,BLAS   |       4 |           pp512 |     14252.64 ± 68.08 |
| qwen35 0.8B Q4_K - Medium      | 494.32 MiB |   752.39 M | MTL,BLAS   |       4 |            tg16 |        343.02 ± 1.45 |
| qwen35 0.8B Q4_K - Medium      | 494.32 MiB |   752.39 M | MTL,BLAS   |       4 |            pp64 |       650.79 ± 23.30 |
| qwen35 0.8B Q4_K - Medium      | 494.32 MiB |   752.39 M | MTL,BLAS   |       4 |           pp512 |        662.68 ± 2.68 |
| qwen35 0.8B Q4_K - Medium      | 494.32 MiB |   752.39 M | MTL,BLAS   |       4 |            tg16 |       173.46 ± 13.77 |
| qwen35 2B Q4_K - Medium        |   1.18 GiB |     1.88 B | MTL,BLAS   |       4 |            pp64 |       2991.63 ± 5.37 |
| qwen35 2B Q4_K - Medium        |   1.18 GiB |     1.88 B | MTL,BLAS   |       4 |           pp512 |      8257.86 ± 15.40 |
| qwen35 2B Q4_K - Medium        |   1.18 GiB |     1.88 B | MTL,BLAS   |       4 |            tg16 |        210.49 ± 2.18 |
| qwen35 2B Q4_K - Medium        |   1.18 GiB |     1.88 B | MTL,BLAS   |       4 |            pp64 |        299.53 ± 2.10 |
| qwen35 2B Q4_K - Medium        |   1.18 GiB |     1.88 B | MTL,BLAS   |       4 |           pp512 |        296.51 ± 2.77 |
| qwen35 2B Q4_K - Medium        |   1.18 GiB |     1.88 B | MTL,BLAS   |       4 |            tg16 |         90.90 ± 0.82 |
| qwen35 2B Q8_0                 |   1.86 GiB |     1.88 B | MTL,BLAS   |       4 |            pp64 |       3069.03 ± 5.15 |
| qwen35 2B Q8_0                 |   1.86 GiB |     1.88 B | MTL,BLAS   |       4 |           pp512 |      8536.90 ± 10.29 |
| qwen35 2B Q8_0                 |   1.86 GiB |     1.88 B | MTL,BLAS   |       4 |            tg16 |        156.58 ± 1.59 |
| qwen35 2B Q8_0                 |   1.86 GiB |     1.88 B | MTL,BLAS   |       4 |            pp64 |        383.91 ± 6.39 |
| qwen35 2B Q8_0                 |   1.86 GiB |     1.88 B | MTL,BLAS   |       4 |           pp512 |        379.52 ± 4.67 |
| qwen35 2B Q8_0                 |   1.86 GiB |     1.88 B | MTL,BLAS   |       4 |            tg16 |         69.22 ± 2.79 |
| gemma4 E2B Q4_K - Medium       |   3.18 GiB |     4.65 B | MTL,BLAS   |       4 |            pp64 |       3969.51 ± 4.52 |
| gemma4 E2B Q4_K - Medium       |   3.18 GiB |     4.65 B | MTL,BLAS   |       4 |           pp512 |     15960.44 ± 42.53 |
| gemma4 E2B Q4_K - Medium       |   3.18 GiB |     4.65 B | MTL,BLAS   |       4 |            tg16 |        159.02 ± 0.97 |
| gemma4 E2B Q4_K - Medium       |   3.18 GiB |     4.65 B | MTL,BLAS   |       4 |            pp64 |        604.66 ± 9.65 |
| gemma4 E2B Q4_K - Medium       |   3.18 GiB |     4.65 B | MTL,BLAS   |       4 |           pp512 |       655.05 ± 15.39 |
| gemma4 E2B Q4_K - Medium       |   3.18 GiB |     4.65 B | MTL,BLAS   |       4 |            tg16 |         60.76 ± 4.14 |
