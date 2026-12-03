//! 语言：目标语言表、按文字系统判断一段话是什么语言、长度的「语义单位」。
//!
//! 只做翻译要用到的粗判断，不是通用的语种识别：
//! - 中日韩靠文字系统（汉字、假名、韩文字母）就能分清；中英混说按「汉字数 vs 英文词数」决定算哪边。
//! - 拉丁文字的几种语言（英、法、德、西、葡）靠常见虚词猜，猜不出时当英文。
//! - 简体 / 繁体靠一小张常用字对照表（只有一种写法才出现的字）。

/// 一种内置的目标语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// 存在模式和设置里的代码。
    pub code: &'static str,
    /// 写进提示词的名字（中文名 + 本名，小模型两种都认得）。
    pub prompt_name: &'static str,
    pub family: Family,
}

/// 文字系统大类（输出检查按它判断「是不是目标语言」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// 拉丁字母的语言，带一个用来猜的代码（en / fr / de / es / pt）。
    Latin,
    Chinese(Script),
    Japanese,
    Korean,
    Cyrillic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Simplified,
    Traditional,
}

/// 内置的目标语言（模式和文字翻译设置里的下拉列表，顺序即界面顺序）。
pub const LANGUAGES: &[Language] = &[
    Language {
        code: "en",
        prompt_name: "英文（English）",
        family: Family::Latin,
    },
    Language {
        code: "zh-Hans",
        prompt_name: "简体中文",
        family: Family::Chinese(Script::Simplified),
    },
    Language {
        code: "zh-Hant",
        prompt_name: "繁体中文（繁體中文）",
        family: Family::Chinese(Script::Traditional),
    },
    Language {
        code: "ja",
        prompt_name: "日文（日本語）",
        family: Family::Japanese,
    },
    Language {
        code: "ko",
        prompt_name: "韩文（한국어）",
        family: Family::Korean,
    },
    Language {
        code: "fr",
        prompt_name: "法文（Français）",
        family: Family::Latin,
    },
    Language {
        code: "de",
        prompt_name: "德文（Deutsch）",
        family: Family::Latin,
    },
    Language {
        code: "es",
        prompt_name: "西班牙文（Español）",
        family: Family::Latin,
    },
    Language {
        code: "pt",
        prompt_name: "葡萄牙文（Português）",
        family: Family::Latin,
    },
    Language {
        code: "ru",
        prompt_name: "俄文（Русский）",
        family: Family::Cyrillic,
    },
];

/// 用户自己填的语言名里，认得出是内置语言的（大小写不敏感）。
const ALIASES: &[(&str, &str)] = &[
    ("english", "en"),
    ("英文", "en"),
    ("英语", "en"),
    ("中文", "zh-Hans"),
    ("简体中文", "zh-Hans"),
    ("简中", "zh-Hans"),
    ("chinese", "zh-Hans"),
    ("zh", "zh-Hans"),
    ("zh-cn", "zh-Hans"),
    ("繁体中文", "zh-Hant"),
    ("繁體中文", "zh-Hant"),
    ("繁中", "zh-Hant"),
    ("zh-tw", "zh-Hant"),
    ("日文", "ja"),
    ("日语", "ja"),
    ("japanese", "ja"),
    ("日本語", "ja"),
    ("韩文", "ko"),
    ("韩语", "ko"),
    ("korean", "ko"),
    ("한국어", "ko"),
    ("法文", "fr"),
    ("法语", "fr"),
    ("french", "fr"),
    ("德文", "de"),
    ("德语", "de"),
    ("german", "de"),
    ("西班牙文", "es"),
    ("西班牙语", "es"),
    ("spanish", "es"),
    ("葡萄牙文", "pt"),
    ("葡萄牙语", "pt"),
    ("portuguese", "pt"),
    ("俄文", "ru"),
    ("俄语", "ru"),
    ("russian", "ru"),
];

/// 一个翻译目标：内置语言，或用户自己填的语言名（原样写进提示词，不做文字系统检查）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub language: Option<Language>,
    /// 写进提示词的名字。
    pub name: String,
}

impl Target {
    /// 模式 / 设置里存的值 → 目标。空串返回 `None`。
    pub fn parse(value: &str) -> Option<Target> {
        let v = value.trim();
        if v.is_empty() {
            return None;
        }
        let lower = v.to_lowercase();
        let code = LANGUAGES
            .iter()
            .find(|l| l.code.eq_ignore_ascii_case(v))
            .map(|l| l.code)
            .or_else(|| {
                ALIASES
                    .iter()
                    .find(|(name, _)| *name == lower)
                    .map(|(_, c)| *c)
            });
        Some(match code.and_then(find) {
            Some(l) => Target {
                language: Some(l),
                name: l.prompt_name.to_string(),
            },
            None => Target {
                language: None,
                name: v.to_string(),
            },
        })
    }

