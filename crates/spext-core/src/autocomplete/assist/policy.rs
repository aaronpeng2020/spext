//! 什么时候不工作：录音、安全输入、自己的窗口、密码管理器和系统授权弹窗、终端和代码编辑器、用户的黑名单、
//! 密码框、不是输入框、有选区、输入法正在组字、拿不到光标。检查顺序见 [`check_app`] 和 [`check_field`]，
//! 第一个不通过的就是诊断面板里的「不显示的原因」。
//!
//! 应用按标识匹配：macOS 是 bundle id，Windows（工作包 3）是可执行文件名（小写，带 `.exe`）。

use super::keys::{Key, KeyEvent};
use super::{AppInfo, Field, FieldKind};
use serde::Serialize;

/// 不显示的原因（我们这一层的；引擎的原因见 `HideReason`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    /// 正在录音
    Recording,
    /// 有应用开了安全输入
    SecureInput,
    /// SPEXT 自己的窗口
    OwnApp,
    /// 永远不工作的应用（密码管理器、系统授权弹窗）
    Sensitive,
    /// 终端和代码编辑器（设置里没打开）
    DevApp,
    /// 用户的黑名单
    Blocked,
    /// 拿不到前台应用或焦点元素
    NoFocus,
    /// 密码框
    Password,
    /// 焦点不在文字输入框里
    NotTextField,
    /// 有选中的文字
    Selection,
    /// 输入法正在组字
    Composing,
    /// 拿不到光标位置
    NoCaret,
    /// 读输入框失败（超时、应用不支持）
    ReadFailed,
    /// 前台是权限更高的窗口（Windows：以管理员身份运行），读不到、拦不到、写不进
    Elevated,
}

impl Skip {
    pub fn code(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::SecureInput => "secure_input",
            Self::OwnApp => "own_app",
            Self::Sensitive => "sensitive_app",
            Self::DevApp => "dev_app",
            Self::Blocked => "blocked_app",
            Self::NoFocus => "no_focus",
            Self::Password => "password",
            Self::NotTextField => "not_text_field",
            Self::Selection => "selection",
            Self::Composing => "composing",
            Self::NoCaret => "no_caret",
            Self::ReadFailed => "read_failed",
            Self::Elevated => "elevated",
        }
    }
}

/// 应用相关的设置。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppPolicy {
    /// 在终端和代码编辑器里也工作（默认关）
    pub dev_apps: bool,
    /// 用户的黑名单（应用标识，不分大小写）
    pub blocked: Vec<String>,
}

/// 永远不工作的应用：密码管理器、系统的授权弹窗和登录窗口、钥匙串。按前缀匹配（不分大小写）。
pub const SENSITIVE_APPS: &[&str] = &[
    // macOS 系统
    "com.apple.securityagent",
    "com.apple.loginwindow",
    "com.apple.keychainaccess",
    "com.apple.passwords",
    "com.apple.systempreferences.passwords",
    // 密码管理器
    "com.1password.",
    "com.agilebits.",
    "com.bitwarden.",
    "com.lastpass.",
    "com.dashlane.",
    "in.sinew.enpass",
    "com.keepassxc.",
    "org.keepassxc.",
    "com.nordpass.",
    "me.proton.pass",
    // Windows（工作包 3）
    "1password.exe",
    "bitwarden.exe",
    "keepassxc.exe",
    "keepass.exe",
    "lastpass.exe",
    "consent.exe",
    "credentialuibroker.exe",
    "logonui.exe",
];

