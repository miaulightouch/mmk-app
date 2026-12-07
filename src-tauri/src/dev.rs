//! Dev builds (the `dev` feature): playing a recording in place of capturing, and a data folder of their own.
#[cfg(feature = "dev")]
use crate::{App, begin, log};
#[cfg(feature = "dev")]
use parking_lot::Mutex;
#[cfg(feature = "dev")]
use serde::Serialize;
use std::path::PathBuf;
#[cfg(feature = "dev")]
use tauri::State;
use tauri::{AppHandle, Manager};

/// A recording to play in place of capturing, at a speed, for measuring and testing: from
/// `MMK_REPLAY=<file.pcap>[,<speed>]` when starting, or `dev_replay`. Dev builds only: those without
/// `--no-default-features` (see the `dev` feature in Cargo.toml).
#[cfg(feature = "dev")]
static REPLAY: Mutex<Option<(PathBuf, f64)>> = Mutex::new(None);

/// Settings and data of their own for dev builds started with `MMK_DATA_DIR=<dir>`, so trying things out
/// (replays above all) leaves the real ones alone. Replays need it.
#[cfg(feature = "dev")]
pub(crate) fn dev_data_dir() -> Option<PathBuf> {
    std::env::var_os("MMK_DATA_DIR").filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// Where settings and data (fights, recordings, log) are kept: one folder, on this PC only
/// (`%LOCALAPPDATA%\net.lightouch.mmk`).
pub(crate) fn data_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    #[cfg(feature = "dev")]
    if let Some(d) = dev_data_dir() {
        return Ok(d);
    }
    app.path().app_local_data_dir()
}

/// The settings used to be in the roaming folder (`%APPDATA%\net.lightouch.mmk`): taken over once, at start.
pub(crate) fn adopt_old_config(app: &AppHandle, dir: &std::path::Path) {
    #[cfg(feature = "dev")]
    if dev_data_dir().is_some() {
        return;
    }
    if let Ok(old) = app.path().app_config_dir() {
        adopt_config(&old, dir);
    }
}

/// Move `config.json` from `old` (where earlier versions kept it) into `dir`, unless `dir` has one already; the
/// old folder goes too when nothing else is in it.
fn adopt_config(old: &std::path::Path, dir: &std::path::Path) {
    let (from, to) = (old.join("config.json"), dir.join("config.json"));
    if old == dir || !from.is_file() || to.exists() {
        return;
    }
    let moved = std::fs::create_dir_all(dir).and_then(|()| std::fs::copy(&from, &to)).and_then(|_| std::fs::remove_file(&from));
    match moved {
        Ok(()) => {
            // Only when empty.
            let _ = std::fs::remove_dir(old);
            crate::log::info(format_args!("settings: moved from {} to {}", from.display(), to.display()));
        }
        Err(e) => crate::log::warn(format_args!("settings: moving {} to {}: {e}", from.display(), to.display())),
    }
}

/// Where what can be made again is kept (the game's names and icons, unpacked extensions): the system's cache
/// folder for MMK, or with a data folder of its own (`MMK_DATA_DIR`), `cache` in that, so such a run shares
/// nothing with the usual one.
pub(crate) fn cache_dir(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    #[cfg(feature = "dev")]
    if dev_data_dir().is_some() {
        return data_dir.join("cache");
    }
    app.path().app_cache_dir().unwrap_or_else(|_| data_dir.to_path_buf())
}

pub(crate) fn replay() -> Option<(PathBuf, f64)> {
    #[cfg(feature = "dev")]
    return REPLAY.lock().clone();
    #[cfg(not(feature = "dev"))]
    None
}

