//! Self-update of the portable exe from GitHub Releases (there is no installer). A release carries
//! `MMK.exe`, its signature `MMK.exe.sig` (Tauri / minisign format) and `latest.json` =
//! {"version": "x.y.z"}. When the latest release is newer, its exe is downloaded, checked against the
//! public key built in and swapped for the running one; the new one is started and waits until this
//! one has exited (the single-instance check would otherwise send it back to us).
//!
//! Build-time settings (release workflow): MMK_REPO = GitHub OWNER/REPO the releases are on,
//! MMK_UPDATER_PUBKEY = the signing key's public key (base64, as printed by `tauri signer`).
//! Testing: MMK_UPDATE_BASE = a directory URL holding latest.json, MMK.exe and MMK.exe.sig.
//!
//! The exe is signed with its version (`tauri signer sign --app-version`, in the signature's trusted
//! comment): it is taken only as the version latest.json names, and only when that is newer, so an
//! older signed exe cannot be offered in its place.
use crate::msg::Msg;
use base64::Engine;
use parking_lot::Mutex;
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Name of the exe in a release (`mainBinaryName` in tauri.conf.json).
const EXE: &str = "MMK.exe";
/// Argument the new exe is started with, followed by the id of the process it waits for.
const AFTER_UPDATE: &str = "--after-update";
/// Larger downloads are refused.
const MAX_BYTES: u64 = 256 << 20;

/// URL of a file of the latest release.
fn url(file: &str) -> Result<String, Msg> {
    if let Ok(base) = std::env::var("MMK_UPDATE_BASE") {
        return Ok(format!("{}/{file}", base.trim_end_matches('/')));
    }
    let repo = option_env!("MMK_REPO")
        .filter(|r| !r.is_empty())
        .ok_or(Msg::key("err.update.noSource"))?;
    Ok(format!(
        "https://github.com/{repo}/releases/latest/download/{file}"
    ))
}

/// GET `url` into memory; `progress(received, total)` is called while reading (total 0 if unknown).
pub(crate) fn get(url: &str, progress: &dyn Fn(u64, u64)) -> Result<Vec<u8>, Msg> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        // Windows' own TLS and root certificates (no TLS stack or root list of our own in the exe).
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let fail = |e: &dyn std::fmt::Display| {
        Msg::with("err.update.downloadFailed", &[("url", &url), ("e", e)])
    };
    let mut resp = agent.get(url).call().map_err(|e| fail(&e))?;
    let total = resp.body().content_length().unwrap_or(0);
    let mut reader = resp.body_mut().with_config().limit(MAX_BYTES).reader();
    let mut body = Vec::with_capacity(total.min(MAX_BYTES) as usize);
    let mut buf = vec![0u8; 64 << 10];
    loop {
        match reader.read(&mut buf).map_err(|e| fail(&e))? {
            0 => return Ok(body),
            n => {
                body.extend_from_slice(&buf[..n]);
                progress(body.len() as u64, total);
            }
        }
    }
}

/// A release's version as every release file and file name writes it: `MAJOR.MINOR.PATCH` and nothing else (no `v`,
/// no spaces, no pre-release or build part; CONTRIBUTING.md, Versioning). Anything else is None: it is refused, not
/// read as some version close to it.
pub(crate) fn version(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v)
        .ok()
        .filter(|x| x.pre.is_empty() && x.build.is_empty())
}

/// `latest` if it is newer than `current`; an error if either is not a release version.
fn newer(latest: &str, current: &str) -> Result<Option<String>, Msg> {
    let l = version(latest).ok_or(Msg::key("err.update.manifestInvalid"))?;
    let c = version(current).ok_or_else(|| {
        Msg::text(format!(
            "this build's version {current:?} is not MAJOR.MINOR.PATCH"
        ))
    })?;
    Ok((l > c).then(|| latest.to_string()))
}

/// Version of the latest release, if newer than this build.
fn check() -> Result<Option<String>, Msg> {
    let body = get(&url("latest.json")?, &|_, _| {})?;
    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| Msg::key("err.update.manifestInvalid"))?;
    let latest = v
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or(Msg::key("err.update.manifestInvalid"))?;
    newer(latest, env!("CARGO_PKG_VERSION"))
}

/// The version a signature was made for: `version:x.y.z` in its trusted comment
/// (`timestamp:…<TAB>file:…<TAB>version:…`).
fn signed_version(trusted_comment: &str) -> Option<&str> {
    trusted_comment
        .split('\t')
        .find_map(|f| f.trim().strip_prefix("version:"))
}