/// 终端和代码编辑器：Tab 在这里有别的用处（补全、缩进）。按前缀匹配（不分大小写）。
pub const DEV_APPS: &[&str] = &[
    // macOS 终端
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "dev.warp.warp",
    "net.kovidgoyal.kitty",
    "com.github.wez.wezterm",
    "org.alacritty",
    "io.alacritty",
    "co.zeit.hyper",
    "com.termius",
    // macOS 代码编辑器
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92", // Cursor
    "com.exafunction.windsurf",
    "dev.zed.zed",
    "com.apple.dt.xcode",
    "com.sublimetext.",
    "com.jetbrains.",
    "com.google.android.studio",
    "com.panic.nova",
    "com.barebones.bbedit",
    "org.vim.macvim",
    "com.qvacua.vimr",
    "org.gnu.emacs",
    "com.vscodium",
    // Windows（工作包 3）
    "windowsterminal.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "code.exe",
    "code - insiders.exe",
    "cursor.exe",
    "windsurf.exe",
    "devenv.exe",
    "sublime_text.exe",
    "notepad++.exe",
    "idea64.exe",
    "pycharm64.exe",
    "webstorm64.exe",
    "goland64.exe",
    "clion64.exe",
    "rider64.exe",
    "studio64.exe",
];

fn matches_any(id: &str, list: &[&str]) -> bool {
    let id = id.to_ascii_lowercase();
    !id.is_empty() && list.iter().any(|p| id.starts_with(p))
}

/// 应用是不是终端或代码编辑器。
pub fn is_dev_app(id: &str) -> bool {
    matches_any(id, DEV_APPS)
}

/// 应用是不是永远不工作的那类。
pub fn is_sensitive_app(id: &str) -> bool {
    matches_any(id, SENSITIVE_APPS)
}

/// 应用层面的检查（读输入框之前做：黑名单里的应用连文字都不读）。
pub fn check_app(app: &AppInfo, own_pid: i64, policy: &AppPolicy) -> Result<(), Skip> {
    if app.pid == own_pid && own_pid != 0 {
        return Err(Skip::OwnApp);
    }
    if is_sensitive_app(&app.id) {
        return Err(Skip::Sensitive);
    }
    if !policy.dev_apps && is_dev_app(&app.id) {
        return Err(Skip::DevApp);
    }
    let id = app.id.trim();
    if !id.is_empty()
        && policy
            .blocked
            .iter()
            .any(|b| b.trim().eq_ignore_ascii_case(id))
    {
        return Err(Skip::Blocked);
    }
    Ok(())
}

/// 输入框层面的检查。`composing_by_keys` 是按键序列推断的组字状态（[`CompositionTracker`]）。
pub fn check_field(field: &Field, composing_by_keys: bool) -> Result<(), Skip> {
    match field.kind {
        FieldKind::Password => return Err(Skip::Password),
        FieldKind::Other => return Err(Skip::NotTextField),
        FieldKind::Text => {}
    }
    if field.selection_len > 0 {
        return Err(Skip::Selection);
    }
    if composing(field, composing_by_keys) {
        return Err(Skip::Composing);
    }
    if field.caret.is_none() {
        return Err(Skip::NoCaret);
    }
    Ok(())
}

/// 组字：输入框报了组字区就信它（原生控件的 `AXTextInputMarkedRange` 是准的）；没报（浏览器、Electron）
/// 才用按键序列推断。
pub fn composing(field: &Field, composing_by_keys: bool) -> bool {
    match field.marked {
        Some(m) => m,
        None => composing_by_keys,
    }
}

/// 当前输入源。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputSource {
    /// 输入源 id（macOS：`com.apple.inputmethod.SCIM.ITABC` 之类）
    pub id: String,
    /// 是会组字的中日韩输入法（不是键盘布局）
    pub cjk: bool,
}

