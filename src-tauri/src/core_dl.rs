//! Where the core (`mmk_core.dll`) comes from. The app's GitHub releases carry it: release `core-vX.Y.Z` holds
//! `mmk_core.dll` and its signature `mmk_core.dll.sig` (Tauri / minisign format, made with the version, as
//! update.rs checks MMK.exe), and release `core-latest` holds `core-v<major>.json` = {"version": "X.Y.Z"}, the
//! newest core of each contract major version (the core's own release workflow makes them).
//!
//! At start, the newest core kept in `<data>/core/` (`mmk_core-X.Y.Z.dll` and its `.sig`, checked again) is
//! loaded; then the app looks for a newer one of its own major version, downloads and checks it, and keeps it for
//! the next start. With none kept, the one downloaded is loaded at once. Offline with none kept: no capturing, the
//! saved fights still open.
//!
//! In place of a download (a build of one's own): `MMK_CORE_DLL` names a core to load; a build without the
//! signing key (`MMK_UPDATER_PUBKEY`) also loads an `mmk_core.dll` beside its exe, unchecked, as it would its own
//! code.
use crate::mmk_core::{self, Core};
use crate::msg::Msg;
use crate::update;
use mmk_proto::CONTRACT_MAJOR;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DLL: &str = "mmk_core.dll";
/// How often to look for a newer core while the app runs.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

pub(crate) fn repo() -> &'static str {
    option_env!("MMK_REPO")
        .filter(|r| !r.is_empty())
        .unwrap_or("miaulightouch/mmk-app")
}

fn pubkey() -> Option<&'static str> {
    option_env!("MMK_UPDATER_PUBKEY").filter(|k| !k.is_empty())
}

pub(crate) fn base() -> String {
    std::env::var("MMK_CORE_BASE")
        .unwrap_or_else(|_| format!("https://github.com/{}/releases/download", repo()))
}

/// "X.Y.Z" of a kept core's file name.
fn kept_version(name: &str) -> Option<String> {
    let v = name.strip_prefix("mmk_core-")?.strip_suffix(".dll")?;
    update::version(v).map(|_| v.to_string())
}

fn major(v: &str) -> Option<u64> {
    update::version(v).map(|v| v.major)
}

/// Cores kept in `dir` of this contract's major version, newest first.
fn kept(dir: &Path) -> Vec<(String, PathBuf)> {
    let Some(rd) = crate::fs::read_dir("core", &dir) else {
        return vec![];
    };
    let mut v: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter_map(|e| Some((kept_version(&e.file_name().to_string_lossy())?, e.path())))
        .filter(|(v, _)| major(v) == Some(CONTRACT_MAJOR.into()))
        .collect();
    // Every name was read as a version above.
    v.sort_by_key(|(v, _)| std::cmp::Reverse(update::version(v)));
    v
}

/// Remove kept cores but the newest (one still loaded by an earlier run stays until it is not).
fn prune(dir: &Path) {
    let Some(rd) = crate::fs::read_dir("core", &dir) else {
        return;
    };
    let newest = kept(dir).into_iter().next().map(|(v, _)| v);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let v = kept_version(name.trim_end_matches(".sig"));
        if v.is_some() && v != newest {
            crate::fs::remove("core", &e.path(), false);
        }
    }
}

/// The core to load at start: named by `MMK_CORE_DLL`, beside the exe (builds without the signing key), or the
/// newest kept one whose signature holds.
pub(crate) fn local(dir: &Path) -> Result<Option<Core>, Msg> {
    if let Some(p) = std::env::var_os("MMK_CORE_DLL") {
        // SAFETY: named by whoever runs the app.
        return unsafe { Core::load(Path::new(&p)) }
            .map(Some)
            .map_err(Msg::from);
    }
    let Some(key) = pubkey() else {
        let beside = std::env::current_exe()
            .map_err(Msg::text)?
            .with_file_name(DLL);
        // SAFETY: a build of one's own; the core beside it is as trusted as the exe.
        return if beside.is_file() {
            unsafe { Core::load(&beside) }.map(Some).map_err(Msg::from)
        } else {
            Ok(None)
        };
    };
    prune(dir);
    for (v, path) in kept(dir) {
        let ok = crate::fs::read_file(&path)
            .and_then(|d| crate::fs::read_file(path.with_extension("dll.sig")).map(|s| (d, s)))
            .map_err(Msg::text)
            .and_then(|(d, s)| update::verify(&d, &s, key, &v));
        match ok {
            // SAFETY: signed by the app's release key, for this version.
            Ok(()) => return unsafe { Core::load(&path) }.map(Some).map_err(Msg::from),
            Err(e) => crate::log::warn(format_args!("core: {}: {e}", path.display())),
        }
    }
    Ok(None)
}

