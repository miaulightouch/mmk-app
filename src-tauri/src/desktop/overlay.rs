use crate::meter::field_recording::Corner;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, POINT, RECT},
        Graphics::Gdi::*,
        System::Threading::*,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::PWSTR,
};

pub const LABEL: &str = "damage";

pub fn position(
    [left, top, right, bottom]: [i32; 4],
    dpi: u32,
    corner: Corner,
) -> Option<[i32; 4]> {
    let w = (360 * dpi / 96) as i32;
    let h = (240 * dpi / 96) as i32;
    if dpi == 0 || right - left < w || bottom - top < h {
        return None;
    }
    let x = if matches!(corner, Corner::TopLeft | Corner::BottomLeft) {
        left
    } else {
        right - w
    };
    let y = if matches!(corner, Corner::TopLeft | Corner::TopRight) {
        top
    } else {
        bottom - h
    };
    Some([x, y, w, h])
}

fn game(hwnd: HWND) -> Option<()> {
    // Only consult the foreground window. Never enumerate processes or request
    // access to game memory. Fail closed for unknown classes and executables.
    unsafe {
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class);
        if String::from_utf16_lossy(&class[..n as usize]) != "UnityWndClass" {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let path = String::from_utf16_lossy(&path[..length as usize]);
        path.rsplit('\\')
            .next()?
            .eq_ignore_ascii_case("MabinogiMobile.exe")
            .then_some(())
    }
}

fn target(_app: &AppHandle, corner: Corner, live: bool) -> Option<[i32; 4]> {
    // SAFETY: the OS owns these handles. Every output is a sized local and
    // every query is checked before taking a physical pixel intersection.
    unsafe {
        let hwnd = if live {
            GetForegroundWindow()
        } else {
            #[cfg(debug_assertions)]
            {
                if std::env::var("MMK_OVERLAY_TEST_MAIN").as_deref() != Ok("1") {
                    return None;
                }
                _app.get_webview_window("main")?.hwnd().ok()?
            }
            #[cfg(not(debug_assertions))]
            return None;
        };
        if hwnd.0.is_null() || IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        if live {
            game(hwnd)?;
        }
        let mut client = RECT::default();
        let mut pt = POINT::default();
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetClientRect(hwnd, &mut client).ok()?;
        ClientToScreen(hwnd, &mut pt).ok().ok()?;
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL), &mut monitor)
            .ok()
            .ok()?;
        let m = monitor.rcMonitor;
        let rect = [
            m.left.max(pt.x),
            m.top.max(pt.y),
            m.right.min(pt.x + client.right),
            m.bottom.min(pt.y + client.bottom),
        ];
        if live && GetForegroundWindow() != hwnd {
            return None;
        }
        position(rect, GetDpiForWindow(hwnd), corner)
    }
}

pub fn sync(app: &AppHandle, corner: Corner, live: bool) -> Result<bool, ()> {
    let Some([x, y, w, h]) = target(app, corner, live) else {
        hide(app);
        return Ok(false);
    };
    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => {
            let window =
                WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
                    .title("MMK")
                    .decorations(false)
                    .shadow(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .resizable(false)
                    .visible(false)
                    .focused(false)
                    .focusable(false)
                    .build()
                    .map_err(|_| ())?;
            if window.set_ignore_cursor_events(true).is_err() {
                let _ = window.destroy();
                return Err(());
            }
            window
        }
    };
    if target(app, corner, live) != Some([x, y, w, h]) {
        hide(app);
        return Ok(false);
    }
    let hwnd = window.hwnd().map_err(|_| ())?;
    // Bypass ShowWindow(SW_SHOW) so creating or moving the overlay can
    // never steal focus from the game.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
        .map_err(|_| ())?;
    }
    Ok(true)
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}