/// 输入源是不是会组字的中日韩输入法。`kind` 是 macOS 的 `kTISPropertyInputSourceType`（Windows 传空串）。
///
/// 系统自带的：`com.apple.inputmethod.SCIM.ITABC`（简体拼音）、`.TCIM.*`（繁体）、`.Kotoeri.*`（日文）、
/// `.Korean.*`；第三方：搜狗 `com.sogou.inputmethod.*`、微信输入法 `com.tencent.inputmethod.wetype.*`、
/// 百度、QQ 等。键盘布局是 `com.apple.keylayout.*`。
pub fn is_cjk_input_source(kind: &str, id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    if id.starts_with("com.apple.keylayout.") {
        return false;
    }
    // 系统自带的「ABC」等在输入法类型里也可能报 InputMode，但 id 是 keylayout，上面已经排除
    if kind.contains("InputMode") || kind.contains("InputMethod") {
        return true;
    }
    [
        "inputmethod",
        "pinyin",
        "wubi",
        "sogou",
        "baidu",
        "wetype",
        "rime",
        "squirrel",
        "kotoeri",
        "korean",
        "zhuyin",
        "cangjie",
    ]
    .iter()
    .any(|k| id.contains(k))
}

/// 按键序列推断「输入法正在组字」：中日韩输入法下，字母键先进入组字区（拼音还没上屏），
/// 直到空格、数字、回车、标点、Esc 这类上屏或取消的键。推断出错的后果只是少出联想。
#[derive(Debug, Default, Clone)]
pub struct CompositionTracker {
    pending: bool,
}

impl CompositionTracker {
    pub fn on_key(&mut self, ev: &KeyEvent, ime_cjk: bool) {
        if !ime_cjk || ev.mods.shortcut() {
            self.pending = false;
            return;
        }
        match ev.key {
            Key::Letter => self.pending = true,
            // 组字时退格删的是拼音字母，删到没有就结束了，但我们不知道还剩几个：保守地保持
            Key::Backspace => {}
            // 方向键在组字时移动的是候选，也保持
            Key::Left | Key::Right | Key::Up | Key::Down => {}
            _ => self.pending = false,
        }
    }

    pub fn reset(&mut self) {
        self.pending = false;
    }

