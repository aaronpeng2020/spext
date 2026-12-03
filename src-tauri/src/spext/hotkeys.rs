//! 判断两组快捷键是不是同一组键，用于模式之间、模式和 Handy 其他快捷键之间的冲突检测。
//!
//! 快捷键字符串有两种来源：Tauri 的写法（`option+shift+space`、`ctrl+space`）和
//! handy-keys 录下来的写法（可能带左右，如 `option_left+space`）。比较时：
//! - 同一个修饰键的别名算一样：`option` = `alt`，`control` = `ctrl`，
//!   `command` / `cmd` / `meta` / `super` / `win` = 同一个键；
//! - 不分左右的修饰键和分左右的算冲突（`option+space` 按下时 `option_left+space` 也会触发）；
//!   左右都写明且不同的不算（`option_left+space` 和 `option_right+space` 可以并存）；
//! - 键的顺序和大小写不影响。

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Any,
    Left,
    Right,
}

/// ctrl、alt、shift、meta、fn 五类修饰键。
const MODIFIER_CLASSES: usize = 5;

#[derive(Debug, PartialEq, Eq)]
struct Combo {
    modifiers: [Option<Side>; MODIFIER_CLASSES],
    keys: BTreeSet<String>,
}

fn modifier_class(name: &str) -> Option<usize> {
    match name {
        "ctrl" | "control" => Some(0),
        "alt" | "option" => Some(1),
        "shift" => Some(2),
        "meta" | "command" | "cmd" | "super" | "win" | "windows" => Some(3),
        "fn" | "function" => Some(4),
        _ => None,
    }
}

fn key_alias(name: &str) -> &str {
    match name {
        "esc" => "escape",
        "return" => "enter",
        "spacebar" => "space",
        other => other,
    }
}

fn split_side(part: &str) -> (&str, Side) {
    if let Some(base) = part.strip_suffix("_left") {
        (base, Side::Left)
    } else if let Some(base) = part.strip_suffix("_right") {
        (base, Side::Right)
    } else {
        (part, Side::Any)
    }
}

fn parse(raw: &str) -> Option<Combo> {
    let mut combo = Combo {
        modifiers: [None; MODIFIER_CLASSES],
        keys: BTreeSet::new(),
    };
    for part in raw.split('+') {
        let part = part.trim().to_lowercase();
        if part.is_empty() {
            continue;
        }
        let (base, side) = split_side(&part);
        match modifier_class(base) {
            Some(class) => combo.modifiers[class] = Some(side),
            None => {
                combo.keys.insert(key_alias(&part).to_string());
            }
        }
    }
    let empty = combo.keys.is_empty() && combo.modifiers.iter().all(Option::is_none);
    (!empty).then_some(combo)
}

fn sides_overlap(a: Side, b: Side) -> bool {
    a == Side::Any || b == Side::Any || a == b
}

/// 两个快捷键是否会被同一次按键触发。空串不和任何快捷键冲突。
pub fn same_combo(a: &str, b: &str) -> bool {
    let (Some(a), Some(b)) = (parse(a), parse(b)) else {
        return false;
    };
    a.keys == b.keys
        && a.modifiers
            .iter()
            .zip(b.modifiers.iter())
            .all(|pair| match pair {
                (None, None) => true,
                (Some(x), Some(y)) => sides_overlap(*x, *y),
                _ => false,
            })
}

#[cfg(test)]
mod tests {
    use super::same_combo;

    #[test]
    fn aliases_and_order_do_not_matter() {
        assert!(same_combo("option+space", "alt+space"));
        assert!(same_combo("option+shift+space", "shift+alt+space"));
        assert!(same_combo("Ctrl+Space", "control+space"));
        assert!(same_combo("command+k", "meta+k"));
        assert!(same_combo("esc", "escape"));
    }

    #[test]
    fn different_keys_or_modifiers_are_different() {
        assert!(!same_combo("option+space", "option+shift+space"));
        assert!(!same_combo("ctrl+space", "ctrl+shift+space"));
        assert!(!same_combo("ctrl+shift+space", "ctrl+alt+space"));
        assert!(!same_combo("f2", "f3"));
        assert!(!same_combo("option+space", "space"));
    }

    #[test]
    fn sides_conflict_unless_both_named_and_different() {
        assert!(same_combo("option_left+space", "option+space"));
        assert!(same_combo("option_left+space", "option_left+space"));
        assert!(!same_combo("option_left+space", "option_right+space"));
        // 只有修饰键的组合（handy-keys 支持）
        assert!(same_combo("ctrl_right", "ctrl_right"));
        assert!(!same_combo("ctrl_right", "ctrl_left"));
    }

    #[test]
    fn empty_bindings_never_conflict() {
        assert!(!same_combo("", ""));
        assert!(!same_combo("", "option+space"));
        assert!(!same_combo(" + ", "option+space"));
    }
}
