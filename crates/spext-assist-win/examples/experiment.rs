//! 工作包 3 动手前的小实验：GitHub Actions 的 Windows runner 上能不能
//! 1. 启动记事本并让它到前台；2. 用 SendInput 往里打字；3. 用 UI Automation 读回文字和光标矩形；
//!    4. 装低级键盘钩子并收到按键；5. 钩子回调超时后会不会被系统静默摘掉；
//!    6.（有中文输入法时）中文输入法下 KEYEVENTF_UNICODE 写入会不会被吞、能不能收到 IME_SHOW / HIDE。
//!
//! 每一项都打印「OK / FAIL / SKIP + 细节」，不 panic；结束时按进程号结束自己启动的记事本。
//! 运行：`cargo run --example experiment`（只在 Windows 上有内容）。

#[cfg(not(windows))]
fn main() {
    println!("experiment: Windows only");
}

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use windows::core::{Interface, BOOL, BSTR, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, SAFEARRAY,
    };
    use windows::Win32::System::Ole::{
        SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
    };
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const MARK: usize = 0x5350_4558; // "SPEX"

    static KB_EVENTS: AtomicUsize = AtomicUsize::new(0);
    static KB_INJECTED: AtomicUsize = AtomicUsize::new(0);
    static KB_MARKED: AtomicUsize = AtomicUsize::new(0);
    static LAST_VK: AtomicU32 = AtomicU32::new(0);
    static SLOW_EVENTS: AtomicUsize = AtomicUsize::new(0);
    static SLOW_ARMED: AtomicUsize = AtomicUsize::new(0);
    static IME_SHOW: AtomicUsize = AtomicUsize::new(0);
    static IME_HIDE: AtomicUsize = AtomicUsize::new(0);
    static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
    static SLOW_THREAD: AtomicU32 = AtomicU32::new(0);

    fn line(item: &str, ok: Option<bool>, detail: impl AsRef<str>) {
        let tag = match ok {
            Some(true) => "OK  ",
            Some(false) => "FAIL",
            None => "SKIP",
        };
        println!("[{tag}] {item}: {}", detail.as_ref());
    }

    unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 {
            let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
            if wp.0 as u32 == WM_KEYDOWN || wp.0 as u32 == WM_SYSKEYDOWN {
                KB_EVENTS.fetch_add(1, Ordering::SeqCst);
                LAST_VK.store(k.vkCode, Ordering::SeqCst);
                if k.flags.0 & LLKHF_INJECTED.0 != 0 {
                    KB_INJECTED.fetch_add(1, Ordering::SeqCst);
                }
                if k.dwExtraInfo == MARK {
                    KB_MARKED.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
        unsafe { CallNextHookEx(None, code, wp, lp) }
    }

    /// 故意很慢的钩子：第一次按下时睡 3 秒，看系统会不会把它摘掉。
    unsafe extern "system" fn slow_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && (wp.0 as u32 == WM_KEYDOWN) {
            SLOW_EVENTS.fetch_add(1, Ordering::SeqCst);
            // 前 SLOW_ARMED 次按下各睡 2 秒
            let n = SLOW_ARMED.load(Ordering::SeqCst);
            if n > 0 {
                SLOW_ARMED.store(n - 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(2000));
            }
        }
        unsafe { CallNextHookEx(None, code, wp, lp) }
    }

    unsafe extern "system" fn win_event(
        _h: HWINEVENTHOOK,
        event: u32,
        _hwnd: HWND,
        _obj: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        if event == EVENT_OBJECT_IME_SHOW {
            IME_SHOW.fetch_add(1, Ordering::SeqCst);
        } else if event == EVENT_OBJECT_IME_HIDE {
            IME_HIDE.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn pump_thread(slow: bool) {
        std::thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            let hook = if slow {
                SLOW_THREAD.store(tid, Ordering::SeqCst);
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(slow_proc), None, 0)
            } else {
                HOOK_THREAD.store(tid, Ordering::SeqCst);
                let _ = SetWinEventHook(
                    EVENT_OBJECT_IME_SHOW,
                    EVENT_OBJECT_IME_CHANGE,
                    None,
                    Some(win_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), None, 0)
            };
            if let Err(e) = &hook {
                println!("hook install error (slow={slow}): {e}");
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if let Ok(h) = hook {
                let _ = UnhookWindowsHookEx(h);
            }
        });
    }

    fn key(vk: u16, up: bool, extra: usize) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    time: 0,
                    dwExtraInfo: extra,
                },
            },
        }
    }

    fn unicode(text: &str, extra: usize) -> Vec<INPUT> {
        let mut v = Vec::new();
        for u in text.encode_utf16() {
            for up in [false, true] {
                v.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0),
                            wScan: u,
                            dwFlags: if up {
                                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                            } else {
                                KEYEVENTF_UNICODE
                            },
                            time: 0,
                            dwExtraInfo: extra,
                        },
                    },
                });
            }
        }
        v
    }

    fn send(inputs: &[INPUT]) -> u32 {
        unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) }
    }

    fn tap(vk: u16) {
        send(&[key(vk, false, 0), key(vk, true, 0)]);
    }

    fn wait_until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(ms) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        f()
    }

    struct FindCtx {
        pid: u32,
        hwnd: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lp.0 as *mut FindCtx) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == ctx.pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            ctx.hwnd = hwnd;
            return BOOL(0);
        }
        BOOL(1)
    }

    fn find_window(pid: u32) -> Option<HWND> {
        let mut ctx = FindCtx {
            pid,
            hwnd: HWND::default(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        }
        (!ctx.hwnd.is_invalid()).then_some(ctx.hwnd)
    }

    fn foreground(hwnd: HWND) -> bool {
        unsafe {
            if GetForegroundWindow() == hwnd {
                return true;
            }
            let fg = GetForegroundWindow();
            let fg_tid = GetWindowThreadProcessId(fg, None);
            let me = GetCurrentThreadId();
            let attached =
                fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, true).as_bool();
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(me, fg_tid, false);
            }
            wait_until(1000, || GetForegroundWindow() == hwnd)
        }
    }

    fn rects(sa: *mut SAFEARRAY) -> Vec<[f64; 4]> {
        let mut out = Vec::new();
        if sa.is_null() {
            return out;
        }
        unsafe {
            let lo = SafeArrayGetLBound(sa, 1).unwrap_or(0);
            let hi = SafeArrayGetUBound(sa, 1).unwrap_or(-1);
            let mut vals = Vec::new();
            for i in lo..=hi {
                let mut v = 0f64;
                if SafeArrayGetElement(sa, &i, &mut v as *mut f64 as *mut _).is_ok() {
                    vals.push(v);
                }
            }
            let _ = SafeArrayDestroy(sa);
            for c in vals.chunks(4) {
                if c.len() == 4 {
                    out.push([c[0], c[1], c[2], c[3]]);
                }
            }
        }
        out
    }

    struct Read {
        control: i32,
        class: String,
        framework: String,
        password: bool,
        tp2: bool,
        tp: bool,
        before: String,
        zero: Vec<[f64; 4]>,
        prev: Vec<[f64; 4]>,
        font: Option<f64>,
        ms: f64,
        composition: Option<bool>,
    }

    fn uia_read(uia: &IUIAutomation) -> Result<Read, String> {
        let t = Instant::now();
        unsafe {
            let el = uia
                .GetFocusedElement()
                .map_err(|e| format!("focused: {e}"))?;
            let control = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
            let class = el
                .CurrentClassName()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let framework = el
                .CurrentFrameworkId()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let password = el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
            let tp2: Option<IUIAutomationTextPattern2> =
                el.GetCurrentPatternAs(UIA_TextPattern2Id).ok();
            let tp: Option<IUIAutomationTextPattern> =
                el.GetCurrentPatternAs(UIA_TextPatternId).ok();
            let caret: Option<IUIAutomationTextRange> = if let Some(p) = &tp2 {
                let mut active = BOOL(0);
                p.GetCaretRange(&mut active).ok()
            } else if let Some(p) = &tp {
                p.GetSelection().ok().and_then(|arr| arr.GetElement(0).ok())
            } else {
                None
            };
            let mut r = Read {
                control,
                class,
                framework,
                password,
                tp2: tp2.is_some(),
                tp: tp.is_some(),
                before: String::new(),
                zero: vec![],
                prev: vec![],
                font: None,
                ms: 0.0,
                composition: None,
            };
            if let Ok(te) =
                el.GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId)
            {
                r.composition = Some(te.GetActiveComposition().is_ok());
            }
            if let Some(c) = caret {
                if let Ok(b) = c.Clone() {
                    let _ = b.MoveEndpointByUnit(
                        TextPatternRangeEndpoint_Start,
                        TextUnit_Character,
                        -200,
                    );
                    let _ = b.MoveEndpointByRange(
                        TextPatternRangeEndpoint_End,
                        &c,
                        TextPatternRangeEndpoint_Start,
                    );
                    r.before = b
                        .GetText(-1)
                        .map(|s: BSTR| s.to_string())
                        .unwrap_or_default();
                }
                r.zero = c.GetBoundingRectangles().map(rects).unwrap_or_default();
                if let Ok(p) = c.Clone() {
                    let _ = p.MoveEndpointByUnit(
                        TextPatternRangeEndpoint_Start,
                        TextUnit_Character,
                        -1,
                    );
                    let _ = p.MoveEndpointByRange(
                        TextPatternRangeEndpoint_End,
                        &c,
                        TextPatternRangeEndpoint_Start,
                    );
                    r.prev = p.GetBoundingRectangles().map(rects).unwrap_or_default();
                    if let Ok(v) = p.GetAttributeValue(UIA_FontSizeAttributeId) {
                        r.font = f64::try_from(&v).ok();
                    }
                }
            }
            r.ms = t.elapsed().as_secs_f64() * 1000.0;
            Ok(r)
        }
    }

    fn report_read(label: &str, r: &Result<Read, String>, expect: &str) -> bool {
        match r {
            Ok(r) => {
                let ok = r.before.ends_with(expect);
                line(
                    label,
                    Some(ok),
                    format!(
                        "control={} class={:?} fw={:?} password={} tp2={} tp={} before(tail)={:?} zero={:?} prev={:?} font={:?} composition={:?} {:.1}ms",
                        r.control,
                        r.class,
                        r.framework,
                        r.password,
                        r.tp2,
                        r.tp,
                        r.before.chars().rev().take(40).collect::<String>().chars().rev().collect::<String>(),
                        r.zero,
                        r.prev,
                        r.font,
                        r.composition,
                        r.ms
                    ),
                );
                ok
            }
            Err(e) => {
                line(label, Some(false), e);
                false
            }
        }
    }

    fn system_caret(hwnd: HWND) -> String {
        unsafe {
            let tid = GetWindowThreadProcessId(hwnd, None);
            let mut gi = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(tid, &mut gi).is_ok() {
                format!(
                    "hwndCaret={:?} rcCaret=({},{},{},{}) focus={:?}",
                    gi.hwndCaret.0,
                    gi.rcCaret.left,
                    gi.rcCaret.top,
                    gi.rcCaret.right,
                    gi.rcCaret.bottom,
                    gi.hwndFocus.0
                )
            } else {
                "GetGUIThreadInfo failed".into()
            }
        }
    }

    pub fn run() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        println!("== SPEXT 工作包 3 实验 ==");
        // 会话和桌面
        unsafe {
            let fg = GetForegroundWindow();
            line(
                "foreground at start",
                Some(!fg.is_invalid()),
                format!("{:?}", fg.0),
            );
            let mut lii = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            let _ = GetLastInputInfo(&mut lii);
            line("GetLastInputInfo", Some(true), format!("{}", lii.dwTime));
        }
        match std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Control Panel\Desktop",
                "/v",
                "LowLevelHooksTimeout",
            ])
            .output()
        {
            Ok(o) => line(
                "LowLevelHooksTimeout",
                None,
                String::from_utf8_lossy(&o.stdout).trim().replace('\n', " "),
            ),
            Err(e) => line("LowLevelHooksTimeout", None, e.to_string()),
        }

        pump_thread(false);
        let installed = wait_until(2000, || HOOK_THREAD.load(Ordering::SeqCst) != 0);
        line(
            "hook thread",
            Some(installed),
            "WH_KEYBOARD_LL installed on a thread with GetMessage loop",
        );

        // 记事本
        let t = Instant::now();
        let mut child = match std::process::Command::new("notepad.exe").spawn() {
            Ok(c) => c,
            Err(e) => {
                line("launch notepad", Some(false), e.to_string());
                return;
            }
        };
        let pid = child.id();
        let mut hwnd = None;
        wait_until(10_000, || {
            hwnd = find_window(pid);
            hwnd.is_some()
        });
        let Some(hwnd) = hwnd else {
            line("notepad window", Some(false), format!("pid {pid}"));
            let _ = child.kill();
            return;
        };
        line(
            "notepad window",
            Some(true),
            format!(
                "pid {pid} hwnd {:?} {:.0}ms",
                hwnd.0,
                t.elapsed().as_secs_f64() * 1000.0
            ),
        );
        let fg = foreground(hwnd);
        line(
            "notepad foreground",
            Some(fg),
            format!("fg={:?}", unsafe { GetForegroundWindow() }.0),
        );
        std::thread::sleep(Duration::from_millis(500));

        // 打字：VK 字母（像用户）
        let before_events = KB_EVENTS.load(Ordering::SeqCst);
        for vk in [0x48u16, 0x45, 0x4C, 0x4C, 0x4F] {
            tap(vk);
        }
        tap(VK_SPACE.0);
        let n = send(&unicode("SPEXT", 0));
        std::thread::sleep(Duration::from_millis(300));
        let got = KB_EVENTS.load(Ordering::SeqCst) - before_events;
        line(
            "hook receives SendInput",
            Some(got >= 11),
            format!(
                "downs seen={got} (expect 11) injected={} marked={} sendinput_ret={n}",
                KB_INJECTED.load(Ordering::SeqCst),
                KB_MARKED.load(Ordering::SeqCst)
            ),
        );
        let marked_before = KB_MARKED.load(Ordering::SeqCst);
        send(&unicode(" 你好", MARK));
        std::thread::sleep(Duration::from_millis(300));
        line(
            "dwExtraInfo marker visible in hook",
            Some(KB_MARKED.load(Ordering::SeqCst) - marked_before == 3),
            format!("{}", KB_MARKED.load(Ordering::SeqCst) - marked_before),
        );

        // UIA
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: Result<IUIAutomation, _> =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
        match &uia {
            Ok(u) => {
                if let Ok(u2) = u.cast::<IUIAutomation2>() {
                    unsafe {
                        let _ = u2.SetConnectionTimeout(1000);
                        let _ = u2.SetTransactionTimeout(500);
                    }
                }
                let r = uia_read(u);
                report_read("UIA read notepad", &r, "Hello SPEXT 你好");
            }
            Err(e) => line("UIA CoCreateInstance", Some(false), e.to_string()),
        }
        line("system caret (GetGUIThreadInfo)", None, system_caret(hwnd));

        // 慢钩子：超时几次会被摘掉？每一轮让它超时一次，再看它还收不收得到按键
        pump_thread(true);
        wait_until(2000, || SLOW_THREAD.load(Ordering::SeqCst) != 0);
        std::thread::sleep(Duration::from_millis(200));
        let mut removed_after = None;
        for round in 1..=5 {
            SLOW_ARMED.store(1, Ordering::SeqCst);
            let t = Instant::now();
            tap(VK_END.0);
            let key_ms = t.elapsed().as_secs_f64() * 1000.0;
            std::thread::sleep(Duration::from_millis(2500));
            let slow_before = SLOW_EVENTS.load(Ordering::SeqCst);
            let fast_before = KB_EVENTS.load(Ordering::SeqCst);
            SLOW_ARMED.store(0, Ordering::SeqCst);
            for _ in 0..3 {
                tap(VK_END.0);
            }
            std::thread::sleep(Duration::from_millis(500));
            let slow_after = SLOW_EVENTS.load(Ordering::SeqCst) - slow_before;
            let fast_after = KB_EVENTS.load(Ordering::SeqCst) - fast_before;
            line(
                "slow hook round",
                None,
                format!("round {round}: SendInput blocked {key_ms:.0}ms; afterwards slow hook saw {slow_after}/3, normal hook {fast_after}/3"),
            );
            if slow_after == 0 {
                removed_after = Some(round);
                break;
            }
        }
        line(
            "slow hook silently removed after timeouts",
            Some(removed_after.is_some()),
            match removed_after {
                Some(n) => format!("removed after {n} timeout(s), no notification"),
                None => "still installed after 5 timeouts".into(),
            },
        );

        // 中文输入法（有就试）
        unsafe {
            let layouts = {
                let n = GetKeyboardLayoutList(None);
                let mut v = vec![HKL::default(); n.max(0) as usize];
                GetKeyboardLayoutList(Some(&mut v));
                v
            };
            let list: Vec<String> = layouts
                .iter()
                .map(|h| format!("{:08X}", h.0 as usize))
                .collect();
            line("keyboard layouts", None, list.join(" "));
            let zh = layouts
                .iter()
                .find(|h| (h.0 as usize & 0xFFFF) == 0x0804)
                .copied();
            match zh {
                None => line("Chinese IME", None, "no 0804 layout installed"),
                Some(h) => {
                    let _ = PostMessageW(
                        Some(hwnd),
                        WM_INPUTLANGCHANGEREQUEST,
                        WPARAM(0),
                        LPARAM(h.0 as isize),
                    );
                    std::thread::sleep(Duration::from_millis(500));
                    let tid = GetWindowThreadProcessId(hwnd, None);
                    let cur = GetKeyboardLayout(tid);
                    line(
                        "switch notepad to 0804",
                        Some((cur.0 as usize & 0xFFFF) == 0x0804),
                        format!("{:08X}", cur.0 as usize),
                    );
                    {
                        use spext_core::autocomplete::assist::ContextReader;
                        let mut r = spext_assist_win::WinReader::new();
                        line(
                            "input source (zh, default mode)",
                            None,
                            format!("{:?}", r.input_source()),
                        );
                        tap(VK_SHIFT.0);
                        std::thread::sleep(Duration::from_millis(300));
                        line(
                            "input source after Shift (zh, English mode?)",
                            None,
                            format!("{:?}", r.input_source()),
                        );
                        tap(VK_SHIFT.0);
                        std::thread::sleep(Duration::from_millis(300));
                        line(
                            "input source after Shift again",
                            None,
                            format!("{:?}", r.input_source()),
                        );
                    }
                    // Unicode 写入
                    tap(VK_END.0);
                    send(&unicode("测试abc", MARK));
                    std::thread::sleep(Duration::from_millis(500));
                    if let Ok(u) = &uia {
                        let r = uia_read(u);
                        report_read("unicode SendInput under zh IME", &r, "测试abc");
                    }
                    // 拼音
                    let show0 = IME_SHOW.load(Ordering::SeqCst);
                    for vk in [0x4Eu16, 0x49, 0x48, 0x41, 0x4F] {
                        tap(vk);
                    }
                    std::thread::sleep(Duration::from_millis(500));
                    if let Ok(u) = &uia {
                        let r = uia_read(u);
                        if let Ok(r) = &r {
                            line(
                                "composition while typing pinyin",
                                None,
                                format!(
                                    "composition={:?} tail={:?}",
                                    r.composition,
                                    r.before.chars().rev().take(10).collect::<String>()
                                ),
                            );
                        }
                    }
                    tap(VK_SPACE.0);
                    std::thread::sleep(Duration::from_millis(500));
                    if let Ok(u) = &uia {
                        let r = uia_read(u);
                        report_read("pinyin nihao+space commits 你好", &r, "你好");
                    }
                    line(
                        "IME_SHOW / IME_HIDE events",
                        None,
                        format!(
                            "show={} hide={}",
                            IME_SHOW.load(Ordering::SeqCst) - show0,
                            IME_HIDE.load(Ordering::SeqCst)
                        ),
                    );
                }
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        line("cleanup", Some(true), format!("killed notepad pid {pid}"));
        unsafe {
            let _ = PostThreadMessageW(
                HOOK_THREAD.load(Ordering::SeqCst),
                WM_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
            let _ = PostThreadMessageW(
                SLOW_THREAD.load(Ordering::SeqCst),
                WM_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
        }
        let _ = PCWSTR::null();
        println!("== done ==");
    }
}
