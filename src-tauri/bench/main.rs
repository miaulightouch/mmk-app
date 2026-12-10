//! Research tool, not part of the app: measures four small floating windows against one window over the whole game
//! with the cursor polled to switch pass-through. Run by bench/overlay_bench/run.ps1 on Windows; prints one JSON line.
//!
//! overlay_bench --mode small|big --task res|move|click [--secs N] [--follow-ms N] [--poll-ms N] [--gpu]
//!               [--target game|dummy] [--rect x,y,w,h] [--clicks N] [--out file]
//!
//! res:   the windows sit over the target for `secs`; the runner samples CPU, memory and GPU from outside.
//! move:  the dummy target moves in a circle at 60 Hz; how far each panel is from where it should be, every 8 ms.
//! click: the cursor goes to points in and out of the panels, waits, clicks; a click on a panel must not reach the
//!        dummy, a click outside must. Only ever clicks where the window under the point is the dummy or ours.
//!        Esc stops it.

#[cfg(not(windows))]
fn main() {
    eprintln!("overlay_bench runs on Windows only");
}

#[cfg(windows)]
fn main() {
    win::main()
}

#[cfg(windows)]
mod win {
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use tauri::{PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEINPUT, SendInput, VK_ESCAPE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const PANELS: [(&str, (i32, i32)); 4] = [
        ("notice", (340, 120)),
        ("minimap", (200, 232)),
        ("meter", (260, 200)),
        ("altering", (280, 160)),
    ];

    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Rect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    }

    /// Where each panel sits in the target's client area (the same in both layouts).
    fn offsets(c: Rect) -> [(i32, i32); 4] {
        [
            (c.w - 340 - 16, 16),
            (c.w - 200 - 16, 152),
            (16, c.h / 2 - 100),
            (16, c.h - 160 - 16),
        ]
    }

    #[derive(Clone)]
    struct Args {
        big: bool,
        task: String,
        secs: u64,
        follow_ms: u64,
        poll_ms: u64,
        gpu: bool,
        dummy: bool,
        rect: Rect,
        clicks: usize,
        out: Option<String>,
    }

    fn args() -> Args {
        let mut a = Args {
            big: false,
            task: "res".into(),
            secs: 60,
            follow_ms: 400,
            poll_ms: 16,
            gpu: false,
            dummy: true,
            rect: Rect {
                x: 0,
                y: 29,
                w: 1920,
                h: 991,
            },
            clicks: 200,
            out: None,
        };
        let v: Vec<String> = std::env::args().skip(1).collect();
        let mut i = 0;
        while i < v.len() {
            let next = v.get(i + 1).cloned().unwrap_or_default();
            match v[i].as_str() {
                "--mode" => a.big = next == "big",
                "--task" => a.task = next,
                "--secs" => a.secs = next.parse().expect("--secs"),
                "--follow-ms" => a.follow_ms = next.parse().expect("--follow-ms"),
                "--poll-ms" => a.poll_ms = next.parse().expect("--poll-ms"),
                "--target" => a.dummy = next != "game",
                "--clicks" => a.clicks = next.parse().expect("--clicks"),
                "--out" => a.out = Some(next),
                "--rect" => {
                    let n: Vec<i32> = next
                        .split(',')
                        .map(|s| s.parse().expect("--rect x,y,w,h"))
                        .collect();
                    a.rect = Rect {
                        x: n[0],
                        y: n[1],
                        w: n[2],
                        h: n[3],
                    };
                }
                "--gpu" => {
                    a.gpu = true;
                    i += 1;
                    continue;
                }
                x => panic!("unknown argument {x}"),
            }
            i += 2;
        }
        a
    }

    // ---- the target: the game's client area (read only), or a window of our own that counts clicks ----

    static DUMMY_CLICKS: AtomicU32 = AtomicU32::new(0);
    static DUMMY: Mutex<isize> = Mutex::new(0);

