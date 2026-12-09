//! The tray icon: brings the window back (it is closed, not hidden, so no WebView runs meanwhile), opens
//! the page served to other devices, and quits.

use crate::config::Language;
use crate::web;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const SHOW: &str = "show";
const URL: &str = "url";
const OPEN: &str = "open";
const COPY: &str = "copy";
const QUIT: &str = "quit";

/// The menu's words (the UI's own are in src/locales).
struct Words {
    show: &'static str,
    open: &'static str,
    copy: &'static str,
    off: &'static str,
    quit: &'static str,
}

fn words(lang: Language, region: &str) -> Words {
    match lang.resolved(region) {
        Language::Ja => Words {
            show: "ウィンドウを表示",
            open: "リモートページを開く",
            copy: "URLをコピー",
            off: "リモート表示はオフです",
            quit: "終了",
        },
        Language::En => Words {
            show: "Show window",
            open: "Open remote page",
            copy: "Copy address",
            off: "Remote view is off",
            quit: "Quit",
        },
        _ => Words {
            show: "顯示視窗",
            open: "開啟遠端頁",
            copy: "複製網址",
            off: "遠端檢視未開啟",
            quit: "結束",
        },
    }
}

/// The menu's language and the service followed (for `Language::Region`).
fn language(app: &AppHandle) -> (Language, &'static str) {
    app.try_state::<crate::App>().map_or_else(
        || (Language::default(), "tw"),
        |st| (st.config.lock().language, st.region.region),
    )
}

/// The menu items that follow the web server's state and the language.
struct Items {
    show: MenuItem<tauri::Wry>,
    url: MenuItem<tauri::Wry>,
    open: MenuItem<tauri::Wry>,
    copy: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let (lang, region) = language(app);
    let w = words(lang, region);
    let items = Items {
        show: MenuItem::with_id(app, SHOW, w.show, true, None::<&str>)?,
        url: MenuItem::with_id(app, URL, "", false, None::<&str>)?,
        open: MenuItem::with_id(app, OPEN, w.open, false, None::<&str>)?,
        copy: MenuItem::with_id(app, COPY, w.copy, false, None::<&str>)?,
        quit: MenuItem::with_id(app, QUIT, w.quit, true, None::<&str>)?,
    };
    let menu = Menu::with_items(
        app,
        &[
            &items.show,
            &PredefinedMenuItem::separator(app)?,
            &items.url,
            &items.open,
            &items.copy,
            &PredefinedMenuItem::separator(app)?,
            &items.quit,
        ],
    )?;
    app.manage(items);
    refresh(app);
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("MMK")
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, ev| match ev.id().as_ref() {
        SHOW => show(app),
        OPEN => {
            if let Some(l) = web::links(app) {
                open_url(&l.local);
            }
        }
        COPY => {
            if let Some(l) = web::links(app) {
                copy_text(l.lan.as_deref().unwrap_or(&l.local));
            }
        }
        QUIT => app.exit(0),
        _ => {}
    })
    .on_tray_icon_event(|tray, ev| match ev {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => show(tray.app_handle()),
        // Addresses change (another network); seen again before the menu is opened.
        TrayIconEvent::Enter { .. } => refresh(tray.app_handle()),
        _ => {}
    })
    .build(app)?;
    Ok(())
}

/// Bring the window forward or make it again, away from the event loop's thread (making a WebView in its
/// handlers can hang on Windows).
fn show(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || crate::show_main_window(&app));
}

/// Show where the page opens, or that it is off; the words in the language chosen now.
pub fn refresh(app: &AppHandle) {
    let Some(items) = app.try_state::<Items>() else {
        return;
    };
    let (lang, region) = language(app);
    let w = words(lang, region);
    let links = web::links(app);
    let _ = items.show.set_text(w.show);
    let _ = items.open.set_text(w.open);
    let _ = items.copy.set_text(w.copy);
    let _ = items.quit.set_text(w.quit);
    let _ = items
        .url
        .set_text(links.as_ref().map_or(w.off, |l| l.shown.as_str()));
    let _ = items.open.set_enabled(links.is_some());
    let _ = items.copy.set_enabled(links.is_some());
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Open `url` in the default browser.
fn open_url(url: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (op, file) = (wide("open"), wide(url));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values up to 32 are errors.
    if r as usize <= 32 {
        crate::log::warn(format_args!(
            "tray: could not open the page ({})",
            r as usize
        ));
    }
}

/// Put `text` on the clipboard.
fn copy_text(text: &str) {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    const CF_UNICODETEXT: u32 = 13;
    let w = wide(text);
    // SAFETY: the buffer is `w.len()` UTF-16 units, copied in while locked; once SetClipboardData takes it the
    // system owns it, otherwise it is freed here.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !mem.is_null() {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(mem);
                if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
                    GlobalFree(mem);
                }
            } else {
                GlobalFree(mem);
            }
        }
        CloseClipboard();
    }
}
