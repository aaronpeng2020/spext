//! 和系统接口无关的纯逻辑，可以在没有任何权限的情况下用 `cargo test` 验证。

/// 屏幕上的矩形。`Ax` 坐标系：原点在主屏左上角，y 向下（辅助功能接口、CGWindowList 用的）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// 光标位置是怎么拿到的，按可信度从高到低。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretSource {
    /// AXBoundsForRange(光标处, 长度 0) 直接给了有效矩形
    ZeroLengthRange,
    /// 长度 0 拿不到，取光标前一个字符的矩形，用它的右边缘
    PrevChar,
    /// 光标在开头，取光标后一个字符的矩形，用它的左边缘
    NextChar,
    /// 都拿不到，只能放在输入框左下角（位置不准，只适合提示）
    ElementFrame,
}

/// 光标矩形是否可信：有的应用对长度 0 的范围返回 (0,0,0,0) 或高度为 0 的矩形。
pub fn rect_usable(r: &Rect) -> bool {
    r.h > 1.0 && r.w >= 0.0 && !(r.x == 0.0 && r.y == 0.0) && r.x.is_finite() && r.y.is_finite()
}

/// 依次尝试几种取法，返回光标矩形（宽度 0 的竖线）和来源。
pub fn pick_caret(
    zero: Option<Rect>,
    prev: Option<Rect>,
    next: Option<Rect>,
    element: Option<Rect>,
) -> Option<(Rect, CaretSource)> {
    if let Some(r) = zero.filter(rect_usable) {
        return Some((Rect { w: 0.0, ..r }, CaretSource::ZeroLengthRange));
    }
    if let Some(r) = prev.filter(rect_usable) {
        return Some((Rect { x: r.x + r.w, w: 0.0, ..r }, CaretSource::PrevChar));
    }
    if let Some(r) = next.filter(rect_usable) {
        return Some((Rect { w: 0.0, ..r }, CaretSource::NextChar));
    }
    if let Some(r) = element.filter(|r| r.w > 0.0 && r.h > 0.0) {
        // 单行框放在框内左侧居中的位置，多行框放在左下角一行高的地方
        let line = r.h.min(22.0);
        return Some((Rect { x: r.x + 4.0, y: r.y + r.h - line, w: 0.0, h: line }, CaretSource::ElementFrame));
    }
    None
}

/// 把 Ax 坐标（左上原点）的光标矩形换成 AppKit 窗口坐标（左下原点）。
/// `primary_h` 是主屏高度（AppKit 里 y=0 是主屏底边）。返回灰字窗口左下角。
pub fn ax_to_appkit_origin(caret: &Rect, primary_h: f64, panel_h: f64) -> (f64, f64) {
    // 灰字窗口的垂直中线对齐光标的垂直中线
    let caret_mid_ax = caret.y + caret.h / 2.0;
    let mid_appkit = primary_h - caret_mid_ax;
    (caret.x, mid_appkit - panel_h / 2.0)
}

/// 灰字字号：按光标高度估，夹在 11～28 之间。
pub fn font_size_for_caret(h: f64) -> f64 {
    (h * 0.78).clamp(11.0, 28.0)
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x9fff | 0xf900..=0xfaff | 0x3000..=0x303f | 0xff00..=0xffef)
}

/// 「字数」：一个汉字算 1，一个英文词 / 数字串算 1，标点和空格不算。和评测脚本的算法一致。
pub fn units(s: &str) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            if !in_word {
                n += 1;
                in_word = true;
            }
        } else {
            in_word = false;
            if is_cjk(c) && c.is_alphanumeric() {
                n += 1;
            }
        }
    }
    n
}