/// Play `path` at `speed` times its pace in place of capturing, or capture again (no `path`).
#[cfg(feature = "dev")]
#[tauri::command]
pub(crate) async fn dev_replay(app: AppHandle, path: Option<String>, speed: Option<f64>) -> Result<(), String> {
    if dev_data_dir().is_none() && path.as_deref().is_some_and(|p| !p.is_empty()) {
        return Err("重播只能在以 MMK_DATA_DIR 指定獨立資料夾啟動時使用，以免寫進真正的戰鬥紀錄".into());
    }
    *REPLAY.lock() = path.filter(|p| !p.is_empty()).map(|p| (PathBuf::from(p), speed.unwrap_or(1.0)));
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        a.state::<App>().engine.stop();
        begin(&a)
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|_| ())
}

/// A recording, for replaying (dev builds).
#[cfg(feature = "dev")]
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevRecording {
    name: String,
    path: String,
    bytes: u64,
    /// Last written, Unix seconds.
    modified: f64,
}

/// What can be replayed (dev builds).
#[cfg(feature = "dev")]
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevReplayInfo {
    /// The data folder of its own (`MMK_DATA_DIR`) that replays need; None when started without one.
    data_dir: Option<String>,
    recordings: Vec<DevRecording>,
}

/// What `dev_replay` can play: the recordings in this run's recordings folder, in its data folder's (when
/// recordings are saved elsewhere) and in the usual one (when this run keeps its data elsewhere), newest first. Being there at all tells the UI this is a dev build.
#[cfg(feature = "dev")]
#[tauri::command]
pub(crate) fn dev_recordings(app: AppHandle, state: State<'_, App>) -> DevReplayInfo {
    let mut dirs = vec![state.captures_dir(), state.default_captures_dir.clone()];
    // The usual one of the service followed (src/region.rs).
    if let Ok(usual) = app.path().app_local_data_dir().map(|d| d.join(state.region.region).join("captures")) {
        dirs.push(usual);
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    let mut recordings: Vec<DevRecording> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|dir| dir.flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("pcap")))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let modified = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
            Some(DevRecording { name: e.file_name().to_string_lossy().into_owned(), path: e.path().display().to_string(), bytes: m.len(), modified })
        })
        .collect();
    recordings.sort_by(|a, b| b.modified.total_cmp(&a.modified));
    DevReplayInfo { data_dir: dev_data_dir().map(|d| d.display().to_string()), recordings }
}

/// `MMK_REPLAY=<file.pcap>[,<speed>]` when starting: play it in place of capturing.
pub(crate) fn replay_from_env() {
    #[cfg(feature = "dev")]
    if let Some(v) = std::env::var("MMK_REPLAY").ok().filter(|v| !v.is_empty()) {
        if dev_data_dir().is_some() {
            let (path, speed) = match v.rsplit_once(',') {
                Some((p, s)) => (p, s.trim().parse().unwrap_or(1.0)),
                None => (v.as_str(), 1.0),
            };
            *REPLAY.lock() = Some((PathBuf::from(path), speed));
        } else {
            log::warn(format_args!("replay: MMK_REPLAY ignored without MMK_DATA_DIR"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::adopt_config;

    #[test]
    fn settings_of_the_old_folder_are_taken_over_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, dir) = (tmp.path().join("roaming"), tmp.path().join("local"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.json"), "{\"idleSecs\": 7}").unwrap();
        adopt_config(&old, &dir);
        assert_eq!(std::fs::read_to_string(dir.join("config.json")).unwrap(), "{\"idleSecs\": 7}");
        assert!(!old.exists());

        // Settings already here are kept, and the old ones left where they are.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.json"), "{}").unwrap();
        adopt_config(&old, &dir);
        assert_eq!(std::fs::read_to_string(dir.join("config.json")).unwrap(), "{\"idleSecs\": 7}");
        assert!(old.join("config.json").exists());
    }

    #[test]
    fn an_old_folder_holding_more_is_left() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, dir) = (tmp.path().join("roaming"), tmp.path().join("local"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.json"), "{}").unwrap();
        std::fs::write(old.join("other.txt"), "x").unwrap();
        adopt_config(&old, &dir);
        assert!(dir.join("config.json").exists() && !old.join("config.json").exists() && old.join("other.txt").exists());
    }
}
