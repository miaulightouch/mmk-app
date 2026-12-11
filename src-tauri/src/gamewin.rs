//! Where the game's window is (the panels over the game keep their place and size against it), and the cursor.

use std::mem::zeroed;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible,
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

/// What there is to see of the game's window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Its client area; none when it is not running, hidden or minimized.
    pub rect: Option<Rect>,
    /// What the user has in front is the game: not another program's window, and not one of this app's own (its main
    /// window in front hides the panels too).
    pub front: bool,
}

impl Look {
    /// A window that shows the game's view (the minimap, the lists) is worth showing only while the game is in front.
    pub fn shows_game(&self) -> bool {
        self.rect.is_some() && self.front
    }
}

/// Look at the game's window now.
pub fn look() -> Look {
    let pids = crate::sysstat::pids(crate::config::GAME_EXE);
    if pids.is_empty() {
        return Look {
            rect: None,
            front: false,
        };
    }
    let mut s = Search {
        pids: pids.clone(),
        best: None,
    };
    // SAFETY: the callback only reads the windows and writes `s`, which outlives the call.
    unsafe { EnumWindows(Some(each), &mut s as *mut Search as LPARAM) };
    let mut front_pid = 0u32;
    // SAFETY: plain Win32 calls; no foreground window is a null handle, which gives pid 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut front_pid) };
    Look {
        rect: s.best,
        front: game_in_front(front_pid, &pids),
    }
}

/// The foreground window (its process) is one of the game's. This app's own windows do not count: with its main window
/// in front the panels stay hidden. Clicking a panel does not take the game out of front, since the window the panels
/// are on never takes focus (`focusable(false)`, overlay.rs).
fn game_in_front(front_pid: u32, game: &[u32]) -> bool {
    front_pid != 0 && game.contains(&front_pid)
}

/// Where the cursor is on the desktop (pixels); none if it cannot be told (a secure desktop is in front).
pub fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: writes only `p`.
    (unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) } != 0)
        .then_some((p.x, p.y))
}

#[cfg(test)]
mod tests {
    use super::game_in_front;

    #[test]
    fn only_the_game_in_front_counts() {
        let game = [4100, 4200];
        assert!(game_in_front(4200, &game));
        // Another program, this app itself (any pid not the game's), or no foreground window at all.
        assert!(!game_in_front(9999, &game));
        assert!(!game_in_front(std::process::id(), &game));
        assert!(!game_in_front(0, &game));
        assert!(!game_in_front(0, &[0]));
    }
}
