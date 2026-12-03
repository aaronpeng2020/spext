# spext-core/data

| 文件                | 来源                                                                                                                                | 许可 | 说明                                                                                                                                   |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ---- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `jieba-dict-f5.txt` | [jieba-rs](https://github.com/messense/jieba-rs) 0.11.0 的 `src/data/dict.txt`（即 [jieba](https://github.com/fxsjy/jieba) 的词典） | MIT  | 只留词频 ≥ 5 的词：`awk '$2>=5' dict.txt`，13.7 万词、1.9 MB。个人词库的分词、常用词判断用它（见 `src/lexicon/dict.rs`、docs/m2.md）。 |

jieba 词典的许可：

```
The MIT License (MIT)

Copyright (c) 2013 Sun Junyi
Copyright (c) 2018 messense

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

拼音数据不在这里：由 [pinyin](https://github.com/mozillazg/rust-pinyin) crate（MIT）编进程序，数据来自 [pinyin-data](https://github.com/mozillazg/pinyin-data)（MIT）。
