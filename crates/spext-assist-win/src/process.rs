//! 前台窗口、进程的 exe 名、进程的完整性级别（认出管理员窗口）。

use std::collections::HashMap;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
};

/// 前台窗口。
#[derive(Debug, Clone, Copy)]
pub struct Foreground {
    #[allow(dead_code)]
    pub hwnd: HWND,
    /// 有键盘焦点的子窗口（拿不到就是 `hwnd`）
    pub focus: HWND,
    pub pid: u32,
    pub tid: u32,
}

pub fn foreground() -> Option<Foreground> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let mut gi = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let focus = if GetGUIThreadInfo(tid, &mut gi).is_ok() && !gi.hwndFocus.is_invalid() {
            gi.hwndFocus
        } else {
            hwnd
        };
        Some(Foreground {
            hwnd,
            focus,
            pid,
            tid,
        })
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32) -> Option<Handle> {
    unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .map(Handle)
    }
}

/// 进程的可执行文件完整路径（管理员进程也拿得到：只要 `PROCESS_QUERY_LIMITED_INFORMATION`）。
pub fn exe_path(pid: u32) -> Option<String> {
    let h = open(pid)?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()?;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// 路径 → （exe 名小写，给人看的名字）。
pub fn names(path: &str) -> (String, String) {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let id = file.to_lowercase();
    let name = file
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file)
        .to_string();
    (id, name)
}

fn token_integrity(process: HANDLE) -> Option<u32> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let token = Handle(token);
        let mut len = 0u32;
        let _ = GetTokenInformation(token.0, TokenIntegrityLevel, None, 0, &mut len);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        GetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            Some(buf.as_mut_ptr().cast()),
            len,
            &mut len,
        )
        .ok()?;
        let label = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        let sid = label.Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        if count == 0 {
            return None;
        }
        Some(*GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

/// 本进程的完整性级别（普通 0x2000，管理员 0x3000）。
pub fn own_integrity() -> u32 {
    unsafe { token_integrity(GetCurrentProcess()).unwrap_or(0x2000) }
}

/// 进程的完整性级别比 `own` 高（管理员窗口）。打不开令牌的（系统进程、受保护进程）也算高。
pub fn is_higher(pid: u32, own: u32) -> bool {
    match open(pid).and_then(|h| token_integrity(h.0)) {
        Some(il) => il > own,
        None => true,
    }
}

/// 进程号 → exe 名、完整性级别（按进程号缓存；进程号会被复用，缓存条目带路径校验太贵，定期整个清掉）。
#[derive(Default)]
pub struct Cache {
    names: HashMap<u32, (String, String, bool)>,
    own: Option<u32>,
}

impl Cache {
    /// （exe 名小写，名字，权限比我们高）
    pub fn get(&mut self, pid: u32) -> (String, String, bool) {
        if self.names.len() > 256 {
            self.names.clear();
        }
        let own = *self.own.get_or_insert_with(own_integrity);
        self.names
            .entry(pid)
            .or_insert_with(|| {
                let (id, name) = exe_path(pid).map(|p| names(&p)).unwrap_or_default();
                (id, name, is_higher(pid, own))
            })
            .clone()
    }
}
