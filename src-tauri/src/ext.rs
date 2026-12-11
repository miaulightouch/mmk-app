//! Extensions (mmk-ext): loaded at start when turned on in the settings, from `extensions`
//! in the data folder (`%LOCALAPPDATA%\net.lightouch.mmk\extensions`).
//!
//! The tracker hands them the facts and game messages they asked for (tracker.rs, engine.rs); what their
//! backends publish goes to the UI as `ext` events. Their pages are served from `ext://localhost/<id>/<file>` to
//! the window, and from `/ext/<id>/<file>` to other devices (web.rs).

use crate::App;
use crate::engine::Engine;
use mmk_ext::host::{Folders, Host, Info, Published};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

/// Load the extensions as `config` says (none when they are off, `mmk-extra` too). Zips are unpacked into `extensions-unpacked` in the
/// cache folder, apart from `extensions`: on Windows the cache folder is the data folder
/// (%LOCALAPPDATA%\net.lightouch.mmk). Their pages' folders, by id, for serving them.
pub fn load(
    data_dir: &Path,
    cache_dir: &Path,
    config: &crate::config::Config,
    app_version: &str,
) -> (Host, HashMap<String, PathBuf>) {
    if !config.extensions {
        return (Host::none(), HashMap::new());
    }
    let extensions = data_dir.join("extensions");
    crate::fs::logged(
        "extensions",
        &extensions,
        std::fs::create_dir_all(&extensions),
    );
    let host = Host::load(
        &Folders {
            extensions: &extensions,
            unpack: &cache_dir.join("extensions-unpacked"),
            data: &data_dir.join("extension-data"),
        },
        app_version,
        &crate::texts::languages(),
        &config.extensions_off,
        &config.extension_order,
    );
    for i in host.list() {
        match &i.error {
            None if !i.enabled => crate::log::info(format_args!("extension: {} turned off", i.id)),
            None => crate::log::info(format_args!("extension: {} {} loaded", i.id, i.version)),
            Some(e) => crate::log::warn(format_args!("extension: {} not loaded: {e}", i.source)),
        }
    }
    let dirs = host.ui_dirs();
    (host, dirs)
}

/// What a backend published, as the UI gets it (`ext` events).
#[derive(Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ExtEvent {
    pub ext: String,
    pub topic: String,
    #[cfg_attr(test, ts(type = "unknown"))]
    pub data: serde_json::Value,
}

pub fn emit(app: &AppHandle, published: Vec<Published>) {
    for p in published {
        match serde_json::from_str(&p.json) {
            Ok(data) => crate::web::emit(
                app,
                "ext",
                ExtEvent {
                    ext: p.ext,
                    topic: p.topic,
                    data,
                },
            ),
            Err(e) => crate::log::warn(format_args!(
                "extension {}: {} is not JSON: {e}",
                p.ext, p.topic
            )),
        }
    }
}

/// A file of extension `id`'s page; `path` is `/<id>/<file>`.
pub fn file(app: &AppHandle, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let (id, rel) = path.trim_start_matches('/').split_once('/')?;
    let dir = app.try_state::<App>()?.ext_ui.get(id)?.clone();
    mmk_ext::host::ui_file(&dir, &percent_decode(rel))
}