    unsafe extern "system" fn dummy_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_LBUTTONDOWN => {
                DUMMY_CLICKS.fetch_add(1, Ordering::SeqCst);
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            _ => unsafe { DefWindowProcW(h, m, w, l) },
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// A plain window at `r`, above other windows but under ours (made first), never activated by a click.
    fn spawn_dummy(r: Rect) {
        std::thread::spawn(move || unsafe {
            let class = wide("overlay_bench_dummy");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(dummy_proc),
                lpszClassName: class.as_ptr(),
                hbrBackground: windows_sys::Win32::Graphics::Gdi::GetStockObject(
                    windows_sys::Win32::Graphics::Gdi::GRAY_BRUSH,
                ),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let h = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                wide("overlay_bench target").as_ptr(),
                WS_POPUP | WS_VISIBLE,
                r.x,
                r.y,
                r.w,
                r.h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            *DUMMY.lock().unwrap() = h as isize;
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        });
        while *DUMMY.lock().unwrap() == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn dummy() -> HWND {
        *DUMMY.lock().unwrap() as HWND
    }

    fn client_of(h: HWND) -> Option<Rect> {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if GetClientRect(h, &mut r) == 0 {
                return None;
            }
            let mut o = POINT { x: 0, y: 0 };
            ClientToScreen(h, &mut o);
            Some(Rect {
                x: o.x,
                y: o.y,
                w: r.right,
                h: r.bottom,
            })
        }
    }

    fn window_rect(h: HWND) -> Rect {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            Rect {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
            }
        }
    }

