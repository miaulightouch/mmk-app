use crate::meter::field_recording::{FieldRecording, SettingError, SettingsRead, SettingsValues};
use crate::meter::query::{
    CombatReader, HitDetail, Page, Query, ReadError, ReadTarget, SourceSummary,
};
use crate::{
    history::{History, HistoryError, Scope, Summary},
    meter::SourceKey,
};
use std::sync::Arc;
use tauri::{Manager, State};

#[tauri::command]
pub async fn settings_read(
    settings: State<'_, Arc<FieldRecording>>,
) -> Result<SettingsRead, SettingError> {
    let settings = Arc::clone(&settings);
    tauri::async_runtime::spawn_blocking(move || settings.read_settings())
        .await
        .map_err(|_| SettingError::Unavailable)
}

#[tauri::command]
pub async fn settings_apply(
    life: State<'_, crate::desktop::Lifecycle>,
    settings: State<'_, Arc<FieldRecording>>,
    values: serde_json::Value,
    baseline: serde_json::Value,
) -> Result<SettingsRead, SettingError> {
    apply_settings(life, settings, values, baseline, None).await
}

pub(crate) async fn apply_settings(
    life: State<'_, crate::desktop::Lifecycle>,
    settings: State<'_, Arc<FieldRecording>>,
    values: serde_json::Value,
    baseline: serde_json::Value,
    remote: Option<Arc<CombatReader>>,
) -> Result<SettingsRead, SettingError> {
    // Keep details of invalid input out of IPC errors.
    let values = SettingsValues::try_from(values)?;
    let settings = Arc::clone(&settings);
    let write = life.begin().ok_or(SettingError::Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _write = write;
        match remote {
            Some(reader) => settings.apply_remote(values, baseline, &reader),
            None => settings.apply_settings(values, baseline),
        }
    })
    .await
    .map_err(|_| SettingError::Unavailable)?
}

#[tauri::command]
pub async fn combat_get_automatic_history(
    settings: State<'_, Arc<FieldRecording>>,
) -> Result<bool, SettingError> {
    let settings = Arc::clone(&settings);
    tauri::async_runtime::spawn_blocking(move || settings.automatic())
        .await
        .map_err(|_| SettingError::Unavailable)?
}

#[tauri::command]
pub async fn combat_set_automatic_history(
    life: State<'_, crate::desktop::Lifecycle>,
    settings: State<'_, Arc<FieldRecording>>,
    enabled: bool,
) -> Result<(), SettingError> {
    let settings = Arc::clone(&settings);
    let guard = life.begin().ok_or(SettingError::Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || { let _guard = guard; settings.set_automatic(enabled) })
        .await
        .map_err(|_| SettingError::Unavailable)?
}

#[tauri::command]
pub async fn combat_get_field_recording(
    settings: State<'_, Arc<FieldRecording>>,
) -> Result<bool, SettingError> {
    let settings = Arc::clone(&settings);
    tauri::async_runtime::spawn_blocking(move || settings.enabled())
        .await
        .map_err(|_| SettingError::Unavailable)?
}

#[tauri::command]
pub async fn combat_set_field_recording(
    life: State<'_, crate::desktop::Lifecycle>,
    settings: State<'_, Arc<FieldRecording>>,
    enabled: bool,
) -> Result<(), SettingError> {
    let settings = Arc::clone(&settings);
    let guard = life.begin().ok_or(SettingError::Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || { let _guard = guard; settings.set(enabled) })
        .await
        .map_err(|_| SettingError::Unavailable)?
}

#[tauri::command]
pub fn combat_current(
    reader: State<'_, Arc<CombatReader>>,
) -> Result<Option<SourceSummary>, ReadError> {
    reader.current()
}

#[tauri::command]
pub async fn combat_query(
    _app: tauri::AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    request: Query,
) -> Result<Page, ReadError> {
    read_page(_app, reader, request, None).await
}

pub(crate) async fn read_page(
    _app: tauri::AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    request: Query,
    share: Option<Arc<crate::history::Share>>,
) -> Result<Page, ReadError> {
    let reader = Arc::clone(&reader);
    let page = tauri::async_runtime::spawn_blocking(move || {
        reader.query_in(request, share.as_deref())
    })
    .await
    .map_err(|_| ReadError::Unavailable)??;
    #[cfg(debug_assertions)]
    if _app
        .try_state::<crate::history::fixture::Fixture>()
        .is_some()
    {
        let mut page = page;
        page.synthetic = true;
        return Ok(page);
    }
    Ok(page)
}

