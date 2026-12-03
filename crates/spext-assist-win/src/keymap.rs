//! 键码换算和几个纯函数（任何平台都能编译、能单测）。
//!
//! Windows 的虚拟键码（`VK_*`）→ 控制器的 [`Key`]；合成按键的标记；接受键 → 要补发的键；磅 → 像素。

use spext_core::autocomplete::assist::{Binding, Key};

/// 我们自己合成的按键在 `dwExtraInfo` 里带的标记（"SPEX"）。
pub const MARK: usize = 0x5350_4558;
/// enigo 合成的按键默认带的标记（Handy 粘贴识别结果用 enigo，见 enigo 0.6 的 `EVENT_MARKER`）。
pub const ENIGO_MARK: usize = 100;

/// 这个按键是我们（或本进程的 Handy）合成的。
pub fn is_synthetic(extra: usize) -> bool {
    extra == MARK || extra == ENIGO_MARK
}

pub const VK_BACK: u32 = 0x08;
pub const VK_TAB: u32 = 0x09;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_SHIFT: u32 = 0x10;
pub const VK_CONTROL: u32 = 0x11;
pub const VK_MENU: u32 = 0x12;
pub const VK_CAPITAL: u32 = 0x14;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_SPACE: u32 = 0x20;
pub const VK_PRIOR: u32 = 0x21;
pub const VK_NEXT: u32 = 0x22;
pub const VK_END: u32 = 0x23;
pub const VK_HOME: u32 = 0x24;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_DELETE: u32 = 0x2E;
pub const VK_LWIN: u32 = 0x5B;
pub const VK_RWIN: u32 = 0x5C;
pub const VK_NUMLOCK: u32 = 0x90;
pub const VK_SCROLL: u32 = 0x91;
pub const VK_PROCESSKEY: u32 = 0xE5;
pub const VK_PACKET: u32 = 0xE7;

/// 只是修饰键或锁定键：不交给控制器（否则按 Shift 打大写字母时灰字会被当成「不是在打字」收起）。
pub fn is_modifier(vk: u32) -> bool {
    matches!(
        vk,
        VK_SHIFT | VK_CONTROL | VK_MENU | 0xA0
            ..=0xA5 // 左右 Shift / Ctrl / Alt
            | VK_LWIN
            | VK_RWIN
            | VK_CAPITAL
            | VK_NUMLOCK
            | VK_SCROLL
    )
}

/// 虚拟键码 → 控制器的按键种类。
pub fn key_of(vk: u32) -> Key {
    match vk {
        VK_TAB => Key::Tab,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_ESCAPE => Key::Escape,
        VK_RETURN => Key::Return,
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::ForwardDelete,
        VK_SPACE => Key::Space,
        0x41..=0x5A => Key::Letter,
        // 输入法正在处理的键（钩子一般看到原来的键码，这个少见）：按字母算，组字推断更保守
        VK_PROCESSKEY => Key::Letter,
        0x30..=0x39 | 0x60..=0x69 => Key::Digit,
        // 小键盘的 * + 分隔 - . /、OEM 标点、102 键、别的程序合成的 Unicode 字符
        0x6A..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 | VK_PACKET => Key::Punct,
        _ => Key::Other,
    }
}

/// 字母、数字、空格打出的字（拿不准的返回 `None`：控制器只用它判断「是不是照着灰字在打」）。
/// 不用 `ToUnicode`：它会改掉键盘的死键状态，在钩子里调会让用户的 `^` + `e` 打不出 `ê`。
pub fn char_of(vk: u32, shift: bool, caps: bool) -> Option<char> {
    match vk {
        0x41..=0x5A => {
            let c = char::from_u32(vk)?;
            Some(if shift ^ caps {
                c
            } else {
                c.to_ascii_lowercase()
            })
        }
        0x30..=0x39 if !shift => char::from_u32(vk),
        0x60..=0x69 => char::from_u32(vk - 0x60 + 0x30),
        VK_SPACE => Some(' '),
        _ => None,
    }
}

/// 补发一个接受键要按的键：（虚拟键码，要 Alt，要 Ctrl）。
pub fn binding_keys(b: Binding) -> Option<(u32, bool, bool)> {
    match b {
        Binding::Tab => Some((VK_TAB, false, false)),
        Binding::RightArrow => Some((VK_RIGHT, false, false)),
        Binding::AltRight => Some((VK_RIGHT, true, false)),
        Binding::CmdRight => Some((VK_RIGHT, false, true)),
        Binding::Off => None,
    }
}

/// 方向键、Home / End、Delete 等「扩展键」：合成时要带 `KEYEVENTF_EXTENDEDKEY`，否则会被当成小键盘的键。
pub fn is_extended(vk: u32) -> bool {
    matches!(
        vk,
        VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_DELETE
    )
}

/// 磅 → 像素（`dpi` 是光标所在显示器的 DPI，96 是 100%）。
pub fn pt_to_px(pt: f64, dpi: u32) -> f64 {
    pt * f64::from(dpi.max(48)) / 72.0
}

/// 写入时按 UTF-16 单元拆成按键；`\r\n` 和 `\n` 换成回车键，`\r` 单独出现也算换行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stroke {
    Unit(u16),
    Enter,
}

pub fn strokes(text: &str) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(Stroke::Enter);
            }
            '\n' => out.push(Stroke::Enter),
            _ => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push(Stroke::Unit(*u));
                }
            }
        }
    }
    out
}

