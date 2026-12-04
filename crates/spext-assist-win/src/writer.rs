//! `TextWriter` 的 Windows 实现：`SendInput`（`KEYEVENTF_UNICODE`）或借剪贴板粘贴。
//!
//! 所有合成的按键都带 [`keymap::MARK`]，我们的钩子认得出、放行、不当成用户在打字。
//!
//! 修饰键：按词接受键是 Alt+→ 时，→ 被钩子吞了，系统看到的是「Alt 按下、Alt 抬起」中间没有别的键，用户
//! 松开 Alt 时会激活菜单栏（CI 上记事本因此吃掉了写进去的第一个字）。做法：
//!
//! 1. 钩子吞了这个键后马上（在钩子线程上，不在回调里）发一个「遮罩键」（没分配的 0xE8，AutoHotkey 也这么
//!    做）：Alt 按下和抬起之间夹了一个别的键，就不激活菜单（[`mask_alt`]）。
//! 2. 写字时用户还按着 Alt，发的字会变成 `WM_SYSCHAR`：**等用户自己松开 Alt**（最多 [`ALT_WAIT`]）再写。
//! 3. 等不到（用户一直按着）才注入一个 Alt 抬起。不把 Alt 按回去：按回去的 Alt 可能一直卡着。
//!
//! Ctrl 按着（Ctrl+→ 当接受键）时先抬起再写，同样不按回去；Ctrl 不会激活菜单。

use crate::keymap::{self, Stroke, MARK, VK_BACK, VK_CONTROL, VK_MENU, VK_RETURN};
use spext_core::autocomplete::assist::{Binding, InsertMethod, TextWriter};
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
    VIRTUAL_KEY,
};

/// 遮罩键：没有分配用途的虚拟键码，只用来打断「Alt 按下又松开」。
const VK_MASK: u32 = 0xE8;
const CF_UNICODETEXT: u32 = 13;
/// 粘贴后等多久放回原来的剪贴板。
const PASTE_RESTORE_MS: u64 = 250;
/// 剪贴板里超过这么大的就不备份（也就不粘贴，免得复制大块数据）。
const MAX_BACKUP_BYTES: usize = 16 << 20;

fn vk_input(vk: u32, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if keymap::is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) } as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk as u16),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARK,
            },
        },
    }
}

fn unit_input(u: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: u,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARK,
            },
        },
    }
}

fn tap(out: &mut Vec<INPUT>, vk: u32) {
    out.push(vk_input(vk, false));
    out.push(vk_input(vk, true));
}

fn held(vk: u32) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// 用户还按着 Alt 时补一个遮罩键（钩子吞了 Alt+→ 之后马上调，见 `hook`）：系统就不会把之后的 Alt 抬起当成
/// 「单独敲了 Alt」去激活菜单栏。
pub(crate) fn mask_alt() {
    if held(VK_MENU) {
        let mut mask = Vec::with_capacity(2);
        tap(&mut mask, VK_MASK);
        let _ = send(&mask);
    }
}

/// 用户按着 Alt 时最多等多久让他自己松开。
const ALT_WAIT: Duration = Duration::from_millis(1500);

/// 把 `payload` 包起来：用户按着 Alt 时先发遮罩键、等他松开；Ctrl 先抬起；写完不按回去（见模块说明）。
fn wrapped(payload: Vec<INPUT>) -> Vec<INPUT> {
    let mut out = Vec::with_capacity(payload.len() + 6);
    if held(VK_MENU) {
        let mut mask = Vec::with_capacity(2);
        tap(&mut mask, VK_MASK);
        let _ = send(&mask);
        let start = std::time::Instant::now();
        while held(VK_MENU) && start.elapsed() < ALT_WAIT {
            std::thread::sleep(Duration::from_millis(5));
        }
        if held(VK_MENU) {
            out.push(vk_input(VK_MENU, true));
        }
    }
    if held(VK_CONTROL) {
        out.push(vk_input(VK_CONTROL, true));
    }
    out.extend(payload);
    out
}

/// 一次 `SendInput` 发完（系统保证这一批不和用户的按键交错）。
fn send(inputs: &[INPUT]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    let n = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if n as usize == inputs.len() {
        Ok(())
    } else {
        Err(format!(
            "SendInput sent {n} of {} events (blocked by UIPI or another program)",
            inputs.len()
        ))
    }
}

