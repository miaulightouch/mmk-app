pub mod sidecar;

use std::sync::{Arc, RwLock};

use tauri::{Manager, RunEvent};

use sidecar::commands::{self, Subscriber, SupervisorSlot};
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
            commands::core_request,
            commands::core_data_dir,
        ])
        .setup(|app| {
            let subscriber = Arc::new(Subscriber::default());
            let sink_subscriber = subscriber.clone();
            let sink = Arc::new(move |f: sidecar::session::Forwarded| {
                sink_subscriber.deliver(commands::channel_payload(&f));
            });
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_default();
            let path = sidecar::core_path(std::env::var_os("MMK_CORE_PATH"), &exe_dir);
            let sup = supervisor::start(
                path,
                vec!["serve".into()],
                vec![],
                Timeouts::default(),
                sink,
            );
            commands::spawn_state_emitter(app.handle().clone(), sup.subscribe_state());
            let slot: SupervisorSlot = Arc::new(RwLock::new(Some(sup)));
            app.manage(slot);
            app.manage(subscriber);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Shutdown, wait for the core to exit (bounded), then kill it.
            let slot = handle.state::<SupervisorSlot>();
            let sup = slot.write().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(sup) = sup {
                sup.shutdown();
            }
        }
    });
}