/// Tauri signature: base64 of a minisign signature, checked with `key` (base64, as printed by
/// `tauri signer`), and made for `version`.
pub(crate) fn verify(data: &[u8], sig: &[u8], key: &str, version: &str) -> Result<(), Msg> {
    let b64 = |s: &[u8]| -> Result<String, Msg> {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(s.trim_ascii())
            .map_err(Msg::text)?;
        String::from_utf8(raw).map_err(Msg::text)
    };
    let pk = b64(key.as_bytes())
        .and_then(|k| minisign_verify::PublicKey::decode(&k).map_err(Msg::text))
        .map_err(|e| Msg::with("err.update.badPublicKey", &[("e", &e)]))?;
    let sig = b64(sig)
        .and_then(|s| minisign_verify::Signature::decode(&s).map_err(Msg::text))
        .map_err(|e| Msg::with("err.update.badSignature", &[("e", &e)]))?;
    pk.verify(data, &sig, true)
        .map_err(|e| Msg::with("err.update.signatureFailed", &[("e", &e)]))?;
    match signed_version(sig.trusted_comment()) {
        // Both are written MAJOR.MINOR.PATCH, so the same version is the same text.
        Some(v) if v == version && self::version(v).is_some() => Ok(()),
        Some(v) => Err(Msg::with(
            "err.update.signatureVersion",
            &[("a", &v), ("b", &version)],
        )),
        None => Err(Msg::key("err.update.signatureNoVersion")),
    }
}

/// Put `new` in place of the exe at `exe`, keeping the old one as `<exe>.old` (a running exe can be
/// renamed but not overwritten).
fn swap(exe: &Path, new: &[u8]) -> Result<(), Msg> {
    let (tmp, old) = (exe.with_extension("exe.new"), exe.with_extension("exe.old"));
    fs::write(&tmp, new).map_err(|e| Msg::with("err.update.writeFailed", &[("e", &e)]))?;
    crate::fs::remove("update", &old, false);
    if let Err(e) = fs::rename(exe, &old) {
        crate::fs::remove("update", &tmp, false);
        return Err(Msg::with("err.update.replaceFailed", &[("e", &e)]));
    }
    if let Err(e) = fs::rename(&tmp, exe) {
        if let Err(back) = fs::rename(&old, exe) {
            // The exe is not where it is started from: only `<exe>.old` is left. Said as loudly as the log can.
            crate::log::error(format_args!(
                "update: {} not put back from {} after the new one failed ({e}): {back}",
                exe.display(),
                old.display()
            ));
        }
        crate::fs::remove("update", &tmp, false);
        return Err(Msg::with("err.update.replaceFailed", &[("e", &e)]));
    }
    Ok(())
}

/// Download the latest exe, verify it and put it in place of the running one. Returns its path.
fn download(progress: &dyn Fn(u64, u64)) -> Result<PathBuf, Msg> {
    let key = option_env!("MMK_UPDATER_PUBKEY")
        .filter(|k| !k.is_empty())
        .ok_or(Msg::key("err.update.noPublicKey"))?;
    let version = check()?.ok_or(Msg::key("err.update.upToDate"))?;
    let sig = get(&url(&format!("{EXE}.sig"))?, &|_, _| {})?;
    let new = get(&url(EXE)?, progress)?;
    verify(&new, &sig, key, &version)?;
    let exe = std::env::current_exe().map_err(Msg::text)?;
    swap(&exe, &new)?;
    Ok(exe)
}

/// At start: after an update, wait (a while at most) for the old process to exit, then delete the
/// `<exe>.old` it left. Run before the single-instance check.
pub fn after_start() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(AFTER_UPDATE)
        && let Some(pid) = args.next().and_then(|p| p.parse().ok())
    {
        // Until the old one has saved and exited. Should it hang, the start goes on after a while:
        // the single-instance check then hands over to it (and this one ends), as a normal start would.
        wait_exit(pid, Duration::from_secs(120));
    }
    if let Ok(exe) = std::env::current_exe() {
        crate::fs::remove("update", &exe.with_extension("exe.old"), false);
    }
}

/// Start MMK again: a new process that waits for this one to exit (as after an update), then this one exits the
/// normal way, so the fight in progress is saved. False when the new one could not be started (nothing changes).
pub(crate) fn restart(app: &AppHandle) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if std::process::Command::new(&exe)
        .arg(AFTER_UPDATE)
        .arg(std::process::id().to_string())
        .spawn()
        .is_err()
    {
        return false;
    }
    app.exit(0);
    true
}