#[tauri::command]
pub async fn combat_hit(
    reader: State<'_, Arc<CombatReader>>,
    target: ReadTarget,
    hit_id: String,
    version: String,
    through_order: Option<String>,
    playhead_ns: Option<String>,
) -> Result<HitDetail, ReadError> {
    let reader = Arc::clone(&reader);
    let id = hit_id.parse().map_err(|_| ReadError::Invalid)?;
    let version = version.parse().map_err(|_| ReadError::Invalid)?;
    let playback = crate::meter::query::Playback {
        through_order: through_order
            .map(|v| v.parse())
            .transpose()
            .map_err(|_| ReadError::Invalid)?,
        playhead_ns: playhead_ns
            .map(|v| v.parse())
            .transpose()
            .map_err(|_| ReadError::Invalid)?,
    };
    tauri::async_runtime::spawn_blocking(move || reader.hit_at(target, id, version, playback))
        .await
        .map_err(|_| ReadError::Unavailable)?
}

// Only the reader can establish the account and region. A supplied generation
// can narrow a list request but cannot grant access to any other source.
async fn with_history<T: Send + Default + 'static>(
    app: tauri::AppHandle,
    reader: &Arc<CombatReader>,
    operation: impl FnOnce(&History, &CombatReader, &(SourceKey, Scope)) -> Result<T, HistoryError>
    + Send
    + 'static,
) -> Result<T, ReadError> {
    let auth = match reader.scope() {
        Ok(auth) => auth,
        Err(ReadError::NotFound) => return Ok(T::default()),
        Err(err) => return Err(err),
    };
    let db = app
        .try_state::<History>()
        .ok_or(ReadError::Unavailable)?
        .inner()
        .clone();
    let reader = reader.clone();
    tauri::async_runtime::spawn_blocking(move || operation(&db, &reader, &auth))
        .await
        .map_err(|_| ReadError::Unavailable)?
        .map_err(|_| ReadError::Unavailable)
}

#[tauri::command]
pub async fn guild_history(
    reader: State<'_, Arc<CombatReader>>,
    request: crate::history::guild::Request,
) -> Result<crate::history::guild::Page, ReadError> {
    let reader = reader.inner().clone();
    tauri::async_runtime::spawn_blocking(move || reader.guild_history(request))
        .await
        .map_err(|_| ReadError::Unavailable)?
}

#[tauri::command]
pub async fn history_list(
    app: tauri::AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    source: Option<SourceKey>,
) -> Result<Vec<Summary>, ReadError> {
    with_history(app, &reader, move |db, reader, auth| {
        if source.is_some_and(|s| s != auth.0) {
            return Ok(Vec::new());
        }
        db.entries(reader, auth)
    })
    .await
}

fn history_id(id: &str) -> Result<i64, ReadError> {
    id.parse::<i64>()
        .ok()
        .filter(|&n| n > 0 && n.to_string() == id)
        .ok_or(ReadError::Invalid)
}

#[tauri::command]
pub async fn history_remove(
    app: tauri::AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    id: String,
    version: String,
) -> Result<bool, ReadError> {
    let id = history_id(&id)?;
    let version = version.parse().map_err(|_| ReadError::Invalid)?;
    with_history(app, &reader, move |db, reader, auth| {
        db.delete_current(reader, auth, id, version)
    })
    .await
}

#[tauri::command]
pub async fn history_export(
    app: tauri::AppHandle,
    window: tauri::Window,
    reader: State<'_, Arc<CombatReader>>,
    id: String,
    version: String,
) -> Result<bool, ReadError> {
    let id = history_id(&id)?;
    let version = version.parse().map_err(|_| ReadError::Invalid)?;
    with_history(app, &reader, move |db, reader, auth| {
        db.export(reader, auth, id, version, || choose_csv(&window))
    })
    .await
}

fn choose_csv(window: &tauri::Window) -> Result<Option<std::path::PathBuf>, HistoryError> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::{
        Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
        core::{PWSTR, w},
    };
    #[cfg(debug_assertions)]
    if window
        .try_state::<crate::history::fixture::Fixture>()
        .is_some()
    {
        return Ok(None);
    }
    let mut buffer = vec![0u16; 32768];
    for (slot, ch) in buffer.iter_mut().zip("mmk.csv".encode_utf16()) {
        *slot = ch
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(window.hwnd().map_err(|_| HistoryError::Unavailable)?.0),
        lpstrFilter: w!("CSV (*.csv)\0*.csv\0"),
        lpstrDefExt: w!("csv"),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_NOTESTFILECREATE,
        ..Default::default()
    };
    // SAFETY: The static strings and writable buffer live through this modal
    // call, and nMaxFile is its capacity in UTF-16 code units.
    if !unsafe { GetSaveFileNameW(&mut dialog) }.as_bool() {
        // SAFETY: Called on the dialog thread immediately after failure.
        return if unsafe { CommDlgExtendedError() }.0 == 0 {
            Ok(None)
        } else {
            Err(HistoryError::Unavailable)
        };
    }
    let len = buffer
        .iter()
        .position(|&ch| ch == 0)
        .ok_or(HistoryError::Invalid)?;
    Ok(Some(OsString::from_wide(&buffer[..len]).into()))
}