    fn game_pids() -> Vec<u32> {
        let mut out = vec![];
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                let n = String::from_utf16_lossy(&e.szExeFile);
                if n.trim_end_matches('\0')
                    .eq_ignore_ascii_case("MabinogiMobile.exe")
                {
                    out.push(e.th32ProcessID);
                }
                ok = Process32NextW(snap, &mut e);
            }
            windows_sys::Win32::Foundation::CloseHandle(snap);
        }
        out
    }

    struct Find {
        pids: Vec<u32>,
        best: Option<(i64, HWND)>,
    }

    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 {
        let f = unsafe { &mut *(l as *mut Find) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if f.pids.contains(&pid) && unsafe { IsWindowVisible(h) } != 0 {
            if let Some(c) = client_of(h) {
                let area = c.w as i64 * c.h as i64;
                if f.best.is_none_or(|(a, _)| area > a) {
                    f.best = Some((area, h));
                }
            }
        }
        1
    }

    fn game_window() -> Option<HWND> {
        let mut f = Find {
            pids: game_pids(),
            best: None,
        };
        unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
        f.best.map(|(_, h)| h)
    }

    // ---- statistics ----

    fn stats(mut v: Vec<f64>) -> Value {
        if v.is_empty() {
            return json!({ "n": 0 });
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        json!({
            "n": v.len(),
            "mean": v.iter().sum::<f64>() / v.len() as f64,
            "p50": at(0.5),
            "p95": at(0.95),
            "max": v[v.len() - 1],
        })
    }

    // ---- the floating windows ----

    struct Bench {
        big: bool,
        wins: Vec<WebviewWindow>,
        hwnds: Vec<isize>,
        target: isize,
        /// Panel rects on the desktop as they should be now (from the target's client area).
        follow_cost: Mutex<Vec<f64>>,
        poll_cost: Mutex<Vec<f64>>,
        toggles: AtomicU32,
        passthrough: AtomicBool,
        stop: AtomicBool,
    }

    impl Bench {
        fn target(&self) -> Option<Rect> {
            client_of(self.target as HWND)
        }

        /// Where each panel is now, read from the windows (GetWindowRect, no round trip to the UI thread).
        fn actual(&self) -> Vec<Rect> {
            if self.big {
                let w = window_rect(self.hwnds[0] as HWND);
                let c = Rect {
                    x: w.x,
                    y: w.y,
                    w: w.w,
                    h: w.h,
                };
                offsets(c)
                    .iter()
                    .zip(PANELS)
                    .map(|(o, (_, s))| Rect {
                        x: w.x + o.0,
                        y: w.y + o.1,
                        w: s.0,
                        h: s.1,
                    })
                    .collect()
            } else {
                self.hwnds.iter().map(|h| window_rect(*h as HWND)).collect()
            }
        }

        fn wanted(c: Rect) -> Vec<Rect> {
            offsets(c)
                .iter()
                .zip(PANELS)
                .map(|(o, (_, s))| Rect {
                    x: c.x + o.0,
                    y: c.y + o.1,
                    w: s.0,
                    h: s.1,
                })
                .collect()
        }

        /// One round of following the target, as the app's follower does: move what is not where it should be.
        fn follow_once(&self) {
            let Some(c) = self.target() else { return };
            let t = Instant::now();
            if self.big {
                let w = window_rect(self.hwnds[0] as HWND);
                if (w.x, w.y) != (c.x, c.y) {
                    let _ = self.wins[0].set_position(PhysicalPosition::new(c.x, c.y));
                }
                if (w.w, w.h) != (c.w, c.h) {
                    let _ = self.wins[0].set_size(PhysicalSize::new(c.w as u32, c.h as u32));
                }
            } else {
                for ((win, h), r) in self.wins.iter().zip(&self.hwnds).zip(Self::wanted(c)) {
                    let w = window_rect(*h as HWND);
                    if (w.x, w.y) != (r.x, r.y) {
                        let _ = win.set_position(PhysicalPosition::new(r.x, r.y));
                    }
                }
            }
            self.follow_cost
                .lock()
                .unwrap()
                .push(t.elapsed().as_secs_f64() * 1e3);
        }

        /// One round of the big window's cursor poll: take the mouse only while the cursor is over a panel.
        fn poll_once(&self) {
            let t = Instant::now();
            let mut p = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut p) };
            let over = self
                .actual()
                .iter()
                .any(|r| p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h);
            if self.passthrough.load(Ordering::SeqCst) == over {
                let _ = self.wins[0].set_ignore_cursor_events(!over);
                self.passthrough.store(!over, Ordering::SeqCst);
                self.toggles.fetch_add(1, Ordering::SeqCst);
            }
            self.poll_cost
                .lock()
                .unwrap()
                .push(t.elapsed().as_secs_f64() * 1e3);
        }
    }

    fn make(
        app: &tauri::AppHandle,
        label: &str,
        url: String,
        size: (i32, i32),
        gpu: bool,
    ) -> WebviewWindow {
        // As the app makes its floating windows (overlay.rs `open`), with the main window's browser arguments.
        let base = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu --disable-gpu-compositing";
        let args: Vec<&str> = base
            .split_whitespace()
            .filter(|a| !(gpu && matches!(*a, "--disable-gpu" | "--disable-gpu-compositing")))
            .collect();
        WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
            .title("overlay_bench")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(false)
            .inner_size(size.0 as f64, size.1 as f64)
            .additional_browser_args(&args.join(" "))
            .build()
            .expect("window")
    }

    fn safe_to_click(p: POINT, ours: &[isize]) -> bool {
        let h = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) } as isize;
        h == dummy() as isize || ours.contains(&h)
    }

    fn click_at(x: i32, y: i32, wait: Duration) {
        unsafe { SetCursorPos(x, y) };
        std::thread::sleep(wait);
        let mk = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let ins = [mk(MOUSEEVENTF_LEFTDOWN), mk(MOUSEEVENTF_LEFTUP)];
        unsafe { SendInput(2, ins.as_ptr(), size_of::<INPUT>() as i32) };
    }

    fn run(app: tauri::AppHandle, a: Args, b: Arc<Bench>) -> Value {
        let warm = Duration::from_secs(5);
        std::thread::sleep(warm);
        // Loops that run the whole time, as in the app.
        {
            let b = b.clone();
            let every = Duration::from_millis(a.follow_ms);
            std::thread::spawn(move || {
                while !b.stop.load(Ordering::SeqCst) {
                    b.follow_once();
                    std::thread::sleep(every);
                }
            });
        }
        if a.big {
            let b = b.clone();
            let every = Duration::from_millis(a.poll_ms);
            std::thread::spawn(move || {
                while !b.stop.load(Ordering::SeqCst) {
                    b.poll_once();
                    std::thread::sleep(every);
                }
            });
        }
        let mut out = json!({});
        match a.task.as_str() {
            "res" => std::thread::sleep(Duration::from_secs(a.secs)),
            "move" => {
                let c0 = a.rect;
                let t0 = Instant::now();
                let errs = Arc::new(Mutex::new(Vec::<f64>::new()));
                let spread = Arc::new(Mutex::new(Vec::<f64>::new()));
                let moving = Arc::new(AtomicBool::new(true));
                {
                    let (b, errs, spread, moving) =
                        (b.clone(), errs.clone(), spread.clone(), moving.clone());
                    std::thread::spawn(move || {
                        while moving.load(Ordering::SeqCst) {
                            if let Some(c) = b.target() {
                                let want = Bench::wanted(c);
                                let d: Vec<f64> = b
                                    .actual()
                                    .iter()
                                    .zip(&want)
                                    .map(|(r, w)| {
                                        (((r.x - w.x).pow(2) + (r.y - w.y).pow(2)) as f64).sqrt()
                                    })
                                    .collect();
                                // How far apart the panels are from each other's offset (tearing between windows).
                                let lo = d.iter().cloned().fold(f64::INFINITY, f64::min);
                                let hi = d.iter().cloned().fold(0.0, f64::max);
                                spread.lock().unwrap().push(hi - lo);
                                errs.lock().unwrap().extend(d);
                            }
                            std::thread::sleep(Duration::from_millis(8));
                        }
                    });
                }
                while t0.elapsed() < Duration::from_secs(a.secs) {
                    let ang = t0.elapsed().as_secs_f64() / 4.0 * std::f64::consts::TAU;
                    let (x, y) = (
                        c0.x + (150.0 * ang.cos()) as i32 - 150,
                        c0.y + (150.0 * ang.sin()) as i32,
                    );
                    unsafe {
                        SetWindowPos(
                            dummy(),
                            std::ptr::null_mut(),
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        )
                    };
                    std::thread::sleep(Duration::from_millis(16));
                }
                moving.store(false, Ordering::SeqCst);
                // Settle: from the last move until every panel is where it should be.
                let still = Instant::now();
                let settle = loop {
                    let ok = b.target().is_some_and(|c| b.actual() == Bench::wanted(c));
                    if ok || still.elapsed() > Duration::from_secs(5) {
                        break ok.then(|| still.elapsed().as_secs_f64() * 1e3);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                };
                out = json!({
                    "error_px": stats(errs.lock().unwrap().clone()),
                    "spread_px": stats(spread.lock().unwrap().clone()),
                    "settle_ms": settle,
                });
            }
            "click" => {
                if !a.big {
                    for w in &b.wins {
                        let _ = w.set_ignore_cursor_events(false);
                    }
                }
                let c = b.target().expect("target");
                let panels = Bench::wanted(c);
                let near = |x: i32, y: i32| {
                    panels.iter().any(|r| {
                        x > r.x - 24 && x < r.x + r.w + 24 && y > r.y - 24 && y < r.y + r.h + 24
                    })
                };
                let waits = [0u64, 16, 33, 50, 100, 200];
                let mut seed = 0x9e3779b97f4a7c15u64;
                let mut rnd = |n: i32| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed % n as u64) as i32
                };
                let mut rows: Vec<Value> = vec![];
                let mut aborted = None;
                'all: for i in 0..a.clicks {
                    let inside = i % 2 == 0;
                    let wait = waits[(i / 2) % waits.len()];
                    let (x, y) = if inside {
                        let r = panels[rnd(4) as usize];
                        (r.x + 8 + rnd(r.w - 16), r.y + 8 + rnd(r.h - 16))
                    } else {
                        loop {
                            let (x, y) = (c.x + 8 + rnd(c.w - 16), c.y + 8 + rnd(c.h - 16));
                            if !near(x, y) {
                                break (x, y);
                            }
                        }
                    };
                    let ours: Vec<isize> = b.hwnds.clone();
                    if !safe_to_click(POINT { x, y }, &ours) {
                        aborted = Some(format!("({x},{y}) is not over the bench's windows"));
                        break 'all;
                    }
                    if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } as u16 & 0x8000 != 0 {
                        aborted = Some("Esc".into());
                        break 'all;
                    }
                    let before = DUMMY_CLICKS.load(Ordering::SeqCst);
                    click_at(x, y, Duration::from_millis(wait));
                    std::thread::sleep(Duration::from_millis(150));
                    let reached = DUMMY_CLICKS.load(Ordering::SeqCst) > before;
                    rows.push(
                        json!({ "inside": inside, "wait_ms": wait, "ok": reached != inside }),
                    );
                }
                let mut by = serde_json::Map::new();
                for w in waits {
                    for inside in [true, false] {
                        let v: Vec<&Value> = rows
                            .iter()
                            .filter(|r| r["wait_ms"] == w && r["inside"] == inside)
                            .collect();
                        let bad = v.iter().filter(|r| r["ok"] == false).count();
                        by.insert(
                            format!("{}_{w}ms", if inside { "panel" } else { "outside" }),
                            json!({ "n": v.len(), "wrong": bad }),
                        );
                    }
                }
                out = json!({ "clicks": rows.len(), "by_wait": by, "aborted": aborted });
            }
            t => panic!("unknown task {t}"),
        }
        b.stop.store(true, Ordering::SeqCst);
        let _ = app;
        json!({
            "mode": if a.big { "big" } else { "small" },
            "task": a.task,
            "target": if a.dummy { "dummy" } else { "game" },
            "gpu": a.gpu,
            "follow_ms": a.follow_ms,
            "poll_ms": if a.big { Some(a.poll_ms) } else { None },
            "pid": unsafe { GetCurrentProcessId() },
            "follow_round_ms": stats(b.follow_cost.lock().unwrap().clone()),
            "poll_round_ms": stats(b.poll_cost.lock().unwrap().clone()),
            "toggles": b.toggles.load(Ordering::SeqCst),
            "result": out,
        })
    }

    pub fn main() {
        let a = args();
        assert!(
            a.dummy || a.task == "res",
            "move and click run on the dummy target only, never on the game"
        );
        let target = if a.dummy {
            spawn_dummy(a.rect);
            dummy()
        } else {
            game_window().expect("the game's window (MabinogiMobile.exe) is not open")
        };
        let target = target as isize;
        tauri::Builder::default()
            .setup(move |app| {
                let h = app.handle().clone();
                let c = client_of(target as HWND).expect("target client area");
                let gpu = a.gpu;
                let wins: Vec<WebviewWindow> = if a.big {
                    let layout: Vec<Value> = offsets(c)
                        .iter()
                        .zip(PANELS)
                        .map(|(o, (k, _))| json!({ "kind": k, "x": o.0, "y": o.1 }))
                        .collect();
                    let enc: String = serde_json::to_string(&layout)
                        .unwrap()
                        .bytes()
                        .map(|b| match b {
                            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
                            _ => format!("%{b:02X}"),
                        })
                        .collect();
                    vec![make(
                        &h,
                        "big",
                        format!("index.html#big/{enc}"),
                        (c.w, c.h),
                        gpu,
                    )]
                } else {
                    PANELS
                        .iter()
                        .map(|(k, s)| make(&h, k, format!("index.html#small/{k}"), *s, gpu))
                        .collect()
                };
                for (w, (_, s)) in wins.iter().zip(PANELS) {
                    if !a.big {
                        let _ = w.set_size(PhysicalSize::new(s.0 as u32, s.1 as u32));
                    }
                    // Zoom 1: physical pixels = CSS pixels, so the panel rects in both layouts are the same.
                    let _ = w.set_zoom(1.0 / w.scale_factor().unwrap_or(1.0));
                    let _ = w.set_ignore_cursor_events(true);
                }
                let hwnds = wins
                    .iter()
                    .map(|w| w.hwnd().expect("hwnd").0 as isize)
                    .collect();
                let b = Arc::new(Bench {
                    big: a.big,
                    wins,
                    hwnds,
                    target,
                    follow_cost: Mutex::new(vec![]),
                    poll_cost: Mutex::new(vec![]),
                    toggles: AtomicU32::new(0),
                    passthrough: AtomicBool::new(true),
                    stop: AtomicBool::new(false),
                });
                // Put everything in place once before the clock starts.
                b.follow_once();
                let out = a.out.clone();
                let a2 = Args {
                    out: None,
                    ..a.clone()
                };
                std::thread::spawn(move || {
                    let r = run(h.clone(), a2, b);
                    let s = r.to_string();
                    println!("{s}");
                    if let Some(p) = out {
                        std::fs::write(&p, &s).expect("write --out");
                    }
                    h.exit(0);
                });
                Ok(())
            })
            .run(tauri::generate_context!(
                "bench/overlay_bench/tauri.conf.json",
                capabilities = []
            ))
            .expect("tauri");
    }
}