fn wait_exit(pid: u32, timeout: Duration) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, timeout.as_millis() as u32);
            CloseHandle(h);
        }
    }
}

/// What the last look for an update found. Kept here, so a window made again (from the tray) shows it
/// without looking again.
#[derive(Clone, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct UpdaterState {
    /// A newer version on offer.
    pub latest: Option<String>,
    /// Looked at least once, successfully.
    pub checked: bool,
    pub checking: bool,
    /// Why the last look failed.
    pub error: Option<Msg>,
}

static STATE: Mutex<UpdaterState> = Mutex::new(UpdaterState {
    latest: None,
    checked: false,
    checking: false,
    error: None,
});

/// How often the app looks for an update while it runs.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Look for an update and keep what was found; the window hears of it as `update-state`.
fn check_and_keep(app: &AppHandle) -> UpdaterState {
    {
        let mut s = STATE.lock();
        if s.checking {
            return s.clone();
        }
        s.checking = true;
    }
    let _ = app.emit_to(
        crate::web::MAIN_WINDOW,
        "update-state",
        STATE.lock().clone(),
    );
    let found = check();
    let s = {
        let mut s = STATE.lock();
        s.checking = false;
        match found {
            Ok(latest) => (s.latest, s.checked, s.error) = (latest, true, None),
            Err(e) => s.error = Some(e),
        }
        s.clone()
    };
    let _ = app.emit_to(crate::web::MAIN_WINDOW, "update-state", s.clone());
    s
}

/// Look for an update at start, then every `CHECK_EVERY`.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            check_and_keep(&app);
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// What the last look for an update found.
#[tauri::command]
pub fn update_state() -> UpdaterState {
    STATE.lock().clone()
}

/// Look for an update now (asked for in the settings).
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<UpdaterState, Msg> {
    tauri::async_runtime::spawn_blocking(move || check_and_keep(&app))
        .await
        .map_err(Msg::text)
}

