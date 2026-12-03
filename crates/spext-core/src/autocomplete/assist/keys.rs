//! 按键：平台无关的按键模型、接受键、拦截回调里「吞还是放」的决定。
//!
//! 拦截回调（macOS 的 CGEventTap、Windows 的低级键盘钩子）跑在系统的输入路径上：回调慢了整个系统的键盘
//! 都会卡，回调超时系统会停掉拦截。所以回调里只调 [`Gate`] 的方法：只读写几个原子量，不加锁、不做 IO、
//! 不分配内存。
//!
//! 只有三条同时满足才吞键：灰字正在显示（[`Gate::arm`] 之后、[`Gate::disarm`] 之前）、没过截止时间、按键
//! 正好是接受键或按词接受键（修饰键完全一致、不是自动重复）。别的情况一律放行。

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// 按键的种类（平台把自己的键码换成这个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    Return,
    /// 退格（删光标前一个字）
    Backspace,
    /// 向后删（删光标后一个字）
    ForwardDelete,
    Space,
    /// 字母键 a～z（按物理位置，输入法组字的判断要用）
    Letter,
    /// 数字行 0～9
    Digit,
    /// 其他能打出字的键（标点等）
    Punct,
    /// 功能键等别的键
    Other,
}

/// 修饰键。`cmd` 是平台的快捷键主修饰键（macOS 的 ⌘；Windows 上请把 Ctrl 填进 `cmd`）。
/// 方向键在 macOS 上会自带 Fn / 小键盘标记，平台转换时不要算进来。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        cmd: false,
        ctrl: false,
        alt: false,
        shift: false,
    };

    pub fn any(self) -> bool {
        self.cmd || self.ctrl || self.alt || self.shift
    }

    /// 带 ⌘ 或 ⌃：是快捷键，不是在打字。
    pub fn shortcut(self) -> bool {
        self.cmd || self.ctrl
    }
}

/// 一次按下。`Copy`，回调里不分配内存。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    /// 平台的键码（抬起时按它配对）
    pub code: u32,
    pub mods: Mods,
    /// 按住不放的自动重复
    pub repeat: bool,
    /// 这个键打出的字（拿不到就是 `None`；输入法组字时是拼音字母）
    pub text: Option<char>,
    /// 我们自己（或本进程的其他部分，比如 Handy 粘贴识别结果）合成的按键
    pub synthetic: bool,
}

impl KeyEvent {
    pub fn new(key: Key) -> Self {
        Self {
            key,
            code: key as u32,
            mods: Mods::NONE,
            repeat: false,
            text: None,
            synthetic: false,
        }
    }

    /// 打字键：会改动文字的键（字符、空格、退格、回车），不带 ⌘ / ⌃。
    pub fn is_typing(&self) -> bool {
        !self.mods.shortcut()
            && matches!(
                self.key,
                Key::Letter
                    | Key::Digit
                    | Key::Punct
                    | Key::Space
                    | Key::Backspace
                    | Key::ForwardDelete
                    | Key::Return
            )
    }
}

/// 接受键 / 按词接受键的可选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Binding {
    /// Tab（不带修饰键）
    #[default]
    Tab,
    /// →（不带修饰键）
    RightArrow,
    /// ⌥→（Windows：Alt+→）
    AltRight,
    /// ⌘→（Windows：Ctrl+→，平台把 Ctrl 填进 `Mods::cmd`）
    CmdRight,
    /// 不用
    Off,
}

impl Binding {
    const ALL: [Binding; 5] = [
        Binding::Tab,
        Binding::RightArrow,
        Binding::AltRight,
        Binding::CmdRight,
        Binding::Off,
    ];

    fn index(self) -> u64 {
        Self::ALL.iter().position(|b| *b == self).unwrap_or(4) as u64
    }

    fn from_index(i: u64) -> Binding {
        Self::ALL.get(i as usize).copied().unwrap_or(Binding::Off)
    }

    /// 这次按下是不是这个键（修饰键必须完全一致）。
    pub fn matches(self, ev: &KeyEvent) -> bool {
        let want = match self {
            Binding::Tab => (Key::Tab, Mods::NONE),
            Binding::RightArrow => (Key::Right, Mods::NONE),
            Binding::AltRight => (
                Key::Right,
                Mods {
                    alt: true,
                    ..Mods::NONE
                },
            ),
            Binding::CmdRight => (
                Key::Right,
                Mods {
                    cmd: true,
                    ..Mods::NONE
                },
            ),
            Binding::Off => return false,
        };
        ev.key == want.0 && ev.mods == want.1
    }
}

