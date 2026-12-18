use crate::desktop::Lifecycle;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path, process::Command, sync::Mutex};
use tauri::State;

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Status,
    Apply,
    Restore,
    Recover,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum CopyState {
    Original,
    OriginalReadOnly,
    Applied,
    PendingApply,
    PendingRestore,
    Cleanup,
    Blocked,
    Repaired,
    Unknown,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    state: CopyState,
    copied: u64,
}

type Result<T> = std::result::Result<T, &'static str>;

fn is_game(name: &str) -> bool {
    name.eq_ignore_ascii_case("MabinogiMobile.exe")
}

#[cfg(windows)]
fn game_idle() -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_NO_MORE_FILES},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    };
    // Read only the executable names from an OS snapshot. No game handle.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        let mut seen = false;
        let idle = loop {
            if let Err(error) = next {
                break seen && error.code() == ERROR_NO_MORE_FILES.to_hresult();
            }
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if len == 0
                || len == entry.szExeFile.len()
                || is_game(&String::from_utf16_lossy(&entry.szExeFile[..len]))
            {
                break false;
            }
            seen = true;
            next = Process32NextW(snapshot, &mut entry);
        };
        let _ = CloseHandle(snapshot);
        idle
    }
}

#[cfg(windows)]
fn free_bytes(dir: &Path) -> Result<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let path = HSTRING::from(dir.as_os_str());
    let mut free = 0;
    // The input and output live until Win32 returns.
    unsafe { GetDiskFreeSpaceExW(&path, Some(&mut free), None, None) }.map_err(|_| "failed")?;
    Ok(free)
}

#[cfg(not(windows))]
fn game_idle() -> bool {
    false
}

#[cfg(not(windows))]
fn free_bytes(_: &Path) -> Result<u64> {
    Err("failed")
}

fn checked_tool(path: &Path, expected: &str) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        if path
            .symlink_metadata()
            .map_err(|_| "missing")?
            .file_attributes()
            & 0x400
            != 0
        {
            return Err("missing");
        }
        options.share_mode(1); // deny writes and replacement until the child exits
    }
    let mut file = options.open(path).map_err(|_| "missing")?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(32 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| "missing")?;
    if file.metadata().map_err(|_| "missing")?.len() != bytes.len() as u64 {
        return Err("missing");
    }
    let hash: String = digest(&SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !hash.eq_ignore_ascii_case(expected) {
        return Err("missing");
    }
    Ok(file)
}

fn available(dir: &Path, action: Action) -> Result<u64> {
    if action != Action::Status {
        free_bytes(dir)
    } else {
        Ok(0)
    }
}

fn run(dir: &Path, action: Action, expected: &str, idle: impl FnOnce() -> bool) -> Result<Report> {
    let path = dir.join("mmk-assets.exe");
    let _tool = checked_tool(&path, expected)?;
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let arg = match action {
        Action::Status => "status",
        Action::Apply if !idle() => return Err("game"),
        Action::Apply => "apply",
        Action::Restore => "restore",
        Action::Recover => "recover",
    };
    let free = available(dir, action)?;
    let output = cmd
        .current_dir(dir)
        .args(["desktop", "--offline-copy", arg])
        .arg(free.to_string())
        .output()
        .map_err(|_| "failed")?;
    if !output.status.success() {
        return Err("failed");
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "failed")
}

#[tauri::command]
pub async fn voice_copy(life: State<'_, Lifecycle>, action: Action) -> Result<Report> {
    static LOCK: Mutex<()> = Mutex::new(());
    let write = life.begin().ok_or("failed")?;
    tauri::async_runtime::spawn_blocking(move || {
        let _write = write;
        let _lock = LOCK.try_lock().map_err(|_| "busy")?;
        let exe = std::env::current_exe().map_err(|_| "missing")?;
        let pin = option_env!("MMK_ASSETS_SHA256").ok_or("missing")?;
        run(exe.parent().ok_or("missing")?, action, pin, game_idle)
    })
    .await
    .map_err(|_| "failed")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn recovery_has_disk_space_for_transaction_preflight() {
        let dir = tempfile::tempdir().unwrap();
        assert!(available(dir.path(), Action::Recover).unwrap() > 1024 * 1024);
    }

    #[test]
    fn mismatched_tool_and_running_game_fail_before_launch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mmk-assets.exe");
        std::fs::write(&path, b"abc").unwrap();
        assert!(matches!(
            run(dir.path(), Action::Status, "bad", || true),
            Err("missing")
        ));
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(matches!(
            run(dir.path(), Action::Apply, hash, || false),
            Err("game")
        ));
        assert!(is_game("MabinogiMobile.EXE"));
        assert!(!is_game("MabinogiMobile.exe.bak"));
    }

    #[test]
    fn ipc_rejects_developer_commands_and_unknown_states() {
        for value in [
            "interrupt",
            "dump",
            "manual",
            "serve",
            "fetch",
            "apply --offline-copy",
            "originalReadOnly",
        ] {
            assert!(serde_json::from_value::<Action>(serde_json::json!(value)).is_err());
        }
        for state in [
            "pendingApply",
            "pendingRestore",
            "cleanup",
            "blocked",
            "originalReadOnly",
        ] {
            assert!(
                serde_json::from_value::<Report>(serde_json::json!({"state":state,"copied":0}))
                    .is_ok()
            );
        }
        // Older tools could recover a restore by reapplying Japanese.
        assert!(serde_json::from_str::<Report>(r#"{"state":"pending","copied":0}"#).is_err());
        assert!(serde_json::from_str::<Report>(r#"{"state":"empty","copied":0}"#).is_err());
    }
}