/// 整理模型输出，得到要显示的灰字：
/// - 只取第一行；
/// - 去掉和光标前文字重复的开头（模型有时会把前文最后几个字再写一遍）；
/// - 前文以空格结尾时去掉联想开头的空格；
/// - 最多 `max_units` 个字，尽量在标点处断开；
/// - 全是空白返回 None。
pub fn clean_suggestion(before: &str, raw: &str, max_units: usize) -> Option<String> {
    let mut s: String = raw.split('\n').next().unwrap_or("").to_string();
    s = s.trim_end().to_string();
    // 去重：前文的后缀 == 联想的前缀（至少 2 个字符才算）
    let bchars: Vec<char> = before.chars().collect();
    let schars: Vec<char> = s.chars().collect();
    let maxk = bchars.len().min(schars.len());
    for k in (2..=maxk).rev() {
        if bchars[bchars.len() - k..] == schars[..k] {
            s = schars[k..].iter().collect();
            break;
        }
    }
    if before.ends_with(' ') || before.is_empty() || before.ends_with('\n') {
        s = s.trim_start().to_string();
    }
    // 截断到 max_units 个字
    let mut out = String::new();
    let mut last_punct_cut: Option<usize> = None;
    for c in s.chars() {
        let next = format!("{out}{c}");
        if units(&next) > max_units {
            break;
        }
        out = next;
        if "，。！？；,.!?;：:".contains(c) {
            last_punct_cut = Some(out.len());
        }
    }
    // 句末标点之后的半截不要；如果截断发生在句中，就退回到最后一个标点
    if out.chars().count() < s.chars().count() {
        if let Some(cut) = last_punct_cut {
            if units(&out[..cut]) >= 3 {
                out.truncate(cut);
            }
        }
    }
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// 用户继续打的字和灰字开头一致时，灰字跟着缩短（不用重新请求模型）。
/// 返回剩下的灰字；对不上返回 None（要隐藏灰字、重新请求）。
#[allow(dead_code)] // 原型里没接上，见 README「已知限制」
pub fn advance_suggestion(suggestion: &str, typed: &str) -> Option<String> {
    suggestion.strip_prefix(typed).filter(|rest| !rest.is_empty()).map(|s| s.to_string())
}

/// 按词接受：取联想开头的一个「词」。英文按空格分；中文没有分词器时按标点或最多 2 个汉字切
/// （正式版要接分词，比如 jieba-rs，这里只是占位）。
#[allow(dead_code)]
pub fn first_word(s: &str) -> &str {
    let mut end = 0;
    let mut cjk = 0;
    let mut seen_word = false;
    for (i, c) in s.char_indices() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            if cjk > 0 {
                break;
            }
            seen_word = true;
        } else if c == ' ' {
            if seen_word {
                return &s[..i + 1];
            }
        } else if is_cjk(c) && c.is_alphanumeric() {
            if seen_word {
                break;
            }
            cjk += 1;
            if cjk > 2 {
                break;
            }
        } else {
            // 标点：连同标点一起接受
            end = i + c.len_utf8();
            break;
        }
        end = i + c.len_utf8();
    }
    &s[..end]
}

/// 输入法组字状态的启发式判断（见 README「输入法组字」）。
///
/// 当前输入源是中日韩输入法时，字母键先进入输入法的组字区（拼音还没上屏），
/// 直到按下空格、数字、回车、标点、Esc 等「上屏 / 取消」键。这段时间不触发联想。
#[derive(Default, Debug)]
pub struct CompositionTracker {
    pending: bool,
}

/// 用到的几个 macOS 虚拟键码（kVK_*）。
pub mod keycode {
    pub const TAB: i64 = 48;
    pub const SPACE: i64 = 49;
    pub const RETURN: i64 = 36;
    pub const ESCAPE: i64 = 53;
    pub const DELETE: i64 = 51;
    pub const KEYPAD_ENTER: i64 = 76;
    /// 字母键 a～z 的键码（ANSI 布局）
    pub const LETTERS: [i64; 26] = [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
    /// 数字行 1～0
    pub const DIGITS: [i64; 10] = [18, 19, 20, 21, 23, 22, 26, 28, 25, 29];
}

impl CompositionTracker {
    /// 每次按键调用。`ime_active`：当前输入源是不是中日韩输入法；`modifiers`：是否按着 ⌘ / ⌃ / ⌥。
    pub fn on_key(&mut self, code: i64, ime_active: bool, modifiers: bool) {
        if !ime_active || modifiers {
            self.pending = false;
            return;
        }
        if keycode::LETTERS.contains(&code) {
            self.pending = true;
        } else if keycode::DIGITS.contains(&code)
            || [keycode::SPACE, keycode::RETURN, keycode::KEYPAD_ENTER, keycode::ESCAPE].contains(&code)
        {
            self.pending = false;
        } else if code == keycode::DELETE {
            // 组字时删除键删的是拼音字母，组字区删空了也就结束了，但我们不知道还剩几个字母，保守地保持 pending
        } else {
            // 标点键（，。？等）在中文输入法里会先把候选上屏再输出标点
            self.pending = false;
        }
    }

    pub fn reset(&mut self) {
        self.pending = false;
    }