/// 键盘布局（`HKL` 的低 16 位是语言）是中文、日文或韩文。
pub fn is_cjk_lang(langid: u16) -> bool {
    matches!(langid & 0x3FF, 0x04 | 0x11 | 0x12)
}

/// `IMC_GETCONVERSIONMODE` 的结果里「本地语言」位（`IME_CMODE_NATIVE`）。
pub const IME_CMODE_NATIVE: u32 = 0x1;

/// 中日韩输入法是不是在「会组字」的状态：输入法开着、转换模式是本地语言。问不到（`None`）时按开着算。
pub fn ime_composes(langid: u16, open: Option<bool>, conversion: Option<u32>) -> bool {
    if !is_cjk_lang(langid) {
        return false;
    }
    if open == Some(false) {
        return false;
    }
    match conversion {
        Some(m) => m & IME_CMODE_NATIVE != 0,
        None => true,
    }
}

/// UIA 的 `GetBoundingRectangles` 是 `[x, y, w, h, x, y, w, h, …]`。
pub fn rects_from(vals: &[f64]) -> Vec<[f64; 4]> {
    (0..vals.len() / 4)
        .map(|i| {
            [
                vals[4 * i],
                vals[4 * i + 1],
                vals[4 * i + 2],
                vals[4 * i + 3],
            ]
        })
        .collect()
}

/// 光标后到这一行结束（交给引擎判断「光标在一行中间」）。
pub fn line_rest(after: &str) -> String {
    after
        .split(['\r', '\n'])
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(key_of(0x09), Key::Tab);
        assert_eq!(key_of(0x41), Key::Letter);
        assert_eq!(key_of(0x5A), Key::Letter);
        assert_eq!(key_of(0x35), Key::Digit);
        assert_eq!(key_of(0x63), Key::Digit);
        assert_eq!(key_of(0xBE), Key::Punct);
        assert_eq!(key_of(VK_PACKET), Key::Punct);
        assert_eq!(key_of(VK_BACK), Key::Backspace);
        assert_eq!(key_of(VK_DELETE), Key::ForwardDelete);
        assert_eq!(key_of(0x70), Key::Other); // F1
        for m in [0x10, 0x11, 0x12, 0xA0, 0xA5, 0x5B, 0x14] {
            assert!(is_modifier(m));
        }
        assert!(!is_modifier(0x41));
    }

    #[test]
    fn chars() {
        assert_eq!(char_of(0x41, false, false), Some('a'));
        assert_eq!(char_of(0x41, true, false), Some('A'));
        assert_eq!(char_of(0x41, false, true), Some('A'));
        assert_eq!(char_of(0x41, true, true), Some('a'));
        assert_eq!(char_of(0x31, false, false), Some('1'));
        assert_eq!(char_of(0x31, true, false), None);
        assert_eq!(char_of(0x61, false, false), Some('1'));
        assert_eq!(char_of(VK_SPACE, true, false), Some(' '));
        assert_eq!(char_of(0xBE, false, false), None);
    }

    #[test]
    fn markers() {
        assert!(is_synthetic(MARK));
        assert!(is_synthetic(ENIGO_MARK));
        assert!(!is_synthetic(0));
    }

    #[test]
    fn bindings() {
        assert_eq!(binding_keys(Binding::Tab), Some((VK_TAB, false, false)));
        assert_eq!(
            binding_keys(Binding::AltRight),
            Some((VK_RIGHT, true, false))
        );
        assert_eq!(
            binding_keys(Binding::CmdRight),
            Some((VK_RIGHT, false, true))
        );
        assert_eq!(binding_keys(Binding::Off), None);
        assert!(is_extended(VK_RIGHT) && !is_extended(VK_TAB));
    }

    #[test]
    fn dpi() {
        assert_eq!(pt_to_px(12.0, 96), 16.0);
        assert_eq!(pt_to_px(12.0, 192), 32.0);
    }

    #[test]
    fn stroke_split() {
        assert_eq!(
            strokes("a你\r\nb\n😀"),
            vec![
                Stroke::Unit('a' as u16),
                Stroke::Unit(0x4F60),
                Stroke::Enter,
                Stroke::Unit('b' as u16),
                Stroke::Enter,
                Stroke::Unit(0xD83D),
                Stroke::Unit(0xDE00),
            ]
        );
    }

    #[test]
    fn ime_state() {
        assert!(
            is_cjk_lang(0x0804)
                && is_cjk_lang(0x0404)
                && is_cjk_lang(0x0411)
                && is_cjk_lang(0x0412)
        );
        assert!(!is_cjk_lang(0x0409));
        assert!(!ime_composes(0x0409, None, None));
        assert!(ime_composes(0x0804, None, None));
        assert!(!ime_composes(0x0804, Some(false), Some(1)));
        assert!(!ime_composes(0x0804, Some(true), Some(0)));
        assert!(ime_composes(0x0804, Some(true), Some(0x1 | 0x8)));
    }

    #[test]
    fn rect_and_line() {
        assert_eq!(
            rects_from(&[1.0, 2.0, 3.0, 4.0, 5.0]),
            vec![[1.0, 2.0, 3.0, 4.0]]
        );
        assert_eq!(line_rest("abc\r\ndef"), "abc");
        assert_eq!(line_rest(""), "");
    }
}
