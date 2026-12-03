//! 兼容表探测（工作包 3）：在 runner 上预装的应用里打字，看 `WinReader` 能不能读到文字、光标矩形和来源、
//! 字号、耗时，`WinWriter` 的按键写入能不能写进去；有中文输入法时再试一次中文模式下的写入。
//!
//! 每个应用自己启动、按进程号连子进程一起结束。结果打印成 Markdown 表，也写进 `$GITHUB_STEP_SUMMARY`。
//! 探测失败不算错（退出码总是 0）：这是记录，不是检查。
//!
//! 运行：`cargo run --example compat`（只在 Windows 上有内容）。

#[cfg(not(windows))]
fn main() {
    println!("compat: Windows only");
}

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use spext_assist_win::testkit::{self, Launched};
    use spext_assist_win::{WinReader, WinWriter};
    use spext_core::autocomplete::assist::{
        ContextReader, Field, FieldKind, InsertMethod, TextWriter,
    };
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};

    const TYPED: &str = "hello world";

    struct Target {
        name: String,
        cmd: Command,
        /// 找窗口：按启动的进程号，或者按标题里的字
        title: Option<&'static str>,
        settle_ms: u64,
    }

    #[derive(Default)]
    struct Row {
        app: String,
        exe: String,
        role: String,
        kind: String,
        read_ok: String,
        caret: String,
        font: String,
        read_ms: String,
        write: String,
        zh_write: String,
        note: String,
    }

    fn page(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        let html = format!(
            "<!doctype html><html><head><meta charset=utf-8><title>SPEXT compat</title>\
             <style>body{{font:16px sans-serif;margin:24px}}textarea,input,div{{width:600px;font:16px sans-serif}}\
             div[contenteditable]{{border:1px solid #888;min-height:80px;padding:4px}}</style></head>\
             <body>{body}</body></html>"
        );
        let _ = std::fs::write(&p, html);
        p
    }

    fn file_url(p: &Path) -> String {
        format!("file:///{}", p.display().to_string().replace('\\', "/"))
    }

    fn browser(name: &str, exe: &str, url: &str, profile: &Path) -> Option<Target> {
        if !Path::new(exe).exists() {
            return None;
        }
        let mut cmd = Command::new(exe);
        cmd.arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-features=msEdgeSyncConsent,EdgeCollections",
                &format!("--app={url}"),
            ]);
        Some(Target {
            name: name.into(),
            cmd,
            title: Some("SPEXT compat"),
            settle_ms: 3000,
        })
    }

    fn powershell(name: &str, script: &str) -> Target {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-STA", "-Command", script]);
        Target {
            name: name.into(),
            cmd,
            title: Some("SPEXT compat"),
            settle_ms: 2500,
        }
    }

    fn targets(dir: &Path) -> Vec<Target> {
        let input = file_url(&page(
            dir,
            "input.html",
            "<input id=e autofocus><script>e.focus()</script>",
        ));
        let textarea = file_url(&page(
            dir,
            "textarea.html",
            "<textarea id=e rows=5 autofocus></textarea><script>e.focus()</script>",
        ));
        let editable = file_url(&page(
            dir,
            "editable.html",
            "<div id=e contenteditable=true></div><script>e.focus()</script>",
        ));
        // 反例：不能编辑、但拿得到焦点的元素，应该判成「不是输入框」（不出灰字、不吞 Tab）
        let readonly = file_url(&page(
            dir,
            "readonly.html",
            "<textarea id=e rows=5 readonly>some text</textarea><script>e.focus()</script>",
        ));
        let focusable = file_url(&page(
            dir,
            "focusable.html",
            "<div id=e tabindex=0>some text</div><script>e.focus()</script>",
        ));
        let mut v = vec![Target {
            name: "记事本".into(),
            cmd: Command::new("notepad.exe"),
            title: None,
            settle_ms: 800,
        }];
        let wordpad = r"C:\Program Files\Windows NT\Accessories\wordpad.exe";
        if Path::new(wordpad).exists() {
            v.push(Target {
                name: "写字板".into(),
                cmd: Command::new(wordpad),
                title: None,
                settle_ms: 1500,
            });
        }
        let form = |ctl: &str| {
            format!(
                "Add-Type -AssemblyName System.Windows.Forms; $f=New-Object Windows.Forms.Form; $f.Text='SPEXT compat'; \
                 $t=New-Object Windows.Forms.{ctl}; $t.Multiline=$true; $t.Dock='Fill'; $t.Font=New-Object Drawing.Font('Segoe UI',12); \
                 $f.Controls.Add($t); $f.Add_Shown({{$f.Activate(); $t.Focus()}}); [Windows.Forms.Application]::Run($f)"
            )
        };
        v.push(powershell("WinForms TextBox", &form("TextBox")));
        v.push(powershell("WinForms RichTextBox", &form("RichTextBox")));
        v.push(powershell(
            "WPF TextBox",
            "Add-Type -AssemblyName PresentationFramework; $w=New-Object Windows.Window; $w.Title='SPEXT compat'; \
             $w.Width=700; $w.Height=300; $t=New-Object Windows.Controls.TextBox; $t.FontSize=16; $t.AcceptsReturn=$true; \
             $w.Content=$t; $w.Add_ContentRendered({$w.Activate(); [Windows.Input.Keyboard]::Focus($t)}); [void]$w.ShowDialog()",
        ));
        let edge = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
        let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
        for (bname, exe) in [("Edge", edge), ("Chrome", chrome)] {
            for (kind, url) in [
                ("<input>", &input),
                ("<textarea>", &textarea),
                ("contenteditable", &editable),
            ] {
                let profile = dir.join(format!("{bname}-{}", kind.replace(['<', '>'], "")));
                if let Some(t) = browser(&format!("{bname} {kind}"), exe, url, &profile) {
                    v.push(t);
                }
            }
        }
        for (kind, url) in [
            ("只读 <textarea>（应判成不是输入框）", &readonly),
            ("tabindex 的 div（应判成不是输入框）", &focusable),
        ] {
            let profile = dir.join(format!("Chrome-neg-{}", v.len()));
            if let Some(t) = browser(&format!("Chrome {kind}"), chrome, url, &profile) {
                v.push(t);
            }
        }
        v
    }

    fn find_window(t: &Target, pid: u32) -> Option<isize> {
        let mut found = None;
        testkit::wait_until(20_000, || {
            found = match t.title {
                None => testkit::windows_of(pid).first().copied(),
                Some(title) => {
                    let mut all = testkit::windows_of(pid);
                    // 浏览器的窗口可能属于别的进程：按标题在所有窗口里找
                    all.extend(top_level_with_title(title));
                    all.into_iter()
                        .find(|h| testkit::title_of(*h).contains(title))
                }
            };
            found.is_some()
        });
        found
    }

    fn top_level_with_title(title: &str) -> Vec<isize> {
        testkit::all_windows()
            .into_iter()
            .filter(|h| testkit::title_of(*h).contains(title))
            .collect()
    }

    fn read(reader: &mut WinReader) -> (Result<Field, String>, f64) {
        let t = Instant::now();
        let r = reader.read_field(1500).map_err(|s| s.code().to_string());
        (r, t.elapsed().as_secs_f64() * 1000.0)
    }

    fn probe(t: &mut Target) -> Row {
        let mut row = Row {
            app: t.name.clone(),
            ..Row::default()
        };
        let launched = match Launched::spawn(&mut t.cmd) {
            Ok(l) => l,
            Err(e) => {
                row.note = format!("启动失败：{e}");
                return row;
            }
        };
        let Some(hwnd) = find_window(t, launched.pid) else {
            row.note = "窗口没出来".into();
            return row;
        };
        std::thread::sleep(Duration::from_millis(t.settle_ms));
        if !testkit::bring_to_front(hwnd) {
            row.note = "拉不到前台".into();
        }
        // runner 上装了中文输入法以后，新窗口可能默认就是微软拼音：先切到英文布局再打字，否则字母进了组字
        if let Some(us) = testkit::layout_for(0x0409) {
            testkit::switch_layout(hwnd, us);
        }
        std::thread::sleep(Duration::from_millis(300));
        testkit::type_ascii(TYPED, 15);
        std::thread::sleep(Duration::from_millis(400));
        let mut reader = WinReader::new();
        if let Some(app) = reader.focused_app() {
            row.exe = app.id;
        }
        // 第一次读（Chromium 的辅助功能树按需开，第一次可能超时或不完整）；之后最多等 5 秒，直到读出文字框，
        // 再读五次取中位数
        let (first, first_ms) = read(&mut reader);
        let started = Instant::now();
        let mut ready = first.as_ref().is_ok_and(|f| f.kind == FieldKind::Text);
        while !ready && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(250));
            ready = read(&mut reader).0.is_ok_and(|f| f.kind == FieldKind::Text);
        }
        let first_desc = match &first {
            Ok(f) if f.kind == FieldKind::Text => "文字框".to_string(),
            Ok(_) => "不是输入框".to_string(),
            Err(c) => c.clone(),
        };
        if !first.as_ref().is_ok_and(|f| f.kind == FieldKind::Text) {
            row.note = if ready {
                format!(
                    "第一次读：{first_desc}；{:.1} 秒后读到文字框",
                    started.elapsed().as_secs_f64()
                )
            } else {
                format!("第一次读：{first_desc}；等 5 秒仍然读不到文字框")
            };
        }
        let mut times = Vec::new();
        let mut last = first.clone();
        for _ in 0..5 {
            let (r, ms) = read(&mut reader);
            times.push(ms);
            last = r;
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        row.read_ms = format!("{:.0}（第一次 {:.0}）", times[times.len() / 2], first_ms);
        match &last {
            Ok(f) => {
                row.role = f.role.clone();
                row.kind = match f.kind {
                    FieldKind::Text => "文字框",
                    FieldKind::Password => "密码框",
                    FieldKind::Other => "不是输入框",
                }
                .into();
                row.read_ok = if f.before.ends_with(TYPED) {
                    "✅".into()
                } else {
                    format!("❌ {:?}", tail(&f.before))
                };
                row.caret = match f.caret {
                    Some(c) => format!(
                        "{} ({:.0},{:.0},h{:.0})",
                        c.source.code(),
                        c.rect.x,
                        c.rect.y,
                        c.rect.h
                    ),
                    None => "—".into(),
                };
                row.font = f.font_size.map_or("—".into(), |s| format!("{s:.0}px"));
            }
            Err(code) => {
                row.read_ok = format!("❌ {code}");
            }
        }
        if let Ok(f) = &last {
            if f.kind == FieldKind::Text {
                let mut w = WinWriter::new();
                let _ = w.insert(" spext", InsertMethod::Keys);
                std::thread::sleep(Duration::from_millis(400));
                row.write = match reader.read_field(1500) {
                    Ok(f) if f.before.ends_with("hello world spext") => "✅".into(),
                    Ok(f) => format!("❌ {:?}", tail(&f.before)),
                    Err(s) => format!("❌ {}", s.code()),
                };
                if let Some(zh) = testkit::layout_for(0x0804) {
                    testkit::switch_layout(testkit::foreground_window(), zh);
                    let src = reader.input_source();
                    // 带一个半角空格：微软拼音中文模式下合成的 Unicode 空格会不会被吃掉
                    let _ = w.insert("中文 ok", InsertMethod::Keys);
                    std::thread::sleep(Duration::from_millis(400));
                    row.zh_write = match reader.read_field(1500) {
                        Ok(f) if f.before.ends_with("spext中文 ok") => {
                            format!("✅ cjk={}", src.cjk)
                        }
                        Ok(f) => format!("❌ {:?} cjk={}", tail(&f.before), src.cjk),
                        Err(s) => format!("❌ {}", s.code()),
                    };
                } else {
                    row.zh_write = "没有中文输入法".into();
                }
            }
        }
        drop(launched);
        std::thread::sleep(Duration::from_millis(500));
        row
    }

    fn tail(s: &str) -> String {
        let v: Vec<char> = s.chars().collect();
        v[v.len().saturating_sub(24)..].iter().collect()
    }

    pub fn run() {
        spext_assist_win::per_monitor_dpi_process();
        let dir = std::env::temp_dir().join(format!("spext-compat-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut rows = Vec::new();
        for mut t in targets(&dir) {
            let t0 = Instant::now();
            let row = probe(&mut t);
            println!(
                "{}: read={} caret={} write={} zh={} ({:.1}s) {}",
                row.app,
                row.read_ok,
                row.caret,
                row.write,
                row.zh_write,
                t0.elapsed().as_secs_f64(),
                row.note
            );
            rows.push(row);
        }
        let mut md = String::from(
            "| 应用 | exe | 角色（UIA 控件类型/类名/框架） | 判成 | 读到光标前 | 光标（来源 x,y,高） | 字号 | 读一次（毫秒） | 按键写入 | 中文输入法下写入 | 备注 |\n|---|---|---|---|---|---|---|---|---|---|---|\n",
        );
        for r in &rows {
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                r.app,
                r.exe,
                r.role.replace('|', "/"),
                r.kind,
                r.read_ok.replace('|', "/"),
                r.caret,
                r.font,
                r.read_ms,
                r.write.replace('|', "/"),
                r.zh_write.replace('|', "/"),
                r.note
            ));
        }
        println!("\n{md}");
        if let Ok(p) = std::env::var("GITHUB_STEP_SUMMARY") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(p) {
                let _ = writeln!(f, "### 联想补全兼容表（windows-latest）\n\n{md}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
