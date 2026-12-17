use super::{Availability, Locale, Runtime, quit, restore};
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const ID: &str = "resident";

pub fn healthy(app: &AppHandle) -> bool {
    // A registry entry alone doesn't prove Explorer still has the icon.
    app.tray_by_id(ID)
        .is_some_and(|icon| icon.set_tooltip(Some("MMK")).is_ok())
}

#[derive(Default)]
pub struct Icon {
    current: Option<(Locale, bool)>,
    check: Option<Instant>,
    toggle: Option<MenuItem<tauri::Wry>>,
    show: Option<MenuItem<tauri::Wry>>,
    exit: Option<MenuItem<tauri::Wry>>,
}

fn labels(locale: Locale, paused: bool) -> [&'static str; 3] {
    match locale {
        Locale::TraditionalChinese => [
            "顯示主視窗",
            if paused {
                "恢復覆蓋層"
            } else {
                "暫時隱藏覆蓋層"
            },
            "結束 MMK",
        ],
        Locale::Japanese => [
            "メイン画面を表示",
            if paused {
                "オーバーレイを再表示"
            } else {
                "オーバーレイを一時非表示"
            },
            "MMK を終了",
        ],
        Locale::English => [
            "Show main window",
            if paused {
                "Resume overlay"
            } else {
                "Temporarily hide overlay"
            },
            "Quit MMK",
        ],
    }
}

impl Icon {
    fn create(&mut self, app: &AppHandle, locale: Locale, paused: bool) -> Option<()> {
        let [a, b, c] = labels(locale, paused);
        let show = MenuItem::with_id(app, "show", a, true, None::<&str>).ok()?;
        let toggle = MenuItem::with_id(app, "toggle", b, true, None::<&str>).ok()?;
        let exit = MenuItem::with_id(app, "quit", c, true, None::<&str>).ok()?;
        let separator = PredefinedMenuItem::separator(app).ok()?;
        let menu = Menu::with_items(app, &[&show, &toggle, &separator, &exit]).ok()?;
        TrayIconBuilder::with_id(ID)
            .icon(app.default_window_icon()?.clone())
            .menu(&menu)
            .tooltip("MMK")
            .show_menu_on_left_click(false)
            .build(app)
            .ok()?;
        self.show = Some(show);
        self.toggle = Some(toggle);
        self.exit = Some(exit);
        self.current = Some((locale, paused));
        Some(())
    }

    fn reset(&mut self, app: &AppHandle) {
        app.remove_tray_by_id(ID);
        self.current = None;
        self.toggle = None;
        self.show = None;
        self.exit = None;
        if app
            .get_webview_window("main")
            .is_some_and(|w| !w.is_visible().unwrap_or(false))
        {
            restore(app);
        }
    }

    pub fn update(
        &mut self,
        app: &AppHandle,
        enabled: bool,
        locale: Locale,
        paused: bool,
    ) -> Availability {
        if !enabled {
            if self.current.is_some() {
                self.reset(app)
            }
            self.check = None;
            return Availability::Off;
        }
        if let Some(previous) = self.current
            && previous != (locale, paused)
        {
            let [a, b, c] = labels(locale, paused);
            if self.show.as_ref().unwrap().set_text(a).is_err()
                || self.toggle.as_ref().unwrap().set_text(b).is_err()
                || self.exit.as_ref().unwrap().set_text(c).is_err()
            {
                self.reset(app);
                return Availability::Failed;
            }
            self.current = Some((locale, paused));
        }
        if self
            .check
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.check = Some(Instant::now());
            if self.current.is_none() {
                self.create(app, locale, paused);
            }
            if !healthy(app) {
                self.reset(app)
            }
        }
        if self.current.is_some() {
            Availability::Ready
        } else {
            Availability::Failed
        }
    }
}

// Register once. Rebuilding the icon must not add duplicate menu handlers.
pub fn register(app: &AppHandle) {
    app.on_menu_event(|app, event| match event.id().as_ref() {
        "show" => restore(app),
        "toggle" => {
            app.state::<Runtime>()
                .paused
                .fetch_xor(true, Ordering::Relaxed);
        }
        "quit" => quit(app),
        _ => {}
    });
    app.on_tray_icon_event(|app, event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            restore(app)
        }
    });
}