    pub fn code(&self) -> Option<&'static str> {
        self.language.map(|l| l.code)
    }

    pub fn family(&self) -> Option<Family> {
        self.language.map(|l| l.family)
    }

    pub fn is_chinese(&self) -> bool {
        matches!(self.family(), Some(Family::Chinese(_)))
    }
}

pub fn find(code: &str) -> Option<Language> {
    LANGUAGES.iter().copied().find(|l| l.code == code)
}

// ---------------------------------------------------------------------------
// 字符统计
// ---------------------------------------------------------------------------

pub fn is_han(c: char) -> bool {
    matches!(c,
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}'
        | '\u{20000}'..='\u{2EBEF}' | '\u{3007}')
}

pub fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{309F}' | '\u{30A1}'..='\u{30FA}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9D}')
}

pub fn is_hangul(c: char) -> bool {
    matches!(c, '\u{AC00}'..='\u{D7A3}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}')
}

fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}')
}

fn is_latin_letter(c: char) -> bool {
    c.is_alphabetic() && (c.is_ascii() || matches!(c, '\u{00C0}'..='\u{024F}'))
}

/// 一段文字里各文字系统的量。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Profile {
    pub han: usize,
    pub kana: usize,
    pub hangul: usize,
    /// 拉丁字母组成的词（连续字母，可带撇号、连字符）
    pub latin_words: usize,
    pub latin_letters: usize,
    pub cyrillic_words: usize,
    /// 不和字母连着的数字串
    pub numbers: usize,
}

impl Profile {
    pub fn of(text: &str) -> Profile {
        let mut p = Profile::default();
        #[derive(PartialEq)]
        enum Run {
            None,
            Latin,
            Cyrillic,
            Digit,
        }
        let mut run = Run::None;
        let mut has_letter = false;
        let close = |run: &Run, has_letter: bool, p: &mut Profile| match run {
            Run::Latin if has_letter => p.latin_words += 1,
            Run::Cyrillic => p.cyrillic_words += 1,
            Run::Digit => p.numbers += 1,
            _ => {}
        };
        for c in text.chars() {
            let next = if is_latin_letter(c) {
                p.latin_letters += 1;
                Run::Latin
            } else if is_cyrillic(c) {
                Run::Cyrillic
            } else if c.is_ascii_digit() {
                // 字母后面的数字算在词里（gpt4、v2）
                if run == Run::Latin {
                    continue;
                }
                Run::Digit
            } else if (c == '\'' || c == '’' || c == '-') && run == Run::Latin {
                continue;
            } else {
                if is_han(c) {
                    p.han += 1;
                } else if is_kana(c) {
                    p.kana += 1;
                } else if is_hangul(c) {
                    p.hangul += 1;
                }
                Run::None
            };
            if next != run {
                close(&run, has_letter, &mut p);
                has_letter = false;
            }
            if next == Run::Latin && c.is_alphabetic() {
                has_letter = true;
            }
            run = next;
        }
        close(&run, has_letter, &mut p);
        p
    }

    /// 「语义单位」：大致是一个汉字表达的量。翻译前后的长度比按它算。
    pub fn units(&self) -> f64 {
        self.han as f64
            + self.kana as f64 * 0.7
            + self.hangul as f64 * 0.85
            + self.latin_words as f64 * 1.5
            + self.cyrillic_words as f64 * 1.5
            + self.numbers as f64
    }

    /// 中日韩（汉字、假名、韩文）占的单位。
    pub fn cjk_units(&self) -> f64 {
        self.han as f64 + self.kana as f64 * 0.7 + self.hangul as f64 * 0.85
    }
}

/// 一段文字的长度（语义单位）。
pub fn units(text: &str) -> f64 {
    Profile::of(text).units()
}

// ---------------------------------------------------------------------------
// 判断语言
// ---------------------------------------------------------------------------

/// 判断出来的语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detected {
    /// 中文（中英混说也算，只要汉字占得够多）。`None`：看不出简繁。
    Chinese(Option<Script>),
    Japanese,
    Korean,
    /// 拉丁字母的语言，带猜出的代码（猜不出时是 `en`）。
    Latin(&'static str),
    Cyrillic,
    /// 没有文字（只有数字、符号）。
    Unknown,
}

