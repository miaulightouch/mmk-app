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
            commands::core_state,
            commands::core_subscribe,
            commands::core_ack,
            commands::core_unsubscribe,
            commands::core_request,
            commands::core_data_dir,
            commands::app_clock,
            commands::stress_config,
            commands::stress_finish,
        ])
        .setup(|app| {
            let credit = Arc::new(Credit::new(CREDIT_BYTES));
            let subscriber = Arc::new(Subscriber::with_credit(credit.clone()));
            let sink_subscriber = subscriber.clone();
            let sink = Arc::new(move |f: sidecar::session::Forwarded| {
                sink_subscriber.deliver(commands::channel_payload(&f));
            });
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_default();
            let path = sidecar::core_path(std::env::var_os("MMK_CORE_PATH"), &exe_dir);
            let sup = Arc::new(supervisor::start_with_credit(
                path,
                vec!["serve".into()],
                vec![],
                Timeouts::default(),
                sink,
                Some(credit.clone()),
            ));
            commands::spawn_state_emitter(app.handle().clone(), sup.subscribe_state());
            let slot: SupervisorSlot = Mutex::new(Some(sup));
            app.manage(slot);
            // The stress run is a development tool: release builds ignore it.
            let stress = std::env::var_os("MMK_STRESS")
                .filter(|_| cfg!(debug_assertions))
                .map(std::path::PathBuf::from);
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
        }
    });
}