    pub fn composing(&self) -> bool {
        self.pending
    }
}

/// 输入源 ID 是否是中日韩输入法（而不是键盘布局）。
/// 系统自带的：com.apple.inputmethod.SCIM.ITABC（简体拼音）、com.apple.inputmethod.TCIM.*（繁体）、
/// com.apple.inputmethod.Kotoeri.*（日文）、com.apple.inputmethod.Korean.*；第三方：搜狗 com.sogou.inputmethod.*、
/// 微信输入法 com.tencent.inputmethod.wetype.* 等。键盘布局是 com.apple.keylayout.*。
pub fn is_cjk_input_source(source_type: &str, source_id: &str) -> bool {
    // TIS 的 kTISPropertyInputSourceType：TISTypeKeyboardInputMode / TISTypeKeyboardInputMethodModeEnabled 是输入法
    if source_type.contains("InputMode") || source_type.contains("InputMethod") {
        return true;
    }
    let id = source_id.to_ascii_lowercase();
    !id.starts_with("com.apple.keylayout.") && (id.contains("inputmethod") || id.contains("pinyin") || id.contains("wubi"))
}

/// 什么时候不出联想。
#[derive(Debug, PartialEq, Eq)]
pub enum Skip {
    SecureInput,
    PasswordField,
    Composing,
    HasSelection,
    NoTextField,
    CaretNotAtEnd,
}

/// 角色 / 子角色判断：密码框（AXSecureTextField）不读；只在文本类元素上工作。
pub fn classify_element(role: &str, subrole: &str) -> Result<(), Skip> {
    if subrole == "AXSecureTextField" || role == "AXSecureTextField" {
        return Err(Skip::PasswordField);
    }
    match role {
        "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" => Ok(()),
        _ => Err(Skip::NoTextField),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_fallbacks() {
        let zero = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        let prev = Rect { x: 100.0, y: 200.0, w: 14.0, h: 18.0 };
        let (r, src) = pick_caret(Some(zero), Some(prev), None, None).unwrap();
        assert_eq!(src, CaretSource::PrevChar);
        assert_eq!(r.x, 114.0);
        let el = Rect { x: 10.0, y: 20.0, w: 300.0, h: 30.0 };
        let (r, src) = pick_caret(None, None, None, Some(el)).unwrap();
        assert_eq!(src, CaretSource::ElementFrame);
        assert_eq!(r.y, 28.0);
        assert!(pick_caret(None, None, None, None).is_none());
    }

    #[test]
    fn coordinate_flip() {
        // 主屏高 1000，光标在 Ax 坐标 (50, 100) 高 20：中线 y=110，AppKit 里是 890
        let (x, y) = ax_to_appkit_origin(&Rect { x: 50.0, y: 100.0, w: 0.0, h: 20.0 }, 1000.0, 24.0);
        assert_eq!((x, y), (50.0, 878.0));
    }

    #[test]
    fn unit_counting() {
        assert_eq!(units("你好 world 123，"), 4);
        assert_eq!(units("PR 提上去了"), 5);
    }

    #[test]
    fn cleaning() {
        assert_eq!(clean_suggestion("今天天气", "天气很好，适合出门\n第二行", 20).as_deref(), Some("很好，适合出门"));
        assert_eq!(clean_suggestion("hello ", " world", 20).as_deref(), Some("world"));
        assert_eq!(clean_suggestion("a", "   \n", 20), None);
        // 截断在句中时退回到最后一个标点
        assert_eq!(clean_suggestion("", "我晚上回去看一下，再回复你好不好", 10).as_deref(), Some("我晚上回去看一下，"));
    }

    #[test]
    fn advance() {
        assert_eq!(advance_suggestion("一下再说", "一下").as_deref(), Some("再说"));
        assert_eq!(advance_suggestion("一下", "一下"), None);
        assert_eq!(advance_suggestion("一下", "两"), None);
    }

    #[test]
    fn word_accept() {
        assert_eq!(first_word("review 一下"), "review ");
        assert_eq!(first_word("时区设置的问题"), "时区");
        assert_eq!(first_word("，其他"), "，");
        assert_eq!(first_word("PR"), "PR");
    }

    #[test]
    fn composition() {
        use keycode::*;
        let mut t = CompositionTracker::default();
        t.on_key(LETTERS[13], true, false); // n
        t.on_key(LETTERS[8], true, false); // i
        assert!(t.composing());
        t.on_key(SPACE, true, false); // 空格上屏
        assert!(!t.composing());
        t.on_key(LETTERS[0], true, false);
        t.on_key(DIGITS[1], true, false); // 选第 2 个候选
        assert!(!t.composing());
        t.on_key(LETTERS[0], false, false); // 英文布局下字母直接上屏
        assert!(!t.composing());
    }

    #[test]
    fn input_sources() {
        assert!(is_cjk_input_source("TISTypeKeyboardInputMode", "com.apple.inputmethod.SCIM.ITABC"));
        assert!(!is_cjk_input_source("TISTypeKeyboardLayout", "com.apple.keylayout.ABC"));
        assert!(is_cjk_input_source("", "com.sogou.inputmethod.sogou.pinyin"));
    }

    #[test]
    fn elements() {
        assert_eq!(classify_element("AXTextField", "AXSecureTextField"), Err(Skip::PasswordField));
        assert_eq!(classify_element("AXButton", ""), Err(Skip::NoTextField));
        assert!(classify_element("AXTextArea", "").is_ok());
    }
}