/// Download and put in place the latest release, then restart into it. Progress goes out as
/// `update-progress` events: [received bytes, total bytes (0 if unknown)].
/// Ok(true): restarting. Ok(false): updated, but the new version could not be started (MMK has to be
/// opened again by hand). Err: nothing changed.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<bool, Msg> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err(Msg::key("err.update.busy"));
    }
    let a = app.clone();
    let done = tauri::async_runtime::spawn_blocking(move || {
        // About once per percent.
        let last = std::sync::atomic::AtomicU64::new(0);
        download(&|got, total| {
            let pct = if total > 0 {
                got * 100 / total
            } else {
                got >> 20
            };
            if pct != last.swap(pct, Ordering::Relaxed) || got == total {
                let _ = a.emit_to("main", "update-progress", (got, total));
            }
        })
    })
    .await
    .map_err(Msg::text)
    .and_then(|r| r);
    let exe = match done {
        Ok(exe) => exe,
        Err(e) => {
            BUSY.store(false, Ordering::Release);
            return Err(e);
        }
    };
    // The new exe is in place now (BUSY stays set: it is not to be replaced again from this process).
    // If it cannot be started, it is the one that starts the next time MMK does.
    if std::process::Command::new(&exe)
        .arg(AFTER_UPDATE)
        .arg(std::process::id().to_string())
        .spawn()
        .is_err()
    {
        return Ok(false);
    }
    // Exit the normal way, so the fight in progress and the window's place are saved.
    app.exit(0);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions() {
        assert_eq!(newer("0.2.0", "0.1.9").unwrap(), Some("0.2.0".into()));
        assert_eq!(newer("0.10.0", "0.9.0").unwrap(), Some("0.10.0".into()));
        assert_eq!(newer("1.0.1", "1.0.0").unwrap(), Some("1.0.1".into()));
        assert_eq!(newer("0.1.0", "0.1.0").unwrap(), None);
        assert_eq!(newer("0.0.9", "0.1.0").unwrap(), None);
    }

    #[test]
    fn only_major_minor_patch_is_a_version() {
        assert_eq!(version("1.21.0"), Some(semver::Version::new(1, 21, 0)));
        // Each of these was read before as a version close to it (an unreadable part as 0, "1.0" as "1.0.0").
        for bad in [
            "v1.2.3",
            " 1.2.3",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.02.3",
            "1.2.3-rc.1",
            "1.2.3+b",
            "",
            "x",
        ] {
            assert_eq!(version(bad), None, "{bad:?}");
        }
        // An offered version that is not one is an error, not "not newer".
        assert!(newer("1.2.x", "1.2.0").is_err());
        assert!(newer("v9.0.0", "1.2.0").is_err());
        assert!(newer("1.3.0", "1.2").is_err());
    }

    #[test]
    fn swap_keeps_the_old_exe() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("MMK.exe");
        fs::write(&exe, b"old").unwrap();
        fs::write(exe.with_extension("exe.old"), b"older").unwrap();
        swap(&exe, b"new").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(exe.with_extension("exe.old")).unwrap(), b"old");
        assert!(!exe.with_extension("exe.new").exists());
    }

    // A throwaway key made with `tauri signer generate`, and `tauri signer sign` of DATA with it: with
    // `--app-version 1.2.3`, and without a version.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDdBODI3QkVCQzc0QzZENUQKUldSZGJVekg2M3VDZW1PZCs0TWllMm1qMUhpMTlaN0Jwb2l1bkVSU1k0NzV5Sk0zSXZaL3NRQXoK";
    const SIG: &[u8] = b"dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSZGJVekg2M3VDZXNyZkZFeHdKd2NBakM4LzBtZ0ZOVkd1cm1VRU93d25RYkRVWFZMWWwvaWRxK09PT1ZIMTNpbEUxR0Voa2M1TDdtVzlBaGxrS0F2T1lITXVyT1cxWFFnPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2NDQwMDE1CWZpbGU6ZGF0YS5iaW4JdmVyc2lvbjoxLjIuMwpCS1hvUDh0UTRJQm10REQ4N1EyZXkwVlJ2dmRBYllGZjZQR2hzTkpLNE1yL0tTdGljNmUybEpIWVZmOUJJQTd6UEVJODRlNytVZW91QkFSWEdRUUVEQT09Cg==\n";
    const SIG_NO_VERSION: &[u8] = b"dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSZGJVekg2M3VDZWxwVVQ5MHZOQmlmM1lXZlZBVGFuT2ZmYXlsbnByYzk4R2tqbFBvdzA4cnh3cUVHWjE1dyt3cVZHUllvUzNpN0E3dTlzdjVQWnpUZ3pOa05zemUyd3dBPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2NDM4MzQ4CWZpbGU6ZGF0YS5iaW4KUXBPVVFlOE85ZFVka0dKNmhHR2xYY0VackVsN0lGRUZQTnZtRllLQWIvaGdyUWpLbmlaNkVNVXlWZmp4bk9HeVIxV0VGdW5iRys3YkhnZVdaUXV6QlE9PQo=\n";
    const DATA: &[u8] = b"mmk update test";

    #[test]
    fn signatures() {
        verify(DATA, SIG, KEY, "1.2.3").unwrap();
        // The version is MAJOR.MINOR.PATCH only.
        assert!(verify(DATA, SIG, KEY, "v1.2.3").is_err());
        assert!(verify(b"mmk update test!", SIG, KEY, "1.2.3").is_err());
        assert!(verify(DATA, b"not a signature", KEY, "1.2.3").is_err());
        assert!(verify(DATA, SIG, "bad key", "1.2.3").is_err());
    }

    #[test]
    fn signatures_name_the_version() {
        // Another version than the one signed for, as an older exe offered as the latest one would be.
        assert!(verify(DATA, SIG, KEY, "1.2.4").is_err());
        assert!(verify(DATA, SIG_NO_VERSION, KEY, "1.2.3").is_err());
        // The version in the trusted comment cannot be changed: the signature covers it.
        let b64 = &base64::engine::general_purpose::STANDARD;
        let text = String::from_utf8(b64.decode(SIG.trim_ascii()).unwrap()).unwrap();
        assert!(text.contains("\tversion:1.2.3\n"));
        let forged = b64.encode(text.replace("version:1.2.3", "version:1.2.4"));
        assert!(verify(DATA, forged.as_bytes(), KEY, "1.2.4").is_err());
    }

    #[test]
    fn signed_versions() {
        assert_eq!(
            signed_version("timestamp:1\tfile:MMK.exe\tversion:0.2.0"),
            Some("0.2.0")
        );
        assert_eq!(signed_version("timestamp:1\tfile:MMK.exe"), None);
    }
}
