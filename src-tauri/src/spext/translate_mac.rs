//! 文字翻译（M4）的 macOS 实现：读选区用辅助功能（`ax::read_selection`），读不到时模拟 ⌘C
//! （先存下剪贴板，读完还原）；替换用 ⌘V（同样存下、还原剪贴板，不加尾随空格、不自动发送）。
//! 流程和「对不上就不动」的判断在 `spext_core::translate::selection`。
//!
//! ⌘C / ⌘V 按的是 ANSI 键位（kVK_ANSI_C / kVK_ANSI_V），和联想补全写入（`assist_mac`）一样；
//! Dvorak 这类把 C、V 挪了位置的布局可能按错键【推断，没在本机验证】，按错时读不到内容，
//! 流程按「读不到」处理、不动用户的内容。

use super::assist_mac::{
    clipboard_text, insert_paste, kCGEventFlagMaskCommand, restore_clipboard, set_clipboard_text,
    snapshot_clipboard, tap_key,
};
use spext_core::translate::selection::{Copied, SelectionHost, Snapshot};
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// 按 ⌘C 后最多等多久剪贴板变化（应用处理复制一般几十毫秒）。
const COPY_WAIT: Duration = Duration::from_millis(400);
const K_VK_ANSI_C: u16 = 8;

pub struct MacSelection {
    _app: AppHandle,
}

impl MacSelection {
    pub fn new(app: AppHandle) -> Self {
        Self { _app: app }
    }
}

impl SelectionHost for MacSelection {
    fn read(&mut self, with_value: bool) -> Option<Snapshot> {
        super::ax::read_selection(with_value)
    }

    fn copy_selection(&mut self) -> Copied {
        let Some((saved, before)) = snapshot_clipboard() else {
            return Copied::Failed("clipboard unavailable".into());
        };
        if let Err(e) = tap_key(K_VK_ANSI_C, kCGEventFlagMaskCommand) {
            return Copied::Failed(e);
        }
        let deadline = Instant::now() + COPY_WAIT;
        loop {
            std::thread::sleep(Duration::from_millis(20));
            match clipboard_text() {
                Some((text, count)) if count != before => {
                    // 读完还原用户原来的剪贴板（期间用户自己又复制了就不动）
                    restore_clipboard(saved, count);
                    return match text {
                        Some(t) => Copied::Text(t),
                        // 复制到的不是文字（图片、文件）
                        None => Copied::Nothing,
                    };
                }
                Some(_) if Instant::now() < deadline => continue,
                Some(_) => return Copied::Nothing,
                None => return Copied::Failed("clipboard unavailable".into()),
            }
        }
    }

    fn select_all(&mut self) -> Result<(), String> {
        if super::ax::select_all() {
            // 让应用更新选区
            std::thread::sleep(Duration::from_millis(30));
            Ok(())
        } else {
            Err("could not select the whole field".into())
        }
    }

    fn replace(&mut self, text: &str) -> Result<(), String> {
        insert_paste(text)?;
        // 给应用一点时间把粘贴的文字写进控件，之后再读回来核对
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }

    fn to_clipboard(&mut self, text: &str) -> Result<(), String> {
        set_clipboard_text(text.to_string())
            .then_some(())
            .ok_or_else(|| "clipboard unavailable".to_string())
    }
}