/// 接受键和按词接受键的组合是否可用：接受键不能关，两个不能一样。不可用时返回能用的默认组合。
pub fn sanitize_bindings(accept: Binding, word: Binding) -> (Binding, Binding) {
    let accept = if accept == Binding::Off {
        Binding::Tab
    } else {
        accept
    };
    let word = if word == accept { Binding::Off } else { word };
    (accept, word)
}

/// 拦截回调的决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 原样放行
    Pass,
    /// 吞掉，接受整段联想
    Accept,
    /// 吞掉，接受一个词
    AcceptWord,
    /// 吞掉：刚才被吞的那个键的自动重复或抬起
    Swallow,
}

impl Decision {
    pub fn swallowed(self) -> bool {
        self != Decision::Pass
    }
}

const VISIBLE: u64 = 1;
const ACCEPT_SHIFT: u32 = 1;
const WORD_SHIFT: u32 = 4;
const DEADLINE_SHIFT: u32 = 16;
const FIELD_MASK: u64 = 0b111;

/// 拦截回调和工作线程之间唯一共享的状态：几个原子量。
///
/// `state` 打包了「是否显示中、接受键、按词接受键、截止时间（毫秒，从 `epoch` 起）」；
/// `swallowed` 是刚吞掉的按下的键码 + 1（0 表示没有），用来把对应的自动重复和抬起也吞掉。
#[derive(Debug)]
pub struct Gate {
    state: AtomicU64,
    swallowed: AtomicU32,
    epoch: Instant,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

/// 解开的 `state`（测试和诊断用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Armed {
    pub visible: bool,
    pub accept: Binding,
    pub word: Binding,
    pub deadline_ms: u64,
}

impl Armed {
    pub fn pack(self) -> u64 {
        (self.visible as u64)
            | (self.accept.index() << ACCEPT_SHIFT)
            | (self.word.index() << WORD_SHIFT)
            | (self.deadline_ms.min((1u64 << 48) - 1) << DEADLINE_SHIFT)
    }

    pub fn unpack(v: u64) -> Armed {
        Armed {
            visible: v & VISIBLE != 0,
            accept: Binding::from_index((v >> ACCEPT_SHIFT) & FIELD_MASK),
            word: Binding::from_index((v >> WORD_SHIFT) & FIELD_MASK),
            deadline_ms: v >> DEADLINE_SHIFT,
        }
    }
}

impl Gate {
    pub fn new() -> Self {
        Self {
            state: AtomicU64::new(0),
            swallowed: AtomicU32::new(0),
            epoch: Instant::now(),
        }
    }

    /// 从创建起过了多少毫秒（工作线程的时钟也用它，两边的截止时间才可比）。
    pub fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// 灰字显示出来了：在 `deadline_ms` 之前，接受键和按词接受键会被吞掉。
    pub fn arm(&self, accept: Binding, word: Binding, deadline_ms: u64) {
        let (accept, word) = sanitize_bindings(accept, word);
        self.state.store(
            Armed {
                visible: true,
                accept,
                word,
                deadline_ms,
            }
            .pack(),
            Ordering::SeqCst,
        );
    }

    /// 灰字收起来了：之后什么都不吞。
    pub fn disarm(&self) {
        self.state.fetch_and(!VISIBLE, Ordering::SeqCst);
    }

    pub fn armed(&self) -> Armed {
        Armed::unpack(self.state.load(Ordering::SeqCst))
    }

    /// 系统停用过拦截（这期间的抬起可能漏了）：忘掉「刚吞的键」，免得它吞掉以后无关的抬起。
    pub fn forget_swallowed(&self) {
        self.swallowed.store(0, Ordering::SeqCst);
    }

    /// 按下。返回吞还是放；返回 `Accept` / `AcceptWord` 时已经顺手 disarm（同一段灰字只接受一次）。
    pub fn on_down(&self, ev: &KeyEvent) -> Decision {
        self.on_down_at(ev, self.now_ms())
    }