/// ext://localhost/<id>/<file>, for the window. Another origin than the page's: modules need CORS.
pub fn response(app: &AppHandle, path: &str) -> tauri::http::Response<Vec<u8>> {
    let r = tauri::http::Response::builder()
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-cache");
    match file(app, path) {
        Some((body, mime)) => r.header("Content-Type", mime).body(body).unwrap(),
        None => r.status(404).body(Vec::new()).unwrap(),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// The commands that take the extensions' lock run off the main thread (`async`): an extension's backend runs while
// it is held (`ext_call`, and capturing's hooks), for as long as the extension takes, and the main thread (windows,
// tray, the other commands) must not wait for it. They take the extensions' lock only, never the tracker's
// (tracker.rs `Extensions`).

/// The extensions found (loaded or not, and why not); none while they are off.
#[tauri::command(async)]
pub fn extensions(st: State<'_, App>) -> Vec<Info> {
    list(&st.engine)
}

/// [`extensions`].
fn list(engine: &Engine) -> Vec<Info> {
    engine.ext.lock().list()
}

/// An extension's page asks its backend something; `args` is passed on as JSON.
#[tauri::command(async)]
pub fn ext_call(
    st: State<'_, App>,
    id: String,
    method: String,
    args: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    call(&st.engine, &id, &method, args)
}

/// [`ext_call`]: extension `id`'s backend answers `method` with `args`.
fn call(
    engine: &Engine,
    id: &str,
    method: &str,
    args: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let json = serde_json::to_string(&args.unwrap_or(serde_json::Value::Null))
        .map_err(|e| e.to_string())?;
    let answer = engine.ext.lock().call(id, method, &json)?;
    serde_json::from_str(&answer).map_err(|e| format!("{id}.{method}: not JSON: {e}"))
}

/// Open the extensions folder (made first if it isn't there). The app's own window only.
#[tauri::command]
pub fn ext_open_dir(st: State<App>) -> Result<(), String> {
    let dir = crate::data_folder(&st).join("extensions");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Remove extension `id` from the extensions folder (its zip or folder; what it kept in `extension-data` stays).
/// Takes effect at the next start. `extra` is not installed again after this.
#[tauri::command(async)]
pub fn ext_remove(st: State<'_, App>, id: String) -> Result<(), String> {
    let data_dir = crate::data_folder(&st).to_path_buf();
    let source = list(&st.engine)
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| PathBuf::from(i.source))
        .ok_or_else(|| format!("no extension {id}"))?;
    remove_source(&data_dir.join("extensions"), &source)?;
    if id == crate::extra_dl::ID {
        crate::extra_dl::mark(&data_dir);
    }
    crate::log::info(format_args!("extension: {id} removed"));
    Ok(())
}

/// Delete `source` (a zip or a folder) if it is directly inside `extensions`.
fn remove_source(extensions: &Path, source: &Path) -> Result<(), String> {
    let (dir, source) = (
        std::fs::canonicalize(extensions).map_err(|e| e.to_string())?,
        std::fs::canonicalize(source).map_err(|e| e.to_string())?,
    );
    if source.parent() != Some(dir.as_path()) {
        return Err(format!(
            "{} is not in the extensions folder",
            source.display()
        ));
    }
    if source.is_dir() {
        std::fs::remove_dir_all(&source)
    } else {
        std::fs::remove_file(&source)
    }
    .map_err(|e| format!("{}: {e}", source.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the extensions' commands do waits for the extensions only: not for the tracker, which capturing holds
    /// (and, before, the main thread held while an extension ran).
    #[test]
    fn the_extensions_commands_do_not_wait_for_the_tracker() {
        let tmp = tempfile::tempdir().unwrap();
        let store =
            crate::profile::Store::open(tmp.path().to_path_buf(), "tw", 30, Default::default());
        let engine = Engine::new(20.0, store);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let held = engine.tracker.lock();
            s.spawn(|| {
                tx.send((list(&engine).len(), call(&engine, "x", "m", None)))
                    .unwrap();
            });
            let got = rx.recv_timeout(std::time::Duration::from_secs(10));
            // Let go before checking: a command that waited for the tracker ends, and the test with it.
            drop(held);
            assert_eq!(got, Ok((0, Err("no extension x".to_string()))));
        });
    }

    /// Every command that takes the extensions' lock runs off the main thread: an extension's backend may run as
    /// long as it takes while that lock is held.
    #[test]
    fn the_extensions_commands_are_not_run_on_the_main_thread() {
        let src = include_str!("ext.rs");
        for f in ["extensions", "ext_call", "ext_remove"] {
            let at = src.find(&format!("pub fn {f}(")).unwrap();
            let before = src[..at].trim_end();
            assert!(
                before.ends_with("#[tauri::command(async)]"),
                "{f}: not #[tauri::command(async)]"
            );
        }
    }

    #[test]
    fn paths_are_decoded() {
        assert_eq!(percent_decode("ui/a%20b.js"), "ui/a b.js");
        assert_eq!(percent_decode("ui/%2e%2e/x"), "ui/../x");
        assert_eq!(percent_decode("50%"), "50%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn only_what_is_in_the_extensions_folder_is_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let ext = tmp.path().join("extensions");
        std::fs::create_dir_all(ext.join("dir")).unwrap();
        std::fs::write(ext.join("a.zip"), b"x").unwrap();
        std::fs::write(tmp.path().join("outside.zip"), b"x").unwrap();
        assert!(remove_source(&ext, &tmp.path().join("outside.zip")).is_err());
        assert!(remove_source(&ext, &ext.join("..").join("outside.zip")).is_err());
        remove_source(&ext, &ext.join("a.zip")).unwrap();
        remove_source(&ext, &ext.join("dir")).unwrap();
        assert!(
            !ext.join("a.zip").exists()
                && !ext.join("dir").exists()
                && tmp.path().join("outside.zip").exists()
        );
    }

    #[test]
    fn off_loads_none() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let (host, dirs) = load(&dir, &dir, &crate::config::Config::default(), "0");
        assert!(host.list().is_empty() && dirs.is_empty());
        assert!(!dir.join("extensions").exists());
    }
}
