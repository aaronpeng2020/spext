//! 通用词典：从 jieba 的词典（MIT）裁出来的词频 ≥ 5 的部分（`data/jieba-dict-f5.txt`，13.7 万词）。
//!
//! 用在三处：
//! - 分词（从历史统计词的时候），交给 jieba-rs；
//! - 判断一个词是不是常用词（直接替换的条件、热词挑选、历史统计的区分度）；
//! - 防止把识别错误学进词库：词典外的词如果和一个很常用的词读音完全相同，多半是识别错了。
//!
//! 第一次用时载入（约百毫秒，见 docs/m2.md 的实测），之后常驻。桌面端启动时在后台先载入。

use super::pinyin;
use jieba_rs::Jieba;
use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("../../data/jieba-dict-f5.txt");

/// 词频达到这个数就算「常用词」：不做直接替换的错词、替换时不能拆坏的词。
/// 参考：绘画 1884、推力 427、进城 1468 是常用词；效验 31、会画（不在裁过的词典里）不是。
pub const COMMON_FREQ: u32 = 100;

/// 「很常用」：历史统计时，词典外的词和这么常用的词同音，就当作识别错误不收。
pub const VERY_COMMON_FREQ: u32 = 1000;

/// jieba 词典里的总词频（算相对频率用）。
pub struct Dict {
    entries: HashMap<&'static str, (u32, &'static str)>,
    total: u64,
    jieba: Jieba,
    /// 很常用的中文词（≥ VERY_COMMON_FREQ，2～4 字）按无声调拼音索引：拼音 → 最常用的那个词和词频
    common_by_sound: OnceLock<HashMap<String, (&'static str, u32)>>,
}

static DICT: OnceLock<Dict> = OnceLock::new();

/// 词典（第一次调用时载入）。
pub fn get() -> &'static Dict {
    DICT.get_or_init(load)
}

/// 词典载入了没有（iOS 键盘里看内存用，见 docs/m6.md）。
pub fn is_loaded() -> bool {
    DICT.get().is_some()
}

fn load() -> Dict {
    let mut entries = HashMap::with_capacity(140_000);
    let mut total = 0u64;
    for line in DATA.lines() {
        let mut it = line.split(' ');
        let (Some(word), Some(freq)) = (it.next(), it.next()) else {
            continue;
        };
        let Ok(freq) = freq.parse::<u32>() else {
            continue;
        };
        let tag = it.next().unwrap_or("");
        total += u64::from(freq);
        entries.insert(word, (freq, tag));
    }
    let jieba = Jieba::with_dict(&mut DATA.as_bytes()).unwrap_or_else(|_| Jieba::empty());
    Dict {
        entries,
        total: total.max(1),
        jieba,
        common_by_sound: OnceLock::new(),
    }
}

impl Dict {
    /// 词频，不在词典里是 0。
    pub fn freq(&self, word: &str) -> u32 {
        self.entries.get(word).map(|e| e.0).unwrap_or(0)
    }

    pub fn tag(&self, word: &str) -> Option<&'static str> {
        self.entries.get(word).map(|e| e.1)
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn is_common(&self, word: &str) -> bool {
        self.freq(word) >= COMMON_FREQ
    }

    pub fn jieba(&self) -> &Jieba {
        &self.jieba
    }

    /// 和 `word`（纯汉字）无声调读音完全相同的很常用的词（不是它自己），有的话返回词和词频。
    pub fn common_homophone(&self, word: &str) -> Option<(&'static str, u32)> {
        let index = self.common_by_sound.get_or_init(|| {
            let mut m: HashMap<String, (&'static str, u32)> = HashMap::new();
            for (w, (f, _)) in &self.entries {
                let n = w.chars().count();
                if *f < VERY_COMMON_FREQ || !(2..=4).contains(&n) {
                    continue;
                }
                for key in sound_keys(w, 8) {
                    let e = m.entry(key).or_insert((w, *f));
                    if *f > e.1 {
                        *e = (w, *f);
                    }
                }
            }
            m
        });
        sound_keys(word, 16)
            .into_iter()
            .filter_map(|k| index.get(&k).copied())
            .filter(|(w, _)| *w != word)
            .max_by_key(|(_, f)| *f)
    }
}

impl Dict {
    /// 词典里有没有更长的词包含它（「会话」不在裁过的词典里，但有「会话式」，说明是个正常的语素，
    /// 不是识别错误；「电闹」没有）。线性扫一遍，只在整理词库时对少数候选调用。
    pub fn inside_longer_word(&self, word: &str) -> bool {
        self.entries
            .keys()
            .any(|w| w.len() > word.len() && w.contains(word))
    }
}

/// 纯汉字词的无声调拼音键（多音字展开成几种，最多 `cap` 种）。有非汉字时返回空。
pub fn sound_keys(word: &str, cap: usize) -> Vec<String> {
    let mut keys = vec![String::new()];
    for c in word.chars() {
        let rs = pinyin::readings(c);
        if rs.is_empty() {
            return Vec::new();
        }
        let mut bases: Vec<&str> = rs.iter().map(|r| r.base).collect();
        bases.dedup();
        let mut next = Vec::with_capacity(keys.len() * bases.len());
        for k in &keys {
            for b in &bases {
                if next.len() >= cap {
                    break;
                }
                let mut s = k.clone();
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push_str(b);
                next.push(s);
            }
        }
        keys = next;
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_from_the_trimmed_jieba_dictionary() {
        let d = get();
        assert!(d.freq("绘画") >= COMMON_FREQ);
        assert!(d.freq("推力") >= COMMON_FREQ);
        assert!(!d.is_common("效验"));
        assert_eq!(d.freq("会画"), 0, "词频 < 5 的词裁掉了");
        assert_eq!(d.tag("电脑"), Some("n"));
    }

    #[test]
    fn segments_with_the_trimmed_dictionary() {
        let words: Vec<&str> = get()
            .jieba()
            .cut("把代码部署到测试环境", true)
            .into_iter()
            .map(|t| t.word)
            .collect();
        assert!(words.contains(&"部署"), "{words:?}");
        assert!(words.contains(&"测试"), "{words:?}");
    }

    #[test]
    fn finds_a_very_common_homophone() {
        let (w, _) = get().common_homophone("电闹").unwrap();
        assert_eq!(w, "电脑");
        assert!(get().common_homophone("向量库").is_none());
        assert!(get().inside_longer_word("会话"));
        assert!(!get().inside_longer_word("电闹"));
    }

    #[test]
    fn sound_keys_expand_polyphones() {
        let keys = sound_keys("会话", 8);
        assert!(keys.contains(&"hui hua".to_string()));
        assert!(keys.contains(&"kuai hua".to_string()));
        assert!(sound_keys("GPU", 8).is_empty());
    }
}