    pub fn composing(&self) -> bool {
        self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autocomplete::assist::geometry::{Caret, CaretSource, Rect};
    use crate::autocomplete::assist::keys::Mods;

    fn app(id: &str, pid: i64) -> AppInfo {
        AppInfo {
            id: id.into(),
            name: id.into(),
            pid,
        }
    }

    fn field() -> Field {
        Field {
            kind: FieldKind::Text,
            before: "你好".into(),
            caret: Some(Caret {
                rect: Rect::new(10.0, 10.0, 0.0, 18.0),
                source: CaretSource::Exact,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn app_checks() {
        let p = AppPolicy::default();
        assert_eq!(check_app(&app("com.apple.Notes", 10), 99, &p), Ok(()));
        assert_eq!(
            check_app(&app("ai.spext.app", 99), 99, &p),
            Err(Skip::OwnApp)
        );
        assert_eq!(
            check_app(&app("com.apple.SecurityAgent", 10), 99, &p),
            Err(Skip::Sensitive)
        );
        assert_eq!(
            check_app(&app("com.1password.1password", 10), 99, &p),
            Err(Skip::Sensitive)
        );
        assert_eq!(
            check_app(&app("com.googlecode.iterm2", 10), 99, &p),
            Err(Skip::DevApp)
        );
        assert_eq!(
            check_app(&app("com.jetbrains.intellij", 10), 99, &p),
            Err(Skip::DevApp)
        );
        assert_eq!(check_app(&app("Code.exe", 10), 99, &p), Err(Skip::DevApp));
        // 打开「终端和代码编辑器」后放行，但密码管理器还是不行
        let open = AppPolicy {
            dev_apps: true,
            ..Default::default()
        };
        assert_eq!(check_app(&app("com.apple.Terminal", 10), 99, &open), Ok(()));
        assert_eq!(
            check_app(&app("com.bitwarden.desktop", 10), 99, &open),
            Err(Skip::Sensitive)
        );
        // 用户的黑名单不分大小写
        let blocked = AppPolicy {
            blocked: vec![" com.tencent.xinWeChat ".into()],
            ..Default::default()
        };
        assert_eq!(
            check_app(&app("com.tencent.xinwechat", 10), 99, &blocked),
            Err(Skip::Blocked)
        );
        // 没有标识的应用不会被空白的黑名单项误伤
        let empty = AppPolicy {
            blocked: vec!["".into()],
            ..Default::default()
        };
        assert_eq!(check_app(&app("", 10), 99, &empty), Ok(()));
        // 前缀不等于包含：com.apple.TerminalHelper 也算终端（前缀），别的应用里带 terminal 不算
        assert!(!is_dev_app("com.example.terminal-notes"));
    }

    #[test]
    fn field_checks() {
        assert_eq!(check_field(&field(), false), Ok(()));
        let pw = Field {
            kind: FieldKind::Password,
            ..field()
        };
        assert_eq!(check_field(&pw, false), Err(Skip::Password));
        let other = Field {
            kind: FieldKind::Other,
            ..field()
        };
        assert_eq!(check_field(&other, false), Err(Skip::NotTextField));
        let sel = Field {
            selection_len: 3,
            ..field()
        };
        assert_eq!(check_field(&sel, false), Err(Skip::Selection));
        let no_caret = Field {
            caret: None,
            ..field()
        };
        assert_eq!(check_field(&no_caret, false), Err(Skip::NoCaret));
    }

    #[test]
    fn composing_signal_priority() {
        // 输入框没报组字区：按键推断
        assert_eq!(check_field(&field(), true), Err(Skip::Composing));
        // 输入框报了「没有组字」：信输入框
        let native = Field {
            marked: Some(false),
            ..field()
        };
        assert_eq!(check_field(&native, true), Ok(()));
        let marked = Field {
            marked: Some(true),
            ..field()
        };
        assert_eq!(check_field(&marked, false), Err(Skip::Composing));
    }

    #[test]
    fn input_sources() {
        assert!(is_cjk_input_source(
            "TISTypeKeyboardInputMode",
            "com.apple.inputmethod.SCIM.ITABC"
        ));
        assert!(!is_cjk_input_source(
            "TISTypeKeyboardLayout",
            "com.apple.keylayout.ABC"
        ));
        assert!(!is_cjk_input_source(
            "TISTypeKeyboardInputMode",
            "com.apple.keylayout.US"
        ));
        assert!(is_cjk_input_source(
            "",
            "com.sogou.inputmethod.sogou.pinyin"
        ));
        assert!(is_cjk_input_source(
            "",
            "com.tencent.inputmethod.wetype.pinyin"
        ));
        assert!(is_cjk_input_source("", "im.rime.inputmethod.Squirrel.Hans"));
        assert!(!is_cjk_input_source("", ""));
    }

    #[test]
    fn composition_tracker() {
        let mut t = CompositionTracker::default();
        let k = |key| KeyEvent::new(key);
        t.on_key(&k(Key::Letter), true);
        t.on_key(&k(Key::Letter), true);
        assert!(t.composing());
        t.on_key(&k(Key::Backspace), true);
        assert!(t.composing());
        t.on_key(&k(Key::Space), true); // 空格上屏
        assert!(!t.composing());
        t.on_key(&k(Key::Letter), true);
        t.on_key(&k(Key::Digit), true); // 数字选候选
        assert!(!t.composing());
        t.on_key(&k(Key::Letter), true);
        t.on_key(&k(Key::Punct), true); // 标点先上屏
        assert!(!t.composing());
        t.on_key(&k(Key::Letter), false); // 英文布局：字母直接上屏
        assert!(!t.composing());
        t.on_key(&k(Key::Letter), true);
        let cmd = KeyEvent {
            mods: Mods {
                cmd: true,
                ..Mods::NONE
            },
            ..k(Key::Letter)
        };
        t.on_key(&cmd, true);
        assert!(!t.composing());
        t.on_key(&k(Key::Letter), true);
        t.reset();
        assert!(!t.composing());
    }
}
