//! 文字翻译的流程：读选区 → 翻译 → 替换前再确认 → 替换（设计见 docs/m4.md「文字翻译」）。
//!
//! 平台只实现 [`SelectionHost`]（macOS 辅助功能 + 模拟复制，Windows UI Automation + 模拟复制）。
//! 规矩：**任何一步对不上就不动用户的内容**——译文放进剪贴板并说明原因（[`Outcome::Copied`]），
//! 或者什么都不做（[`Outcome::Skipped`]、[`Outcome::Failed`]）。只有前后两次读到的应用、控件、
//! 选区都一样，才粘贴替换。

use super::chunk;
use super::{Failure, Target};

/// 焦点控件里的选区。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sel {
    /// 选中了一段文字。`start`：起点（UTF-16 单位，读不到为 `None`）。
    Text { text: String, start: Option<usize> },
    /// 没有选中，光标是一个点（`at`：光标位置，UTF-16 单位）。
    Caret { at: Option<usize> },
    /// 控件不提供选区（要模拟复制）。
    Unknown,
}

/// 读一次焦点控件得到的东西。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// 前台应用（进程号之类，能比较是不是同一个）。
    pub app: Option<String>,
    /// 焦点控件（同一个控件两次读到的值一样）。
    pub field: Option<u64>,
    pub password: bool,
    /// 能不能编辑：`Some(false)` 是只读的（网页正文、PDF），`None` 是不知道。
    pub editable: Option<bool>,
    pub selection: Sel,
    /// 整个输入框的内容（调用 `read(true)` 且读得到时才有）。
    pub value: Option<String>,
    /// 控件自己报的字数（UTF-16 单位），和 `value` 对得上才算「可靠地读到了整个输入框」。
    pub reported_len: Option<usize>,
}

impl Snapshot {
    /// 什么都不知道（辅助功能读不到时，流程退到模拟复制）。
    pub fn unknown() -> Snapshot {
        Snapshot {
            app: None,
            field: None,
            password: false,
            editable: None,
            selection: Sel::Unknown,
            value: None,
            reported_len: None,
        }
    }
}

/// 模拟复制的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    Text(String),
    /// 剪贴板没变：没有选中内容。
    Nothing,
    Failed(String),
}

/// 平台要实现的读写。
pub trait SelectionHost {
    /// 读焦点控件。`with_value`：同时读整个输入框（整框模式、替换后核对时要）。读不到返回 `None`。
    fn read(&mut self, with_value: bool) -> Option<Snapshot>;
    /// 模拟 ⌘C / Ctrl+C 读选中的文字，读完把剪贴板还原。
    fn copy_selection(&mut self) -> Copied;
    /// 把选区设成整个输入框（整框模式）。
    fn select_all(&mut self) -> Result<(), String>;
    /// 用粘贴替换当前选区（不加尾随空格、不自动发送）。
    fn replace(&mut self, text: &str) -> Result<(), String>;
    /// 把文字放进剪贴板（不动用户内容时，让用户自己粘贴）。
    fn to_clipboard(&mut self, text: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// 没有选中时翻译整个输入框（默认关）。
    pub whole_field_when_empty: bool,
    /// 最多翻译多少个字（超过不翻译）。
    pub max_chars: usize,
    /// 超过这么多字分段翻译。
    pub chunk_chars: usize,
    /// 用户的粘贴方式能不能替换（「不粘贴」和外部脚本不能）。
    pub can_paste: bool,
}

pub const MAX_CHARS: usize = 4000;
pub const CHUNK_CHARS: usize = 600;

impl Default for Config {
    fn default() -> Self {
        Config {
            whole_field_when_empty: false,
            max_chars: MAX_CHARS,
            chunk_chars: CHUNK_CHARS,
            can_paste: true,
        }
    }
}

/// 原文是怎么拿到的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// 辅助功能 / UIA 读到的选区
    Selection,
    /// 模拟复制
    Copied,
    /// 没有选中，整个输入框
    WholeField,
}

/// 什么都没做的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    Password,
    NothingSelected,
    /// 读不到选区，模拟复制也失败了
    Unreadable,
    TooLong {
        chars: usize,
    },
}