const STOPWORDS: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "the", "and", "is", "are", "to", "of", "in", "that", "it", "you", "for", "with",
            "this", "be", "we", "i", "have", "not", "on", "can", "do", "will", "what", "how",
            "was", "my", "your", "please", "it's", "don't", "i'm", "a", "an", "at", "by",
        ],
    ),
    (
        "fr",
        &[
            "le", "la", "les", "et", "est", "un", "une", "des", "du", "je", "vous", "nous", "pas",
            "que", "qui", "pour", "dans", "avec", "ce", "c'est", "il", "elle", "sur", "au", "aux",
            "mais", "très", "être", "j'ai",
        ],
    ),
    (
        "de",
        &[
            "der", "die", "das", "und", "ist", "nicht", "ich", "sie", "wir", "ein", "eine", "zu",
            "mit", "für", "auf", "den", "dem", "es", "auch", "noch", "bitte", "wird", "sind",
            "haben", "kann",
        ],
    ),
    (
        "es",
        &[
            "el", "los", "las", "y", "es", "una", "por", "para", "con", "se", "lo", "del", "al",
            "pero", "muy", "está", "están", "yo", "usted", "mañana", "hay", "como",
        ],
    ),
    (
        "pt",
        &[
            "os", "as", "e", "é", "um", "uma", "em", "com", "não", "do", "da", "dos", "das",
            "você", "nós", "está", "muito", "mas", "amanhã", "obrigado", "isso",
        ],
    ),
];

/// 拉丁字母的文字按虚词猜是哪种语言：每种语言命中的虚词数，最多的那个。
pub fn latin_votes(text: &str) -> Vec<(&'static str, usize)> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphabetic() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    STOPWORDS
        .iter()
        .map(|(code, list)| (*code, words.iter().filter(|w| list.contains(w)).count()))
        .collect()
}

fn guess_latin(text: &str) -> &'static str {
    let votes = latin_votes(text);
    let best = votes.iter().max_by_key(|(_, n)| *n).copied();
    match best {
        Some((code, n)) if n > 0 => {
            // 平票时偏向英文
            let en = votes.iter().find(|(c, _)| *c == "en").map_or(0, |v| v.1);
            if en == n {
                "en"
            } else {
                code
            }
        }
        _ => "en",
    }
}

/// 只有简体才这样写的常用字、只有繁体才这样写的常用字（一一对应，各取最常见的一些）。
const SIMPLIFIED_ONLY: &str = "们这个来说时会为发点对与学国们过还没开关后东见长现应该样让给经问题两门间话车认识边买卖电脑网页条进运动内实际从华语书亲爱钱头写读听双币";
const TRADITIONAL_ONLY: &str = "們這個來說時會為發點對與學國們過還沒開關後東見長現應該樣讓給經問題兩門間話車認識邊買賣電腦網頁條進運動內實際從華語書親愛錢頭寫讀聽雙幣";

/// 看文字是简体还是繁体（两种都没有标志字时 `None`）。
pub fn chinese_script(text: &str) -> Option<Script> {
    let simp = text
        .chars()
        .filter(|c| SIMPLIFIED_ONLY.contains(*c))
        .count();
    let trad = text
        .chars()
        .filter(|c| TRADITIONAL_ONLY.contains(*c))
        .count();
    if simp > trad {
        Some(Script::Simplified)
    } else if trad > simp {
        Some(Script::Traditional)
    } else {
        None
    }
}

/// 判断一段文字是什么语言。中英混说（「帮我 review 一下这个 PR」）算中文。
pub fn detect(text: &str) -> Detected {
    let p = Profile::of(text);
    let kana = p.kana as f64;
    if p.kana >= 2 && kana >= 0.1 * (p.han as f64 + kana) {
        return Detected::Japanese;
    }
    let total = p.units();
    if p.hangul >= 2 && p.hangul as f64 * 0.85 >= 0.3 * total {
        return Detected::Korean;
    }
    let latin = p.latin_words as f64 * 1.5;
    let han = p.han as f64;
    if p.han >= 2 && han >= 0.25 * (han + latin) {
        return Detected::Chinese(chinese_script(text));
    }
    if p.latin_words == 0 && p.han >= 1 {
        return Detected::Chinese(chinese_script(text));
    }
    if p.cyrillic_words > p.latin_words {
        return Detected::Cyrillic;
    }
    if p.latin_words > 0 {
        return Detected::Latin(guess_latin(text));
    }
    if p.hangul > 0 {
        return Detected::Korean;
    }
    Detected::Unknown
}