/// The newest core of this major version on offer, if newer than `have`.
fn newer_offered(have: Option<&str>) -> Result<Option<String>, Msg> {
    let body = update::get(
        &format!("{}/core-latest/core-v{CONTRACT_MAJOR}.json", base()),
        &|_, _| {},
    )?;
    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| Msg::key("err.core.manifestInvalid"))?;
    let latest = v
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or(Msg::key("err.core.manifestInvalid"))?
        .to_string();
    let l = update::version(&latest).ok_or(Msg::key("err.core.manifestInvalid"))?;
    if l.major != u64::from(CONTRACT_MAJOR) {
        return Ok(None);
    }
    let Some(h) = have else {
        return Ok(Some(latest));
    };
    // The loaded core's own word, or a kept file's name (read as a version already).
    let h = update::version(h).ok_or_else(|| {
        Msg::text(format!(
            "core: the core at hand says version {h:?}, not MAJOR.MINOR.PATCH"
        ))
    })?;
    Ok((l > h).then_some(latest))
}

/// Download core `version`, check it, and keep it in `dir`. Returns its path.
fn download(dir: &Path, version: &str, key: &str) -> Result<PathBuf, Msg> {
    let at = format!("{}/core-v{version}", base());
    let sig = update::get(&format!("{at}/{DLL}.sig"), &|_, _| {})?;
    let dll = update::get(&format!("{at}/{DLL}"), &|_, _| {})?;
    update::verify(&dll, &sig, key, version)?;
    std::fs::create_dir_all(dir).map_err(Msg::text)?;
    let path = dir.join(format!("mmk_core-{version}.dll"));
    let tmp = path.with_extension("dll.part");
    std::fs::write(&tmp, &dll).map_err(Msg::text)?;
    std::fs::write(path.with_extension("dll.sig"), &sig).map_err(Msg::text)?;
    std::fs::rename(&tmp, &path).map_err(Msg::text)?;
    Ok(path)
}

/// Look for a newer core once; load it when there was none. Returns whether a core was loaded now.
fn check(dir: &Path) -> Result<bool, Msg> {
    let Some(key) = pubkey() else {
        return Ok(false);
    };
    let have = mmk_core::get().map(|d| d.info.core_version.clone());
    let have = have.or_else(|| kept(dir).into_iter().next().map(|(v, _)| v));
    let Some(v) = newer_offered(have.as_deref())? else {
        return Ok(false);
    };
    let path = download(dir, &v, key)?;
    crate::log::info(format_args!("core: downloaded {v}"));
    if mmk_core::get().is_some() {
        return Ok(false);
    }
    // SAFETY: just checked against the release key.
    let d = unsafe { Core::load(&path) }?;
    Ok(mmk_core::set(d))
}

/// At start: load the core at hand, then keep looking for a newer one; `loaded` is called when a core is
/// loaded (at once, or after its first download).
pub fn start(dir: PathBuf, loaded: impl Fn() + Send + 'static) {
    match local(&dir) {
        Ok(Some(d)) => {
            crate::log::info(format_args!(
                "core: {} from {}",
                d.info.core_version,
                d.path.display()
            ));
            mmk_core::set(d);
            loaded();
        }
        Ok(None) => crate::log::info(format_args!("core: none at hand")),
        Err(e) => crate::log::warn(format_args!("core: {e}")),
    }
    if std::env::var_os("MMK_CORE_DLL").is_some() {
        return;
    }
    std::thread::spawn(move || {
        loop {
            match check(&dir) {
                Ok(true) => loaded(),
                Ok(false) => {}
                Err(e) => crate::log::warn(format_args!("core: {e}")),
            }
            // Until there is one, try again sooner.
            std::thread::sleep(if mmk_core::get().is_some() {
                CHECK_EVERY
            } else {
                Duration::from_secs(60)
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_versions() {
        assert_eq!(kept_version("mmk_core-1.4.0.dll").as_deref(), Some("1.4.0"));
        assert_eq!(kept_version("mmk_core-1.4.dll"), None);
        assert_eq!(kept_version("mmk_core-1.4.0.dll.sig"), None);
        assert_eq!(kept_version("mmk_core-1.4.0.dll.part"), None);
        assert_eq!(kept_version("mmk_core-v1.4.0.dll"), None);
        assert_eq!(kept_version("mmk_core-1.04.0.dll"), None);
        assert_eq!(major("1.4.0"), Some(1));
    }

    #[test]
    fn only_the_newest_of_this_major_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let m = CONTRACT_MAJOR;
        for f in [
            format!("mmk_core-{m}.2.0.dll"),
            format!("mmk_core-{m}.10.0.dll"),
            format!("mmk_core-{m}.10.0.dll.sig"),
            format!("mmk_core-{m}.2.0.dll.sig"),
            format!("mmk_core-{}.0.0.dll", m + 1),
            "notes.txt".into(),
        ] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        assert_eq!(
            kept(d).into_iter().map(|(v, _)| v).collect::<Vec<_>>(),
            [format!("{m}.10.0"), format!("{m}.2.0")]
        );
        prune(d);
        let mut left: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                format!("mmk_core-{m}.10.0.dll"),
                format!("mmk_core-{m}.10.0.dll.sig"),
                "notes.txt".into()
            ]
        );
    }
}