/// 没动用户的内容、把译文放进剪贴板的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyReason {
    /// 选区变了（又选了别的、打了字、内容变了）
    SelectionChanged,
    /// 前台应用变了
    AppChanged,
    /// 焦点控件变了
    FieldChanged,
    /// 选中的是不能编辑的文字（网页正文之类）
    ReadOnly,
    /// 粘贴方式不能替换（「不粘贴」、外部脚本）
    CannotPaste,
    /// 粘贴失败
    PasteFailed,
    /// 已经粘贴了，但事后读到的内容和译文对不上（可能没替换成功）
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Replaced {
        source: String,
        translation: String,
        target: Target,
        how: How,
        /// 替换后读回来核对过（`None`：读不到，没法核对）
        verified: Option<bool>,
    },
    Copied {
        source: String,
        translation: String,
        target: Target,
        why: CopyReason,
    },
    Failed {
        source: String,
        target: Target,
        failure: Failure,
    },
    Skipped(Skip),
}

/// 比较用：去掉 `\r`（有的控件把换行报成 `\r\n` 或 `\r`）。
fn same_text(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
    norm(a) == norm(b)
}

fn differs<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
    matches!((a, b), (Some(x), Some(y)) if x != y)
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 整个输入框能不能可靠地读到：有值、控件报的字数和值一样长（报的字数读不到就不算可靠）。
pub fn whole_value(s: &Snapshot) -> Option<&str> {
    let v = s.value.as_deref()?;
    let reported = s.reported_len?;
    (utf16_len(v) == reported || utf16_len(&v.replace("\r\n", "\n")) == reported).then_some(v)
}

/// 第一次读到的原文。
fn pick_source(
    host: &mut dyn SelectionHost,
    first: &Snapshot,
    cfg: &Config,
) -> Result<(String, How), Skip> {
    if first.password {
        return Err(Skip::Password);
    }
    match &first.selection {
        Sel::Text { text, .. } if !text.trim().is_empty() => Ok((text.clone(), How::Selection)),
        Sel::Text { .. } => Err(Skip::NothingSelected),
        Sel::Caret { .. } => {
            if !cfg.whole_field_when_empty {
                return Err(Skip::NothingSelected);
            }
            match whole_value(first) {
                Some(v) if !v.trim().is_empty() && first.editable != Some(false) => {
                    Ok((v.to_string(), How::WholeField))
                }
                _ => Err(Skip::NothingSelected),
            }
        }
        Sel::Unknown => match host.copy_selection() {
            Copied::Text(t) if !t.trim().is_empty() => Ok((t, How::Copied)),
            Copied::Text(_) | Copied::Nothing => Err(Skip::NothingSelected),
            Copied::Failed(_) => Err(Skip::Unreadable),
        },
    }
}

/// 替换前再读一次，确认什么都没变。整框模式在这里把选区设成整个输入框，再确认一次。
fn recheck(
    host: &mut dyn SelectionHost,
    first: &Snapshot,
    source: &str,
    how: How,
) -> Result<(), CopyReason> {
    let second = host
        .read(how == How::WholeField)
        .unwrap_or_else(Snapshot::unknown);
    if differs(&first.app, &second.app) {
        return Err(CopyReason::AppChanged);
    }
    if differs(&first.field, &second.field) {
        return Err(CopyReason::FieldChanged);
    }
    match how {
        How::Selection => match (&first.selection, &second.selection) {
            (Sel::Text { start: s1, .. }, Sel::Text { text, start: s2 })
                if same_text(text, source) && !differs(s1, s2) =>
            {
                Ok(())
            }
            _ => Err(CopyReason::SelectionChanged),
        },
        How::Copied => {
            // 辅助功能这次读到了明确不同的选区：变了
            match &second.selection {
                Sel::Text { text, .. } if !same_text(text, source) => {
                    return Err(CopyReason::SelectionChanged)
                }
                Sel::Caret { .. } => return Err(CopyReason::SelectionChanged),
                _ => {}
            }
            match host.copy_selection() {
                Copied::Text(t) if same_text(&t, source) => Ok(()),
                _ => Err(CopyReason::SelectionChanged),
            }
        }
        How::WholeField => {
            let still = matches!(
                (&first.selection, &second.selection),
                (Sel::Caret { at: a1 }, Sel::Caret { at: a2 }) if !differs(a1, a2)
            ) && whole_value(&second).is_some_and(|v| same_text(v, source));
            if !still {
                return Err(CopyReason::SelectionChanged);
            }
            host.select_all()
                .map_err(|_| CopyReason::SelectionChanged)?;
            let third = host.read(true).unwrap_or_else(Snapshot::unknown);
            if differs(&first.app, &third.app) {
                return Err(CopyReason::AppChanged);
            }
            if differs(&first.field, &third.field) {
                return Err(CopyReason::FieldChanged);
            }
            let all_selected = matches!(
                &third.selection,
                Sel::Text { text, start } if same_text(text, source) && start.is_none_or(|s| s == 0)
            );
            if all_selected && whole_value(&third).is_some_and(|v| same_text(v, source)) {
                Ok(())
            } else {
                Err(CopyReason::SelectionChanged)
            }
        }
    }
}