    pub fn on_down_at(&self, ev: &KeyEvent, now_ms: u64) -> Decision {
        if ev.synthetic {
            return Decision::Pass;
        }
        let tag = ev.code.wrapping_add(1).max(1);
        if ev.repeat {
            // 刚被吞掉的键按住不放：接着吞（否则按住 Tab 会在接受后插入制表符）
            if self.swallowed.load(Ordering::SeqCst) == tag {
                return Decision::Swallow;
            }
            // 别的自动重复一律放行（接受要一次干脆的按下）
            return Decision::Pass;
        }
        // 新的一次按下：之前吞过的键的记忆作废
        self.swallowed.store(0, Ordering::SeqCst);
        let armed = self.armed();
        if !armed.visible || now_ms >= armed.deadline_ms {
            return Decision::Pass;
        }
        let decision = if armed.accept != Binding::Off && armed.accept.matches(ev) {
            Decision::Accept
        } else if armed.word != Binding::Off && armed.word.matches(ev) {
            Decision::AcceptWord
        } else {
            return Decision::Pass;
        };
        // 原子地收起：两次按得很快时只有第一次算数，第二次原样放行
        let prev = self.state.fetch_and(!VISIBLE, Ordering::SeqCst);
        if prev & VISIBLE == 0 {
            return Decision::Pass;
        }
        self.swallowed.store(tag, Ordering::SeqCst);
        decision
    }

