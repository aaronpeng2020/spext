"""中英混说文本归一化和混合错误率（MER）计算。

归一化（参考文本和识别结果用同一套）：
  1. 繁体转简体（OpenCC t2s）
  2. 全角转半角，英文转小写
  3. 阿拉伯数字转中文读法（「幺」也当作「一」）（模型开了 ITN 会输出「6 月」，ASCEND 标注写「六月」）
     - 后面跟「年」的 2～4 位数逐位读：2019 年 -> 二零一九年
     - 其他 ≤ 9999 的整数按数值读：15 -> 十五，100 -> 一百
     - 更长的数字逐位读
  4. 英文：撇号保留在词内（what's），连续的单字母合并（"i s m" 和 "ISM" 都变成 ism）
  5. 去掉所有标点和空白
  6. 可选：去掉口头禅（呃、嗯、啊、哦、uh、um……），见 FILLERS

切分：每个汉字算一个单位，每个英文词（或数字串）算一个单位。
MER = (替换 + 删除 + 插入) / 参考文本的单位数。
"""

from __future__ import annotations

import re
import unicodedata

try:
    import opencc

    _T2S = opencc.OpenCC("t2s")
except ImportError:  # pragma: no cover
    _T2S = None

# 口头禅 / 语气填充词。只删「独立成词」的英文填充词；中文按字删。
FILLERS_ZH = set("呃嗯啊哦额唉噢呀嘛诶欸哎喔")
FILLERS_EN = {"uh", "um", "uhm", "umm", "hmm", "mm", "er", "erm", "ah", "eh", "oh"}

_DIGITS = "零一二三四五六七八九"
_CJK = r"㐀-䶿一-鿿豈-﫿"
TOKEN_RE = re.compile(rf"[{_CJK}]|[a-z0-9]+(?:'[a-z]+)*")


def _num_to_zh(n: int) -> str:
    if n == 0:
        return "零"
    units = ["", "十", "百", "千"]
    s = str(n)
    out = []
    zero = False
    for i, ch in enumerate(s):
        d = int(ch)
        pos = len(s) - i - 1
        if d == 0:
            zero = True
            continue
        if zero and out:
            out.append("零")
        zero = False
        out.append(_DIGITS[d] + units[pos])
    r = "".join(out)
    if r.startswith("一十"):
        r = r[1:]
    return r


def _digits_repl(m: re.Match) -> str:
    s, after = m.group(1), m.group(2) or ""
    if after == "年" and 2 <= len(s) <= 4:
        return "".join(_DIGITS[int(c)] for c in s) + after
    if len(s) <= 4 and not (len(s) > 1 and s[0] == "0"):
        return _num_to_zh(int(s)) + after
    return "".join(_DIGITS[int(c)] for c in s) + after


def normalize(text: str, drop_fillers: bool = False) -> list[str]:
    """返回归一化后的单位序列。"""
    if _T2S is not None:
        text = _T2S.convert(text)
    text = unicodedata.normalize("NFKC", text).lower()
    text = text.replace("’", "'").replace("‘", "'")
    text = text.replace("幺", "一")  # 口语读数字时 1 读作「幺」
    # 去掉 SenseVoice 之类可能残留的 <|xx|> 标签
    text = re.sub(r"<\|[^|]*\|>", " ", text)
    # 千分位逗号、小数点：1,000 -> 1000；3.5 -> 三点五
    text = re.sub(r"(?<=\d),(?=\d{3})", "", text)
    text = re.sub(r"(?<=\d)\.(?=\d)", "点", text)
    text = re.sub(r"(\d+(?:点\d+)*)\s*%", r"百分之\1", text)
    text = re.sub(r"(\d+)(年)?", _digits_repl, text)
    toks = TOKEN_RE.findall(text)
    # 连续单字母合并：i s m -> ism；但 "a"、"i" 单独出现时保留
    merged: list[str] = []
    run: list[str] = []
    for t in toks + [""]:
        if len(t) == 1 and t.isascii() and t.isalpha():
            run.append(t)
            continue
        if len(run) >= 2:
            merged.append("".join(run))
        else:
            merged.extend(run)
        run = []
        if t:
            merged.append(t)
    if drop_fillers:
        merged = [t for t in merged if t not in FILLERS_ZH and t not in FILLERS_EN]
    return merged


def is_en(tok: str) -> bool:
    return tok.isascii() and any(c.isalpha() for c in tok)


def edit_ops(ref: list[str], hyp: list[str]) -> tuple[int, int, int]:
    """返回 (替换, 删除, 插入)。"""
    n, m = len(ref), len(hyp)
    # dp[j] = (cost, sub, del, ins)
    prev = [(j, 0, 0, j) for j in range(m + 1)]
    for i in range(1, n + 1):
        cur = [(i, 0, i, 0)] + [None] * m
        for j in range(1, m + 1):
            if ref[i - 1] == hyp[j - 1]:
                cur[j] = prev[j - 1]
                continue
            s, d, ins = prev[j - 1], prev[j], cur[j - 1]
            best = min(
                (s[0] + 1, s[1] + 1, s[2], s[3]),
                (d[0] + 1, d[1], d[2] + 1, d[3]),
                (ins[0] + 1, ins[1], ins[2], ins[3] + 1),
            )
            cur[j] = best
        prev = cur
    _, S, D, I = prev[m]
    return S, D, I


def en_word_hits(ref: list[str], hyp: list[str]) -> tuple[int, int]:
    """参考里的英文词有多少出现在识别结果里（按多重集合计数）。返回 (命中, 总数)。"""
    pool: dict[str, int] = {}
    for t in hyp:
        if is_en(t):
            pool[t] = pool.get(t, 0) + 1
    hit = total = 0
    for t in ref:
        if not is_en(t):
            continue
        total += 1
        if pool.get(t, 0) > 0:
            pool[t] -= 1
            hit += 1
    return hit, total


if __name__ == "__main__":
    for s in ["no我专业是那个i s m information systems management", "no,我就按是那个ISM information systems management。",
              "大四上學期好像是6月份的時候才開始準備IELTS", "2019年我去了 15 個 countries, um 呃 what's up"]:
        print(normalize(s), normalize(s, drop_fillers=True))