/// 替换后读回来核对：译文在原来选区的位置（整框模式：整个输入框就是译文）。读不到返回 `None`。
fn verify_after(
    host: &mut dyn SelectionHost,
    first: &Snapshot,
    how: How,
    translation: &str,
) -> Option<bool> {
    let after = host.read(true)?;
    let value = after.value.as_deref()?;
    let norm = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
    let value = norm(value);
    let translation = norm(translation);
    if how == How::WholeField {
        return Some(value.trim_end() == translation.trim_end());
    }
    let start = match &first.selection {
        Sel::Text { start: Some(s), .. } => *s,
        _ => return Some(value.contains(&translation)),
    };
    let units: Vec<u16> = value.encode_utf16().collect();
    let len = utf16_len(&translation);
    // 起点按原文的换行算，原文有 \r\n 时会偏；对不上位置就退一步看「包含」
    let at = units.get(start..start + len).map(String::from_utf16_lossy);
    Some(at.as_deref() == Some(translation.as_str()) || value.contains(&translation))
}

/// 跑一次文字翻译。`direction` 按原文选目标语言，`translate` 翻译一段（长文逐段调用）。
pub fn run(
    host: &mut dyn SelectionHost,
    cfg: &Config,
    direction: impl Fn(&str) -> Target,
    mut translate: impl FnMut(&str, &Target) -> Result<String, Failure>,
) -> Outcome {
    let first = host
        .read(cfg.whole_field_when_empty)
        .unwrap_or_else(Snapshot::unknown);
    let (source, how) = match pick_source(host, &first, cfg) {
        Ok(s) => s,
        Err(skip) => return Outcome::Skipped(skip),
    };
    let chars = source.chars().count();
    if chars > cfg.max_chars {
        return Outcome::Skipped(Skip::TooLong { chars });
    }
    let target = direction(&source);

    // 翻译（长文分段，任何一段失败整体失败，不做半截替换）
    let lead = &source[..source.len() - source.trim_start().len()];
    let tail = &source[source.trim_end().len()..];
    let body = source.trim();
    let pieces = chunk::split(body, cfg.chunk_chars);
    let mut parts = Vec::with_capacity(pieces.len());
    for p in &pieces {
        if p.text.trim().is_empty() {
            parts.push(String::new());
            continue;
        }
        match translate(&p.text, &target) {
            Ok(t) => parts.push(t),
            Err(failure) => {
                return Outcome::Failed {
                    source,
                    target,
                    failure,
                }
            }
        }
    }
    let cjk = matches!(
        target.family(),
        Some(super::lang::Family::Chinese(_) | super::lang::Family::Japanese)
    );
    // 选区前后的空白（选中时带上的换行、空格）原样留着
    let translation = format!("{lead}{}{tail}", chunk::join(&pieces, &parts, cjk));

    let copied = |host: &mut dyn SelectionHost, why| {
        let _ = host.to_clipboard(&translation);
        Outcome::Copied {
            source: source.clone(),
            translation: translation.clone(),
            target: target.clone(),
            why,
        }
    };
    if first.editable == Some(false) {
        return copied(host, CopyReason::ReadOnly);
    }
    if !cfg.can_paste {
        return copied(host, CopyReason::CannotPaste);
    }
    if let Err(why) = recheck(host, &first, &source, how) {
        return copied(host, why);
    }
    if host.replace(&translation).is_err() {
        return copied(host, CopyReason::PasteFailed);
    }
    let verified = verify_after(host, &first, how, &translation);
    if verified == Some(false) {
        return copied(host, CopyReason::Unverified);
    }
    Outcome::Replaced {
        source,
        translation,
        target,
        how,
        verified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// 假的平台：每次 `read` 依次给出预先排好的快照（用完了就一直给最后一个），记下做过的事。
    struct Fake {
        reads: VecDeque<Option<Snapshot>>,
        last: Option<Snapshot>,
        copies: VecDeque<Copied>,
        select_all_ok: bool,
        replace_ok: bool,
        replaced: Vec<String>,
        clipboard: Option<String>,
        selected_all: bool,
        read_count: usize,
    }

    impl Fake {
        fn new(reads: Vec<Option<Snapshot>>) -> Fake {
            Fake {
                reads: reads.into(),
                last: None,
                copies: VecDeque::new(),
                select_all_ok: true,
                replace_ok: true,
                replaced: Vec::new(),
                clipboard: None,
                selected_all: false,
                read_count: 0,
            }
        }
        fn copies(mut self, c: Vec<Copied>) -> Fake {
            self.copies = c.into();
            self
        }
        fn untouched(&self) -> bool {
            self.replaced.is_empty()
        }
    }

    impl SelectionHost for Fake {
        fn read(&mut self, _with_value: bool) -> Option<Snapshot> {
            self.read_count += 1;
            match self.reads.pop_front() {
                Some(s) => {
                    self.last = s.clone();
                    s
                }
                None => self.last.clone(),
            }
        }
        fn copy_selection(&mut self) -> Copied {
            self.copies.pop_front().unwrap_or(Copied::Nothing)
        }
        fn select_all(&mut self) -> Result<(), String> {
            self.selected_all = true;
            if self.select_all_ok {
                Ok(())
            } else {
                Err("no".into())
            }
        }
        fn replace(&mut self, text: &str) -> Result<(), String> {
            if self.replace_ok {
                self.replaced.push(text.to_string());
                Ok(())
            } else {
                Err("paste failed".into())
            }
        }
        fn to_clipboard(&mut self, text: &str) -> Result<(), String> {
            self.clipboard = Some(text.to_string());
            Ok(())
        }
    }

    fn snap(sel: Sel) -> Snapshot {
        Snapshot {
            app: Some("42".into()),
            field: Some(7),
            password: false,
            editable: Some(true),
            selection: sel,
            value: None,
            reported_len: None,
        }
    }

    fn selected(text: &str, start: usize) -> Snapshot {
        snap(Sel::Text {
            text: text.into(),
            start: Some(start),
        })
    }

    fn with_value(mut s: Snapshot, v: &str) -> Snapshot {
        s.value = Some(v.into());
        s.reported_len = Some(utf16_len(v));
        s
    }

    fn en(_: &str) -> Target {
        Target::parse("en").unwrap()
    }

    fn fixed(_: &str, _: &Target) -> Result<String, Failure> {
        Ok("Hello world.".into())
    }

    fn go(fake: &mut Fake, cfg: &Config) -> Outcome {
        run(fake, cfg, en, fixed)
    }

    #[test]
    fn replaces_a_selection_that_did_not_change() {
        let first = with_value(selected("你好世界", 3), "前面的你好世界");
        let after = with_value(selected("", 3), "前面的Hello world.");
        let mut f = Fake::new(vec![Some(first.clone()), Some(first), Some(after)]);
        let out = go(&mut f, &Config::default());
        assert_eq!(f.replaced, vec!["Hello world."]);
        assert!(matches!(
            out,
            Outcome::Replaced {
                how: How::Selection,
                verified: Some(true),
                ..
            }
        ));
        assert_eq!(f.clipboard, None);
    }

    #[test]
    fn keeps_whitespace_around_the_selection() {
        let first = selected("  你好世界\n", 0);
        let mut f = Fake::new(vec![Some(first.clone()), Some(first)]);
        go(&mut f, &Config::default());
        assert_eq!(f.replaced, vec!["  Hello world.\n"]);
    }

    #[test]
    fn nothing_selected_does_nothing_by_default() {
        let caret = with_value(snap(Sel::Caret { at: Some(2) }), "整段文字");
        let mut f = Fake::new(vec![Some(caret)]);
        let out = go(&mut f, &Config::default());
        assert_eq!(out, Outcome::Skipped(Skip::NothingSelected));
        assert!(f.untouched() && f.clipboard.is_none());
        // 选中的只是空白
        let mut f = Fake::new(vec![Some(selected("  \n", 0))]);
        assert_eq!(
            go(&mut f, &Config::default()),
            Outcome::Skipped(Skip::NothingSelected)
        );
    }

    #[test]
    fn password_fields_are_never_read() {
        let mut s = selected("secret", 0);
        s.password = true;
        let mut f = Fake::new(vec![Some(s)]);
        assert_eq!(
            go(&mut f, &Config::default()),
            Outcome::Skipped(Skip::Password)
        );
        assert!(f.untouched());
    }

    #[test]
    fn too_long_is_skipped() {
        let long = "字".repeat(MAX_CHARS + 1);
        let mut f = Fake::new(vec![Some(selected(&long, 0))]);
        assert_eq!(
            go(&mut f, &Config::default()),
            Outcome::Skipped(Skip::TooLong {
                chars: MAX_CHARS + 1
            })
        );
    }

    #[test]
    fn a_failed_translation_changes_nothing() {
        let first = selected("你好", 0);
        let mut f = Fake::new(vec![Some(first.clone()), Some(first)]);
        let out = run(&mut f, &Config::default(), en, |_, _| Err(Failure::Timeout));
        assert!(matches!(
            out,
            Outcome::Failed {
                failure: Failure::Timeout,
                ..
            }
        ));
        assert!(f.untouched() && f.clipboard.is_none());
    }

    #[test]
    fn every_change_before_the_replace_keeps_the_content() {
        let first = selected("你好世界", 3);
        let cases: Vec<(Option<Snapshot>, CopyReason)> = vec![
            // 又选了别的
            (Some(selected("别的", 3)), CopyReason::SelectionChanged),
            // 同样的字，换了位置
            (Some(selected("你好世界", 9)), CopyReason::SelectionChanged),
            // 选区没了
            (
                Some(snap(Sel::Caret { at: Some(7) })),
                CopyReason::SelectionChanged,
            ),
            // 读不到了
            (None, CopyReason::SelectionChanged),
            // 切到别的应用
            (
                Some(Snapshot {
                    app: Some("43".into()),
                    ..first.clone()
                }),
                CopyReason::AppChanged,
            ),
            // 同一个应用里换了输入框
            (
                Some(Snapshot {
                    field: Some(8),
                    ..first.clone()
                }),
                CopyReason::FieldChanged,
            ),
        ];
        for (second, why) in cases {
            let mut f = Fake::new(vec![Some(first.clone()), second.clone()]);
            let out = go(&mut f, &Config::default());
            assert!(
                matches!(&out, Outcome::Copied { why: w, .. } if *w == why),
                "{second:?} → {out:?}"
            );
            assert!(f.untouched(), "{second:?}");
            assert_eq!(f.clipboard.as_deref(), Some("Hello world."));
        }
    }

    #[test]
    fn read_only_text_and_no_paste_method_go_to_the_clipboard() {
        let mut ro = selected("网页上的一段话", 0);
        ro.editable = Some(false);
        let mut f = Fake::new(vec![Some(ro)]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Copied {
                why: CopyReason::ReadOnly,
                ..
            }
        ));
        assert!(f.untouched());

        let s = selected("你好", 0);
        let mut f = Fake::new(vec![Some(s.clone()), Some(s)]);
        let cfg = Config {
            can_paste: false,
            ..Config::default()
        };
        assert!(matches!(
            go(&mut f, &cfg),
            Outcome::Copied {
                why: CopyReason::CannotPaste,
                ..
            }
        ));
        assert!(f.untouched());
    }

    #[test]
    fn paste_failure_and_mismatch_after_paste_are_reported() {
        let s = selected("你好", 0);
        let mut f = Fake::new(vec![Some(s.clone()), Some(s.clone())]);
        f.replace_ok = false;
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Copied {
                why: CopyReason::PasteFailed,
                ..
            }
        ));
        assert_eq!(f.clipboard.as_deref(), Some("Hello world."));

        // 粘贴后读回来不是译文
        let after = with_value(selected("", 0), "你好");
        let mut f = Fake::new(vec![Some(s.clone()), Some(s.clone()), Some(after)]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Copied {
                why: CopyReason::Unverified,
                ..
            }
        ));
        // 读不到就不核对
        let mut f = Fake::new(vec![Some(s.clone()), Some(s), None]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Replaced { verified: None, .. }
        ));
    }

    #[test]
    fn falls_back_to_copying_when_the_selection_is_unreadable() {
        let unknown = snap(Sel::Unknown);
        // 复制两次都一样：替换
        let mut f = Fake::new(vec![Some(unknown.clone()), Some(unknown.clone())]).copies(vec![
            Copied::Text("你好".into()),
            Copied::Text("你好".into()),
        ]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Replaced {
                how: How::Copied,
                ..
            }
        ));
        assert_eq!(f.replaced, vec!["Hello world."]);

        // 第二次复制到的不一样：不动
        let mut f = Fake::new(vec![Some(unknown.clone()), Some(unknown.clone())]).copies(vec![
            Copied::Text("你好".into()),
            Copied::Text("别的".into()),
        ]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Copied {
                why: CopyReason::SelectionChanged,
                ..
            }
        ));
        assert!(f.untouched());

        // 第二次读的时候辅助功能读到了光标（选区没了）：不动，也不再复制
        let mut f = Fake::new(vec![
            Some(unknown.clone()),
            Some(snap(Sel::Caret { at: None })),
        ])
        .copies(vec![
            Copied::Text("你好".into()),
            Copied::Text("你好".into()),
        ]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Copied {
                why: CopyReason::SelectionChanged,
                ..
            }
        ));
        assert!(f.untouched());

        // 剪贴板没变：没有选中
        let mut f = Fake::new(vec![Some(unknown.clone())]).copies(vec![Copied::Nothing]);
        assert_eq!(
            go(&mut f, &Config::default()),
            Outcome::Skipped(Skip::NothingSelected)
        );
        // 复制失败
        let mut f = Fake::new(vec![Some(unknown)]).copies(vec![Copied::Failed("busy".into())]);
        assert_eq!(
            go(&mut f, &Config::default()),
            Outcome::Skipped(Skip::Unreadable)
        );
        // 辅助功能完全读不到（None）也走复制
        let mut f = Fake::new(vec![None, None]).copies(vec![
            Copied::Text("你好".into()),
            Copied::Text("你好".into()),
        ]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Replaced {
                how: How::Copied,
                ..
            }
        ));
    }

    fn whole_cfg() -> Config {
        Config {
            whole_field_when_empty: true,
            ..Config::default()
        }
    }

    #[test]
    fn whole_field_mode_replaces_only_when_everything_checks_out() {
        let caret = with_value(snap(Sel::Caret { at: Some(4) }), "整段文字");
        let all = with_value(
            snap(Sel::Text {
                text: "整段文字".into(),
                start: Some(0),
            }),
            "整段文字",
        );
        let after = with_value(snap(Sel::Caret { at: Some(12) }), "Hello world.");
        let mut f = Fake::new(vec![
            Some(caret.clone()),
            Some(caret.clone()),
            Some(all.clone()),
            Some(after),
        ]);
        let out = go(&mut f, &whole_cfg());
        assert!(f.selected_all);
        assert!(
            matches!(
                out,
                Outcome::Replaced {
                    how: How::WholeField,
                    verified: Some(true),
                    ..
                }
            ),
            "{out:?}"
        );
        assert_eq!(f.replaced, vec!["Hello world."]);
    }

    #[test]
    fn whole_field_mode_refuses_each_unreliable_case() {
        let caret = with_value(snap(Sel::Caret { at: Some(4) }), "整段文字");
        let all = with_value(
            snap(Sel::Text {
                text: "整段文字".into(),
                start: Some(0),
            }),
            "整段文字",
        );
        // 1. 读不到整个输入框的值
        let no_value = snap(Sel::Caret { at: Some(4) });
        let mut f = Fake::new(vec![Some(no_value)]);
        assert_eq!(
            go(&mut f, &whole_cfg()),
            Outcome::Skipped(Skip::NothingSelected)
        );
        // 2. 控件报的字数和读到的值不一样（只读到了一部分）
        let mut partial = caret.clone();
        partial.reported_len = Some(100);
        let mut f = Fake::new(vec![Some(partial)]);
        assert_eq!(
            go(&mut f, &whole_cfg()),
            Outcome::Skipped(Skip::NothingSelected)
        );
        // 3. 太长
        let long = "字".repeat(MAX_CHARS + 1);
        let mut f = Fake::new(vec![Some(with_value(
            snap(Sel::Caret { at: Some(0) }),
            &long,
        ))]);
        assert!(matches!(
            go(&mut f, &whole_cfg()),
            Outcome::Skipped(Skip::TooLong { .. })
        ));
        // 4. 翻译期间内容变了
        let typed = with_value(snap(Sel::Caret { at: Some(5) }), "整段文字啊");
        let mut f = Fake::new(vec![Some(caret.clone()), Some(typed)]);
        assert!(matches!(
            go(&mut f, &whole_cfg()),
            Outcome::Copied {
                why: CopyReason::SelectionChanged,
                ..
            }
        ));
        assert!(f.untouched() && !f.selected_all);
        // 5. 全选失败
        let mut f = Fake::new(vec![Some(caret.clone()), Some(caret.clone())]);
        f.select_all_ok = false;
        assert!(matches!(
            go(&mut f, &whole_cfg()),
            Outcome::Copied {
                why: CopyReason::SelectionChanged,
                ..
            }
        ));
        assert!(f.untouched());
        // 6. 全选后选中的不是全部
        let partial_sel = with_value(
            snap(Sel::Text {
                text: "段文字".into(),
                start: Some(1),
            }),
            "整段文字",
        );
        let mut f = Fake::new(vec![
            Some(caret.clone()),
            Some(caret.clone()),
            Some(partial_sel),
        ]);
        assert!(matches!(
            go(&mut f, &whole_cfg()),
            Outcome::Copied {
                why: CopyReason::SelectionChanged,
                ..
            }
        ));
        assert!(f.untouched());
        // 7. 全选后换了应用
        let other = Snapshot {
            app: Some("99".into()),
            ..all.clone()
        };
        let mut f = Fake::new(vec![Some(caret.clone()), Some(caret.clone()), Some(other)]);
        assert!(matches!(
            go(&mut f, &whole_cfg()),
            Outcome::Copied {
                why: CopyReason::AppChanged,
                ..
            }
        ));
        assert!(f.untouched());
        // 8. 只读的控件
        let mut ro = caret.clone();
        ro.editable = Some(false);
        let mut f = Fake::new(vec![Some(ro)]);
        assert_eq!(
            go(&mut f, &whole_cfg()),
            Outcome::Skipped(Skip::NothingSelected)
        );
        // 9. 空的输入框
        let empty = with_value(snap(Sel::Caret { at: Some(0) }), "");
        let mut f = Fake::new(vec![Some(empty)]);
        assert_eq!(
            go(&mut f, &whole_cfg()),
            Outcome::Skipped(Skip::NothingSelected)
        );
    }

    #[test]
    fn long_text_is_translated_in_pieces_and_fails_as_a_whole() {
        let para = "这是一句话。".repeat(150); // 900 字
        let text = format!("{para}\n\n{para}");
        let s = selected(&text, 0);
        let mut calls = 0;
        let mut f = Fake::new(vec![Some(s.clone()), Some(s.clone())]);
        let out = run(&mut f, &Config::default(), en, |chunk, _| {
            calls += 1;
            assert!(chunk.chars().count() <= CHUNK_CHARS);
            Ok("Sentence.".into())
        });
        assert!(calls >= 4, "{calls}");
        assert!(matches!(out, Outcome::Replaced { .. }));
        assert!(f.replaced[0].contains("\n\n"));

        let mut n = 0;
        let mut f = Fake::new(vec![Some(s.clone()), Some(s)]);
        let out = run(&mut f, &Config::default(), en, |_, _| {
            n += 1;
            if n == 2 {
                Err(Failure::WrongLanguage)
            } else {
                Ok("Sentence.".into())
            }
        });
        assert!(matches!(
            out,
            Outcome::Failed {
                failure: Failure::WrongLanguage,
                ..
            }
        ));
        assert!(f.untouched());
    }

    #[test]
    fn line_endings_do_not_count_as_changes() {
        let first = selected("第一行\r\n第二行", 0);
        let second = selected("第一行\n第二行", 0);
        let mut f = Fake::new(vec![Some(first), Some(second)]);
        assert!(matches!(
            go(&mut f, &Config::default()),
            Outcome::Replaced { .. }
        ));
    }
}
