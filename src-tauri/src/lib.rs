mod combat;
pub mod history;
pub mod meter;
pub mod sidecar;

use std::sync::{Arc, Mutex};

use tauri::{Manager, RunEvent};

use sidecar::commands::{self, StressDir, Subscriber, SupervisorSlot};
use sidecar::credit::{CREDIT_BYTES, Credit};
use sidecar::supervisor::{self, Timeouts};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Info)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            combat::combat_get_automatic_history,
            combat::combat_set_automatic_history,
            combat::combat_get_field_recording,
            combat::combat_set_field_recording,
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
            commands::core_request,
            commands::core_data_dir,
            commands::stress_config,
            commands::stress_finish,
        ])
        .setup(|app| {
            let stress = std::env::var_os("MMK_STRESS").map(std::path::PathBuf::from);
            let mode = commands::launch_mode(
                stress.is_some(),
                std::env::var_os("MMK_RECORDING_TEST").as_deref(),
            );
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
            let path = sidecar::core_path(std::env::var_os("MMK_CORE_PATH"), &exe_dir);
            let mut meter = meter::Meter::default();
            meter.observed = true;
            let settings = Arc::new(meter::field_recording::FieldRecording::load(
                app.path().app_config_dir().ok(),
            ));
            if settings.enabled().is_err() || settings.automatic().is_err() {
                log::warn!("Could not load history preferences");
            }
            app.manage(settings.clone());
            let directory =
                history::production_directory(mode, app.path().app_local_data_dir().ok());
            #[cfg(debug_assertions)]
            let directory = directory.or_else(|| {
                if mode != commands::LaunchMode::Recording {
                    return None;
                }
                let id = std::env::var("MMK_HISTORY_TEST_ID").ok()?;
                if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                Some(std::env::temp_dir().join(format!("mmk-history-{id}")))
            });
            #[cfg(debug_assertions)]
            let directory = if mode == commands::LaunchMode::Recording
                && std::env::var("MMK_HISTORY_FIXTURE").as_deref() == Ok("1")
                && let Some(root) = &directory
            {
                // Require an unused child of the per-test temporary directory.
                // Never attach the fixture to the production database or settings.
                let fresh = root.join("fixture");
                std::fs::create_dir(&fresh)?;
                app.manage(history::fixture::Fixture);
                Some(fresh)
            } else {
                directory
            };
            let history = directory.map(|dir| {
                #[cfg(debug_assertions)]
                let settings = if mode == commands::LaunchMode::Recording {
                    Arc::new(meter::field_recording::FieldRecording::load(Some(
                        dir.clone(),
                    )))
                } else {
                    settings
                };
                let db = history::History::new(dir, settings);
                app.manage(db.clone());
                match db.attach(&mut meter) {
                    Ok(worker) => {
                        app.manage(worker);
                    }
                    Err(e) => log::warn!("Could not start history worker ({e:?})"),
                }
                db
            });
            let meter = Arc::new(Mutex::new(meter));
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
            app.manage(mode);
            app.manage(StressDir(stress));
            app.manage(credit);
            app.manage(subscriber);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| {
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
        }
    });
}