/// 文字 → 按键（换行发回车键）。
pub fn text_inputs(text: &str) -> Vec<INPUT> {
    let mut out = Vec::new();
    for s in keymap::strokes(text) {
        match s {
            Stroke::Unit(u) => {
                out.push(unit_input(u, false));
                out.push(unit_input(u, true));
            }
            Stroke::Enter => tap(&mut out, VK_RETURN),
        }
    }
    out
}

/// 剪贴板里的一项（只备份 `HGLOBAL` 类的格式；位图句柄、元文件等 GDI 对象跳过）。
struct Saved {
    format: u32,
    bytes: Vec<u8>,
}

fn is_hglobal_format(f: u32) -> bool {
    !matches!(
        f,
        2 | 3 | 9 | 14 // CF_BITMAP、CF_METAFILEPICT、CF_PALETTE、CF_ENHMETAFILE
            | 0x80 | 0x82 | 0x83 | 0x8E // CF_OWNERDISPLAY、CF_DSP*
            | 0x200..=0x3FF // CF_PRIVATEFIRST..CF_GDIOBJLAST
    )
}

struct Clipboard;

impl Clipboard {
    fn open() -> Option<Clipboard> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Clipboard);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn backup() -> Option<Vec<Saved>> {
    let _c = Clipboard::open()?;
    let mut out = Vec::new();
    let mut total = 0usize;
    let mut f = 0u32;
    loop {
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            break;
        }
        if !is_hglobal_format(f) {
            continue;
        }
        unsafe {
            let Ok(h) = GetClipboardData(f) else {
                continue;
            };
            let g = HGLOBAL(h.0);
            let size = GlobalSize(g);
            if size == 0 {
                continue;
            }
            total += size;
            if total > MAX_BACKUP_BYTES {
                return None;
            }
            let p = GlobalLock(g);
            if p.is_null() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(p as *const u8, size).to_vec();
            let _ = GlobalUnlock(g);
            out.push(Saved { format: f, bytes });
        }
    }
    Some(out)
}

fn global_from(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).ok()?;
        let p = GlobalLock(g);
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as *mut u8, bytes.len());
        let _ = GlobalUnlock(g);
        Some(g)
    }
}

fn put(format: u32, bytes: &[u8]) -> bool {
    let Some(g) = global_from(bytes) else {
        return false;
    };
    unsafe {
        if SetClipboardData(format, Some(HANDLE(g.0))).is_ok() {
            true
        } else {
            let _ = GlobalFree(Some(g));
            false
        }
    }
}

fn register(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(windows::core::PCWSTR(w.as_ptr())) }
}

/// 放联想文字（剪贴板历史、云剪贴板、剪贴板监视程序都跳过）。返回之后的序号。
fn set_text(text: &str) -> Option<u32> {
    let _c = Clipboard::open()?;
    unsafe { EmptyClipboard().ok()? };
    let mut w: Vec<u8> = Vec::new();
    for u in text.encode_utf16().chain(Some(0)) {
        w.extend_from_slice(&u.to_le_bytes());
    }
    if !put(CF_UNICODETEXT, &w) {
        return None;
    }
    let zero = 0u32.to_le_bytes();
    put(
        register("ExcludeClipboardContentFromMonitorProcessing"),
        &zero,
    );
    put(register("CanIncludeInClipboardHistory"), &zero);
    put(register("CanUploadToCloudClipboard"), &zero);
    drop(_c);
    Some(unsafe { GetClipboardSequenceNumber() })
}

fn restore(saved: &[Saved]) {
    let Some(_c) = Clipboard::open() else {
        return;
    };
    unsafe {
        let _ = EmptyClipboard();
    }
    for s in saved {
        put(s.format, &s.bytes);
    }
}

/// 剪贴板里的文字（CF_UNICODETEXT），没有文字为 `None`。
pub(crate) fn read_text() -> Option<String> {
    let _c = Clipboard::open()?;
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT).ok()?;
        let g = HGLOBAL(h.0);
        let size = GlobalSize(g) / 2;
        let p = GlobalLock(g) as *const u16;
        if p.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(p, size);
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        let s = String::from_utf16_lossy(&units[..end]);
        let _ = GlobalUnlock(g);
        Some(s)
    }
}