impl Detected {
    /// 存进历史的代码。
    pub fn code(self) -> &'static str {
        match self {
            Detected::Chinese(Some(Script::Traditional)) => "zh-Hant",
            Detected::Chinese(_) => "zh-Hans",
            Detected::Japanese => "ja",
            Detected::Korean => "ko",
            Detected::Latin(code) => code,
            Detected::Cyrillic => "ru",
            Detected::Unknown => "und",
        }
    }

    pub fn is_chinese(self) -> bool {
        matches!(self, Detected::Chinese(_))
    }
}

/// 这段话是不是已经是目标语言（是就不用翻译，只做校正）。自己填的语言名永远算「不是」。
pub fn already_in(detected: Detected, target: &Target) -> bool {
    let Some(lang) = target.language else {
        return false;
    };
    match (detected, lang.family) {
        (Detected::Chinese(script), Family::Chinese(want)) => script.is_none_or(|s| s == want),
        (Detected::Japanese, Family::Japanese) => true,
        (Detected::Korean, Family::Korean) => true,
        (Detected::Cyrillic, Family::Cyrillic) => true,
        (Detected::Latin(code), Family::Latin) => code == lang.code,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_targets() {
        assert_eq!(Target::parse("en").unwrap().code(), Some("en"));
        assert_eq!(Target::parse("EN").unwrap().code(), Some("en"));
        assert_eq!(Target::parse("英语").unwrap().code(), Some("en"));
        assert_eq!(Target::parse(" Japanese ").unwrap().code(), Some("ja"));
        assert_eq!(Target::parse("zh-Hant").unwrap().code(), Some("zh-Hant"));
        let thai = Target::parse("泰语").unwrap();
        assert_eq!(thai.code(), None);
        assert_eq!(thai.name, "泰语");
        assert!(Target::parse("  ").is_none());
    }

    #[test]
    fn counts_units() {
        let p = Profile::of("帮我 review 一下这个 PR，跑 3 次 gpt-4o");
        assert_eq!(p.han, 8);
        assert_eq!(p.latin_words, 3);
        assert_eq!(p.numbers, 1);
        assert!((units("我们后天下午三点开会") - 10.0).abs() < 1e-9);
        assert!((units("We will meet at three") - 7.5).abs() < 1e-9);
        assert_eq!(Profile::of("don't").latin_words, 1);
    }

    #[test]
    fn detects_languages() {
        assert_eq!(
            detect("我们明天下午三点开会"),
            Detected::Chinese(Some(Script::Simplified))
        );
        assert_eq!(
            detect("帮我 review 一下这个 PR"),
            Detected::Chinese(Some(Script::Simplified))
        );
        assert_eq!(
            detect("跑一下 unit test 看看 CI 过没过"),
            Detected::Chinese(Some(Script::Simplified))
        );
        assert_eq!(
            detect("我們明天開會"),
            Detected::Chinese(Some(Script::Traditional))
        );
        assert_eq!(
            detect("Please send the report to 张三 today"),
            Detected::Latin("en")
        );
        assert_eq!(detect("明日の会議は三時からです"), Detected::Japanese);
        assert_eq!(detect("내일 회의는 세 시입니다"), Detected::Korean);
        assert_eq!(
            detect("Je ne sais pas si c'est possible"),
            Detected::Latin("fr")
        );
        assert_eq!(detect("Ich weiß nicht, ob das geht"), Detected::Latin("de"));
        assert_eq!(detect("unit test"), Detected::Latin("en"));
        assert_eq!(detect("Привет, как дела"), Detected::Cyrillic);
        assert_eq!(detect("123 456"), Detected::Unknown);
        assert_eq!(detect("好"), Detected::Chinese(None));
    }

    #[test]
    fn knows_when_no_translation_is_needed() {
        let en = Target::parse("en").unwrap();
        let fr = Target::parse("fr").unwrap();
        let hans = Target::parse("zh-Hans").unwrap();
        let hant = Target::parse("zh-Hant").unwrap();
        assert!(already_in(detect("Let's meet tomorrow at three"), &en));
        assert!(!already_in(detect("Let's meet tomorrow at three"), &fr));
        assert!(!already_in(detect("我们明天开会"), &en));
        assert!(already_in(detect("我们明天开会"), &hans));
        assert!(!already_in(detect("我们明天开会"), &hant));
        assert!(already_in(detect("我們明天開會"), &hant));
        // 看不出简繁的，两种都算
        assert!(already_in(detect("好的"), &hant));
        assert!(!already_in(
            detect("hello"),
            &Target::parse("泰语").unwrap()
        ));
    }
}
