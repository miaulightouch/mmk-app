//! Dev builds (the `dev` feature): playing a recording in place of capturing, and a data folder of their own.
#[cfg(feature = "dev")]
use crate::msg::Msg;
use crate::{App, log, start_capture};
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
    std::env::var_os("MMK_DATA_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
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

/// Where what can be made again is kept (the game's names and icons, unpacked extensions): the system's cache
/// folder for MMK, or with a data folder of its own (`MMK_DATA_DIR`), `cache` in that, so such a run shares
/// nothing with the usual one.
pub(crate) fn cache_dir(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    #[cfg(feature = "dev")]
    if dev_data_dir().is_some() {
        return data_dir.join("cache");
    }
    app.path()
        .app_cache_dir()
        .unwrap_or_else(|_| data_dir.to_path_buf())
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
pub(crate) async fn dev_replay(
    app: AppHandle,
    path: Option<String>,
    speed: Option<f64>,
) -> Result<(), Msg> {
    if dev_data_dir().is_none() && path.as_deref().is_some_and(|p| !p.is_empty()) {
        return Err(Msg::key("err.dev.replayNeedsDir"));
    }
    *REPLAY.lock() = path
        .filter(|p| !p.is_empty())
        .map(|p| (PathBuf::from(p), speed.unwrap_or(1.0)));
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = a.state::<App>();
        st.engine.stop();
        // Another source: started again even if a start running now starts the one before.
        st.starter.changed();
        start_capture(&a)
    })
    .await
    .map_err(Msg::text)?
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
    // The usual one (src/region.rs).
    if let Ok(usual) = app.path().app_local_data_dir().map(|d| d.join("captures")) {
        dirs.push(usual);
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    let mut recordings: Vec<DevRecording> = dirs
        .iter()
        .filter_map(|d| crate::fs::read_dir("dev recordings", d))
        .flat_map(|dir| dir.flatten())
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("pcap"))
        })
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let modified = m
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs_f64();
            Some(DevRecording {
                name: e.file_name().to_string_lossy().into_owned(),
                path: e.path().display().to_string(),
                bytes: m.len(),
                modified,
            })
        })
        .collect();
    recordings.sort_by(|a, b| b.modified.total_cmp(&a.modified));
    DevReplayInfo {
        data_dir: dev_data_dir().map(|d| d.display().to_string()),
        recordings,
    }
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
            log::warn(format_args!(
                "replay: MMK_REPLAY ignored without MMK_DATA_DIR"
            ));
        }
    }
}
