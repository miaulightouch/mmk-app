mod voice;
mod combat;
mod remote;
mod desktop;
pub mod history;
pub mod meter;
pub mod sidecar;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Manager, RunEvent};

use meter::field_recording::FieldRecording;
use sidecar::commands::{self, LaunchMode, StressDir, Subscriber, SupervisorSlot};
use sidecar::credit::{CREDIT_BYTES, Credit};
use sidecar::supervisor::{self, Timeouts};

struct Storage {
    settings: Arc<FieldRecording>,
    history: Option<history::History>,
    #[cfg(debug_assertions)]
    fixture: bool,
    #[cfg(debug_assertions)]
    temporary: Option<tempfile::TempDir>,
}

fn storage(
    mode: LaunchMode,
    config: Option<PathBuf>,
    local: Option<PathBuf>,
    #[cfg(debug_assertions)] temp: &std::path::Path,
    #[cfg(debug_assertions)] id: Option<&str>,
    #[cfg(debug_assertions)] fixture: bool,
) -> std::io::Result<Storage> {
    let directory = history::production_directory(mode, local);
    let config = config.filter(|_| mode == LaunchMode::Live);
    #[cfg(debug_assertions)]
    let (config, directory, fixture, temporary) = if mode == LaunchMode::Recording {
        let (root, temporary) =
            match id.filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())) {
                Some(id) => (temp.join(format!("mmk-history-{id}")), None),
                None => {
                    let dir = tempfile::tempdir_in(temp)?;
                    (dir.path().to_owned(), Some(dir))
                }
            };
        let directory = if fixture {
            let fresh = root.join("fixture");
            std::fs::create_dir(&fresh)?;
            fresh
        } else {
            root.clone()
        };
        (Some(root), Some(directory), fixture, temporary)
    } else {
        (config, directory, false, None)
    };
    let settings = Arc::new(FieldRecording::load(config));
    let history = directory.map(|dir| history::History::new(dir, settings.clone()));
    Ok(Storage {
        settings,
        history,
        #[cfg(debug_assertions)]
        fixture,
        #[cfg(debug_assertions)]
        temporary,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let recording_only = std::env::args_os().skip(1).any(|arg| arg == "--recording-only");
    if update::bootstrap(recording_only) {
        return;
    }
    let context = tauri::generate_context!();
    let stress = std::env::var_os("MMK_STRESS").map(PathBuf::from);
    let mode = commands::launch_mode(
        stress.is_some(),
        std::env::var_os("MMK_RECORDING_TEST").as_deref(),
        recording_only,
    );
    let mut startup = option_env!("MMK_RELEASE_PUBKEY")
        .and_then(|_| update::health::Startup::from_launcher());
    let instance = match desktop::enter(mode, &context.config().identifier) {
        Ok(Some(instance)) => instance,
        Ok(None) => {
            if let Some(startup) = startup {
                startup.forwarded();
            }
            return;
        }
        Err(_) => return,
    };
    // A reload can start before setup finishes. Keep its identity in the same
    // lock as the observed snapshots, not in a command issued by the old page.
    let shared_meter = Arc::new(Mutex::new(meter::Meter::default()));
    let pages = shared_meter.clone();
    let app = tauri::Builder::default()
        .on_page_load(move |webview, payload| {
            use tauri::webview::PageLoadEvent;
            if webview.label() != "main" { return; }
            let page = {
                let mut meter = pages.lock().unwrap();
                let work = meter.reminders();
                if payload.event() == PageLoadEvent::Started {
                    work.restock_page();
                    return;
                }
                if work.page() == 0 { work.restock_page(); }
                work.page()
            };
            let _ = webview.eval(format!(
                "window.__MMK_PAGE__={page}; window.dispatchEvent(new Event('mmk-page'))"
            ));
        })
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Info)
                .build(),
        )
        .invoke_handler(desktop::restrict(tauri::generate_handler![
            remote::remote_active, remote::remote_info, remote::remote_configure, remote::remote_publish,
            voice::voice_copy,
            desktop::overlay_snapshot,
            desktop::reminders::active_reminders,
            desktop::reminders::restock_apply,
            desktop::reminders::restock_check,
            desktop::desktop_test,
            desktop::desktop_status,
            combat::settings_read,
            combat::settings_apply,
            combat::combat_get_automatic_history,
            combat::combat_set_automatic_history,
            combat::combat_get_field_recording,
            combat::combat_set_field_recording,
            combat::guild_history,
            combat::history_list,
            combat::history_remove,
            combat::history_export,
            combat::combat_current,
            combat::combat_query,
            combat::combat_hit,
            commands::core_state,
            commands::core_launch_mode,
            commands::core_subscribe,
            commands::core_ack,
            #[cfg(debug_assertions)]
            commands::recording_waits,
            #[cfg(debug_assertions)]
            desktop::recording_close,
            commands::core_request,
            commands::core_data_dir,
            commands::stress_config,
            commands::stress_finish,
        ]))
        .setup(move |app| {
            if mode == LaunchMode::Recording {
                app.manage(commands::ReplayCache(Mutex::new(Some(tempfile::tempdir()?))));
            }
            let limit = CREDIT_BYTES;
            // A small recording can be smaller than the normal credit window.
            #[cfg(debug_assertions)]
            let limit = if commands::slow_recording(mode) {
                256 * 1024
            } else {
                limit
            };
            let credit = Arc::new(Credit::new(limit));
            let subscriber = Arc::new(Subscriber::new(credit.clone()));
            let sink_subscriber = subscriber.clone();
            let sink = Arc::new(move |f: sidecar::session::Forwarded| {
                sink_subscriber.deliver(f);
            });
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_default();
            let path = sidecar::core_path(if option_env!("MMK_RELEASE_PUBKEY").is_none() { std::env::var_os("MMK_CORE_PATH") } else { None }, &exe_dir);
            shared_meter.lock().unwrap().observed = true;
            let storage = storage(
                mode,
                app.path().app_config_dir().ok(),
                app.path().app_local_data_dir().ok(),
                #[cfg(debug_assertions)]
                &std::env::temp_dir(),
                #[cfg(debug_assertions)]
                std::env::var("MMK_HISTORY_TEST_ID").ok().as_deref(),
                #[cfg(debug_assertions)]
                matches!(std::env::var("MMK_HISTORY_FIXTURE").as_deref(), Ok("1")),
            )?;
            #[cfg(debug_assertions)]
            if let Some(temporary) = storage.temporary {
                app.manage(temporary);
            }
            #[cfg(debug_assertions)]
            if storage.fixture {
                app.manage(history::fixture::Fixture);
            }
            let settings = storage.settings;
            if settings.enabled().is_err() || settings.automatic().is_err() {
                log::warn!("Could not load history preferences");
            }
            app.manage(settings);
            let history = storage.history;
            if let Some(db) = &history {
                app.manage(db.clone());
                match db.attach(&mut shared_meter.lock().unwrap()) {
                    Ok(worker) => {
                        app.manage(worker);
                    }
                    Err(e) => log::warn!("Could not start history worker ({e:?})"),
                }
            }
            let meter = shared_meter;
            #[cfg(debug_assertions)]
            if app.try_state::<history::fixture::Fixture>().is_some() {
                history::fixture::seed(&mut meter.lock().unwrap());
            }
            let sup = Arc::new(supervisor::start(
                path,
                vec!["serve".into()],
                Timeouts::default(),
                sink,
                credit.clone(),
                meter.clone(),
            ));
            let reader = match history {
                Some(db) => meter::query::CombatReader::with_history(meter, db),
                None => meter::query::CombatReader::new(meter),
            };
            app.manage(Arc::new(reader));
            commands::spawn_state_emitter(app.handle().clone(), sup.subscribe_state());
            let slot: SupervisorSlot = Mutex::new(Some(sup));
            app.manage(slot);
            app.manage(mode); app.manage(remote::Service::default());
            app.manage(StressDir::new(mode, stress));
            app.manage(credit);
            app.manage(subscriber);
            desktop::start(app.handle().clone(), instance, mode == LaunchMode::Live)?;
            Ok(())
        })
        .build(context)
        .expect("error while building tauri application");

    app.run(move |handle, event| {
        if matches!(event, RunEvent::Ready)
            && let Some(startup) = startup.take()
        {
            let slot = handle.state::<SupervisorSlot>();
            let states = slot.lock().unwrap().as_ref().map(|sup| sup.subscribe_state());
            let handle = handle.clone();
            std::thread::spawn(move || {
                if !states.is_some_and(|states| startup.ready(states)) {
                    handle.exit(1);
                }
            });
        }
        if let RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } = &event
            && label == "main"
            && handle.try_state::<desktop::Lifecycle>().is_some()
        {
            api.prevent_close();
            desktop::close(handle);
        }
        if let RunEvent::Exit = event {
            // Shutdown, wait for the core to exit (bounded), then kill it.
            // `try_state`: the hook may run when setup never finished.
            let sup = handle
                .try_state::<SupervisorSlot>()
                .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take());
            if let Some(sup) = sup {
                sup.shutdown();
            }
            if let Some(worker) = handle.try_state::<history::Worker>() {
                worker.shutdown();
            }
            // Tauri may terminate the process without dropping managed state.
            // Wait for the sidecar to exit before releasing its private cache.
            if let Some(cache) = handle.try_state::<commands::ReplayCache>() {
                drop(cache.0.lock().unwrap_or_else(|e| e.into_inner()).take());
            }
        }
    });
}


mod update;