    /// 抬起：只吞「刚被吞掉的那次按下」对应的抬起。
    pub fn on_up(&self, code: u32) -> Decision {
        let tag = code.wrapping_add(1).max(1);
        if self
            .swallowed
            .compare_exchange(tag, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            Decision::Swallow
        } else {
            Decision::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: Key) -> KeyEvent {
        KeyEvent::new(k)
    }

    fn with_mods(k: Key, mods: Mods) -> KeyEvent {
        KeyEvent { mods, ..key(k) }
    }

    fn alt() -> Mods {
        Mods {
            alt: true,
            ..Mods::NONE
        }
    }

    #[test]
    fn pack_roundtrip() {
        for accept in Binding::ALL {
            for word in Binding::ALL {
                for visible in [true, false] {
                    let a = Armed {
                        visible,
                        accept,
                        word,
                        deadline_ms: 123_456_789,
                    };
                    assert_eq!(Armed::unpack(a.pack()), a);
                }
            }
        }
    }

    #[test]
    fn passes_everything_when_nothing_is_shown() {
        let g = Gate::new();
        for k in [Key::Tab, Key::Right, Key::Letter, Key::Escape, Key::Return] {
            assert_eq!(g.on_down_at(&key(k), 10), Decision::Pass);
            assert_eq!(g.on_up(key(k).code), Decision::Pass);
        }
        assert_eq!(
            g.on_down_at(&with_mods(Key::Right, alt()), 10),
            Decision::Pass
        );
    }

    #[test]
    fn swallows_accept_key_once_with_its_key_up() {
        let g = Gate::new();
        g.arm(Binding::Tab, Binding::AltRight, 1000);
        let tab = key(Key::Tab);
        assert_eq!(g.on_down_at(&tab, 10), Decision::Accept);
        // 已经收起：第二次 Tab 放行
        assert_eq!(g.on_down_at(&tab, 11), Decision::Pass);
        // 第二次按下清掉了记忆，它的抬起放行
        assert_eq!(g.on_up(tab.code), Decision::Pass);
    }

    #[test]
    fn swallows_up_and_repeat_of_the_swallowed_press() {
        let g = Gate::new();
        g.arm(Binding::Tab, Binding::Off, 1000);
        let tab = key(Key::Tab);
        assert_eq!(g.on_down_at(&tab, 10), Decision::Accept);
        let rep = KeyEvent {
            repeat: true,
            ..tab
        };
        assert_eq!(g.on_down_at(&rep, 50), Decision::Swallow);
        assert_eq!(g.on_down_at(&rep, 90), Decision::Swallow);
        assert_eq!(g.on_up(tab.code), Decision::Swallow);
        // 抬起之后记忆清掉：下一次抬起放行
        assert_eq!(g.on_up(tab.code), Decision::Pass);
        // 别的键的自动重复不吞
        let other = KeyEvent {
            repeat: true,
            ..key(Key::Letter)
        };
        assert_eq!(g.on_down_at(&other, 100), Decision::Pass);
    }

    #[test]
    fn word_key_and_exact_modifiers() {
        let g = Gate::new();
        g.arm(Binding::Tab, Binding::AltRight, 1000);
        // ⇧Tab、⌘Tab、⌃Tab 都不是接受键
        for mods in [
            Mods {
                shift: true,
                ..Mods::NONE
            },
            Mods {
                cmd: true,
                ..Mods::NONE
            },
            Mods {
                ctrl: true,
                ..Mods::NONE
            },
        ] {
            assert_eq!(g.on_down_at(&with_mods(Key::Tab, mods), 5), Decision::Pass);
        }
        // 光是 → 不是按词接受（按词接受是 ⌥→）
        assert_eq!(g.on_down_at(&key(Key::Right), 5), Decision::Pass);
        // ⌥⇧→ 不是
        let alt_shift = Mods {
            alt: true,
            shift: true,
            ..Mods::NONE
        };
        assert_eq!(
            g.on_down_at(&with_mods(Key::Right, alt_shift), 5),
            Decision::Pass
        );
        assert_eq!(
            g.on_down_at(&with_mods(Key::Right, alt()), 5),
            Decision::AcceptWord
        );
    }

    #[test]
    fn deadline_and_disarm_stop_swallowing() {
        let g = Gate::new();
        g.arm(Binding::Tab, Binding::Off, 100);
        assert_eq!(g.on_down_at(&key(Key::Tab), 100), Decision::Pass);
        assert_eq!(g.on_down_at(&key(Key::Tab), 5000), Decision::Pass);
        g.arm(Binding::Tab, Binding::Off, 100);
        g.disarm();
        assert_eq!(g.on_down_at(&key(Key::Tab), 1), Decision::Pass);
    }

    #[test]
    fn synthetic_keys_always_pass() {
        let g = Gate::new();
        g.arm(Binding::Tab, Binding::Off, 1000);
        let ev = KeyEvent {
            synthetic: true,
            ..key(Key::Tab)
        };
        assert_eq!(g.on_down_at(&ev, 1), Decision::Pass);
        // 还在显示：用户自己按的 Tab 照样能接受
        assert_eq!(g.on_down_at(&key(Key::Tab), 2), Decision::Accept);
    }

    #[test]
    fn any_odd_state_passes() {
        let g = Gate::new();
        // 截止时间是 0、接受键关着、奇怪的打包值：都放行
        g.state.store(VISIBLE, Ordering::SeqCst);
        assert_eq!(g.on_down_at(&key(Key::Tab), 0), Decision::Pass);
        g.state
            .store(!(FIELD_MASK << ACCEPT_SHIFT), Ordering::SeqCst);
        assert_eq!(g.on_down_at(&key(Key::Letter), 1), Decision::Pass);
        g.state.store(
            VISIBLE | (7 << ACCEPT_SHIFT) | (7 << WORD_SHIFT) | (1 << 40),
            Ordering::SeqCst,
        );
        // 解不出来的键位 → Off，不吞
        assert_eq!(g.on_down_at(&key(Key::Tab), 1), Decision::Pass);
        // 没吞过的键的抬起、键码 u32::MAX 的边界
        assert_eq!(g.on_up(u32::MAX), Decision::Pass);
        let weird = KeyEvent {
            code: u32::MAX,
            ..key(Key::Other)
        };
        assert_eq!(g.on_down_at(&weird, 1), Decision::Pass);
        // 系统停用拦截后忘掉吞过的键
        g.arm(Binding::Tab, Binding::Off, 1000);
        assert_eq!(g.on_down_at(&key(Key::Tab), 1), Decision::Accept);
        g.forget_swallowed();
        assert_eq!(g.on_up(key(Key::Tab).code), Decision::Pass);
    }

    #[test]
    fn bindings_are_sanitized() {
        assert_eq!(
            sanitize_bindings(Binding::Off, Binding::AltRight),
            (Binding::Tab, Binding::AltRight)
        );
        assert_eq!(
            sanitize_bindings(Binding::RightArrow, Binding::RightArrow),
            (Binding::RightArrow, Binding::Off)
        );
        // arm 时也会整理：接受键关着时退回 Tab
        let g = Gate::new();
        g.arm(Binding::Off, Binding::Off, 100);
        assert_eq!(g.armed().accept, Binding::Tab);
    }

    #[test]
    fn typing_keys() {
        assert!(key(Key::Letter).is_typing());
        assert!(key(Key::Backspace).is_typing());
        assert!(!key(Key::Left).is_typing());
        assert!(!key(Key::Tab).is_typing());
        let cmd_v = with_mods(
            Key::Letter,
            Mods {
                cmd: true,
                ..Mods::NONE
            },
        );
        assert!(!cmd_v.is_typing());
        let shift_a = with_mods(
            Key::Letter,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        );
        assert!(shift_a.is_typing());
    }
}