/// 模拟 Ctrl+C 读选中的文字（文字翻译读不到选区时用），读完还原剪贴板。
/// 剪贴板没变（没有选中）返回 `Ok(None)`。
pub(crate) fn copy_selection(wait: Duration) -> Result<Option<String>, String> {
    let saved = backup().ok_or("clipboard busy or too large")?;
    let before = unsafe { GetClipboardSequenceNumber() };
    let mut keys = Vec::new();
    keys.push(vk_input(VK_CONTROL, false));
    tap(&mut keys, 0x43); // C
    keys.push(vk_input(VK_CONTROL, true));
    send(&wrapped(keys))?;
    let deadline = std::time::Instant::now() + wait;
    loop {
        std::thread::sleep(Duration::from_millis(20));
        let now = unsafe { GetClipboardSequenceNumber() };
        if now != before {
            // 应用可能分几次写剪贴板（先清空、再放各种格式）：稍等一下再读
            std::thread::sleep(Duration::from_millis(30));
            let text = read_text();
            restore(&saved);
            return Ok(text);
        }
        if std::time::Instant::now() >= deadline {
            return Ok(None);
        }
    }
}

/// 把文字放进剪贴板给用户自己粘贴（不标成「不进剪贴板历史」）。
pub(crate) fn put_text(text: &str) -> Result<(), String> {
    let _c = Clipboard::open().ok_or("clipboard busy")?;
    unsafe { EmptyClipboard().map_err(|e| e.to_string())? };
    let mut w: Vec<u8> = Vec::new();
    for u in text.encode_utf16().chain(Some(0)) {
        w.extend_from_slice(&u.to_le_bytes());
    }
    put(CF_UNICODETEXT, &w)
        .then_some(())
        .ok_or_else(|| "could not set the clipboard".to_string())
}

pub struct WinWriter;

impl Default for WinWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl WinWriter {
    pub fn new() -> Self {
        WinWriter
    }

    pub(crate) fn paste(&mut self, text: &str) -> Result<(), String> {
        let saved = backup().ok_or("clipboard busy or too large")?;
        let seq = set_text(text).ok_or("could not set the clipboard")?;
        let mut keys = Vec::new();
        keys.push(vk_input(VK_CONTROL, false));
        tap(&mut keys, 0x56); // V
        keys.push(vk_input(VK_CONTROL, true));
        // Ctrl 已经按着时 wrapped 会先抬起它，这里自己按下、抬起
        let r = send(&wrapped(keys));
        std::thread::sleep(Duration::from_millis(PASTE_RESTORE_MS));
        // 这期间用户自己复制过（序号变了）就不碰
        if unsafe { GetClipboardSequenceNumber() } == seq {
            restore(&saved);
        }
        r
    }
}

impl TextWriter for WinWriter {
    fn insert(&mut self, text: &str, method: InsertMethod) -> Result<(), String> {
        match method {
            InsertMethod::Keys => send(&wrapped(text_inputs(text))),
            InsertMethod::Paste => self.paste(text),
        }
    }

    fn delete_backward(&mut self, chars: usize) -> Result<(), String> {
        let mut keys = Vec::new();
        for _ in 0..chars.min(10_000) {
            tap(&mut keys, VK_BACK);
        }
        send(&wrapped(keys))
    }

    fn press(&mut self, key: Binding) -> Result<(), String> {
        let Some((vk, alt, ctrl)) = keymap::binding_keys(key) else {
            return Ok(());
        };
        // 用户还按着修饰键就只补这个键；已经松开就连修饰键一起补
        let add_alt = alt && !held(VK_MENU);
        let add_ctrl = ctrl && !held(VK_CONTROL);
        let mut keys = Vec::new();
        if add_ctrl {
            keys.push(vk_input(VK_CONTROL, false));
        }
        if add_alt {
            keys.push(vk_input(VK_MENU, false));
        }
        tap(&mut keys, vk);
        if add_alt {
            keys.push(vk_input(VK_MENU, true));
        }
        if add_ctrl {
            keys.push(vk_input(VK_CONTROL, true));
        }
        send(&keys)
    }
}
