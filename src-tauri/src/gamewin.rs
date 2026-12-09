//! Where the game's window is: floating windows keep their place and size against it.

use std::mem::zeroed;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
};

/// The game's drawing area on the desktop (pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

struct Search {
    pids: Vec<u32>,
    best: Option<Rect>,
}

unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: `lparam` is the `Search` that `client` passed and keeps alive for the whole enumeration.
    let s = unsafe { &mut *(lparam as *mut Search) };
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !s.pids.contains(&pid) || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut r: RECT = zeroed();
        if GetClientRect(hwnd, &mut r) == 0 {
            return 1;
        }
        let mut o = POINT { x: 0, y: 0 };
        if ClientToScreen(hwnd, &mut o) == 0 {
            return 1;
        }
        let r = Rect {
            x: o.x,
            y: o.y,
            w: r.right - r.left,
            h: r.bottom - r.top,
        };
        // The game's own window is the big one (its helpers are small).
        if r.w > 100
            && r.h > 100
            && s.best
                .is_none_or(|b| i64::from(r.w) * i64::from(r.h) > i64::from(b.w) * i64::from(b.h))
        {
            s.best = Some(r);
        }
    }
    1
}

/// The game's client area now; none when it is not running, hidden or minimized.
pub fn client() -> Option<Rect> {
    let pids = crate::sysstat::pids(crate::config::GAME_EXE);
    if pids.is_empty() {
        return None;
    }
    let mut s = Search { pids, best: None };
    // SAFETY: the callback only reads the windows and writes `s`, which outlives the call.
    unsafe { EnumWindows(Some(each), &mut s as *mut Search as LPARAM) };
    s.best
}
