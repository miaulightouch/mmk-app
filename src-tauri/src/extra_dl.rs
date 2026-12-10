//! The built-in extension, `mmk-extra`: installed once, and kept up to date like the core (core_dl.rs). It runs
//! like any other extension: it runs when the settings' switch for extensions is on, and has its own switch in the list.
//!
//! The app's GitHub releases carry it: release `extra-vX.Y.Z` holds `mmk-extra-X.Y.Z.zip` and its signature
//! `mmk-extra-X.Y.Z.zip.sig` (Tauri / minisign format, made with the version, as for the core), and release
//! `extra-latest` holds `extra-latest.json` = {"version": "X.Y.Z"}. The zip's manifest must name the id
//! `mmk-extra`, that version and this app's contract major version.
//!
//! Every 6 hours (and at start) the app looks at `extensions/mmk-extra.zip` in the data folder:
//! - Missing, and never installed here (no `extra-installed` marker in the data folder): the newest is downloaded,
//!   checked and put there, and the settings' switch for extensions is turned on (once; the user may turn it off).
//!   This happens once: an extension the user removed does not come back.
//! - Present (turned off or not): replaced by a newer one, once downloaded and checked. A turned-off extension is
//!   still updated. Extensions load at start only, so the new one is used from the next start.
//! - Present but not a readable `mmk-extra` zip (a folder, or a zip of the user's own): left alone.
//!
//! It is signed with a key of its own, apart from the app's and core's: `MMK_EXTRA_PUBKEY` (build setting, the
//! public key as `tauri signer` prints it). Without it (builds of one's own) nothing is downloaded.
use crate::msg::Msg;
use crate::{core_dl, update};
use mmk_proto::CONTRACT_MAJOR;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The extension's id, and its zip's name in the extensions folder.
pub(crate) const ID: &str = "mmk-extra";
/// Its zip in the extensions folder.
pub(crate) const ZIP: &str = "mmk-extra.zip";
/// Kept in the data folder once `extra` was installed (or found there): from then on it is not installed again.
const MARKER: &str = "extra-installed";
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

fn pubkey() -> Option<&'static str> {
    option_env!("MMK_EXTRA_PUBKEY").filter(|k| !k.is_empty())
}

/// Note that `extra` is not to be installed again (called when it is installed, found, or removed).
pub(crate) fn mark(data_dir: &Path) {
    let path = data_dir.join(MARKER);
    crate::fs::logged("extra", &path, std::fs::write(&path, b""));
}

/// The version of the `extra` zip at `path`: none if it is not there, or not an `extra` extension.
fn installed(path: &Path) -> Option<String> {
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            crate::log::warn(format_args!("extra: {}: {e}", path.display()));
            return None;
        }
    };
    let m = mmk_ext::host::zip_manifest(f)
        .map_err(|e| crate::log::warn(format_args!("extra: {}: {e}", path.display())))
        .ok()?;
    (m.id == ID).then_some(m.version)
}

/// What to do about the offered version `latest`, given what is installed (`have`), whether the zip is there at all,
/// and whether `extra` was installed here before.
fn wanted(
    have: Option<&semver::Version>,
    zip_exists: bool,
    marked: bool,
    latest: &semver::Version,
) -> bool {
    match have {
        Some(h) => latest > h,
        None => !zip_exists && !marked,
    }
}

/// The newest on offer for this contract major version.
fn offered() -> Result<String, Msg> {
    let body = update::get(
        &format!("{}/extra-latest/extra-latest.json", core_dl::base()),
        &|_, _| {},
    )?;
    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| Msg::key("err.extra.manifestInvalid"))?;
    Ok(v.get("version")
        .and_then(|v| v.as_str())
        .ok_or(Msg::key("err.extra.manifestInvalid"))?
        .to_string())
}

/// Download version `version`, check its signature and manifest (its id, version and contract), and put it at `to`.
fn download(to: &Path, version: &str, key: &str) -> Result<(), Msg> {
    let at = format!("{}/extra-v{version}", core_dl::base());
    let file = format!("mmk-extra-{version}.zip");
    let sig = update::get(&format!("{at}/{file}.sig"), &|_, _| {})?;
    let zip = update::get(&format!("{at}/{file}"), &|_, _| {})?;
    update::verify(&zip, &sig, key, version)?;
    let m = mmk_ext::host::zip_manifest(std::io::Cursor::new(&zip))?;
    if m.id != ID
        // Both are written MAJOR.MINOR.PATCH (`version` was read as one), so the same version is the same text.
        || m.version != version
        || m.contract != CONTRACT_MAJOR
    {
        return Err(Msg::text(format!(
            "extra {version}: manifest says {} {} (contract {})",
            m.id, m.version, m.contract
        )));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(Msg::text)?;
    }
    let tmp = to.with_extension("zip.part");
    std::fs::write(&tmp, &zip).map_err(Msg::text)?;
    std::fs::rename(&tmp, to).map_err(Msg::text)
}

/// One look. Returns the version put in place, if any, and whether it is the first install.
fn check(data_dir: &Path, key: &str) -> Result<Option<(String, bool)>, Msg> {
    let zip = data_dir.join("extensions").join(ZIP);
    let have = installed(&zip);
    let marked = data_dir.join(MARKER).exists();
    if have.is_some() && !marked {
        mark(data_dir);
    }
    // Nothing to do without asking the network: removed by the user, or not ours.
    if have.is_none() && (marked || zip.exists()) {
        return Ok(None);
    }
    let latest = offered()?;
    let l = update::version(&latest).ok_or(Msg::key("err.extra.manifestInvalid"))?;
    // An installed `extra` whose manifest's version is not one: not updated (and said each time) rather than taken
    // for some version.
    let h = match &have {
        Some(h) => Some(update::version(h).ok_or_else(|| {
            Msg::text(format!(
                "{}: version {h:?} is not MAJOR.MINOR.PATCH",
                zip.display()
            ))
        })?),
        None => None,
    };
    if !wanted(h.as_ref(), zip.exists(), marked, &l) {
        return Ok(None);
    }
    download(&zip, &latest, key)?;
    mark(data_dir);
    Ok(Some((latest, have.is_none())))
}

/// At start, and then every 6 hours: install or update `extra`.
/// `installed` is called after the first install (not after updates): the app turns the extensions on then.
pub fn start(data_dir: PathBuf, installed: impl Fn() + Send + 'static) {
    let Some(key) = pubkey() else { return };
    if std::env::var_os("MMK_CORE_DLL").is_some() {
        return;
    }
    std::thread::spawn(move || {
        loop {
            match check(&data_dir, key) {
                Ok(Some((v, first))) => {
                    crate::log::info(format_args!(
                        "extra: {v} in place, used from the next start"
                    ));
                    if first {
                        installed();
                    }
                }
                Ok(None) => {}
                Err(e) => crate::log::warn(format_args!("extra: {e}")),
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_once_updated_while_it_is_there() {
        // Never installed: install. Removed after: no. A newer one on offer replaces it, a same or older one not.
        let v = |s: &str| update::version(s).unwrap();
        assert!(wanted(None, false, false, &v("1.0.0")));
        assert!(!wanted(None, false, true, &v("1.0.0")));
        assert!(!wanted(None, true, false, &v("1.0.0")));
        assert!(wanted(Some(&v("1.0.0")), true, true, &v("1.0.1")));
        assert!(wanted(Some(&v("1.9.0")), true, true, &v("1.10.0")));
        assert!(!wanted(Some(&v("1.0.1")), true, true, &v("1.0.1")));
        assert!(!wanted(Some(&v("2.0.0")), true, true, &v("1.9.9")));
    }

    #[test]
    fn only_an_extra_zip_counts_as_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let ext = tmp.path().join("ext");
        std::fs::create_dir_all(&ext).unwrap();
        let make = |id: &str, version: &str| {
            let dir = tmp.path().join(format!("{id}-src"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("manifest.json"),
                format!(
                    r#"{{"id":"{id}","name":"n","version":"{version}","contract":{CONTRACT_MAJOR},"ui":{{"entry":"i.js","pages":[{{"id":"p","title":"t"}}]}},"locales":{{"en":{{"n":"x","t":"T"}}}}}}"#
                ),
            )
            .unwrap();
            let zip = tmp.path().join(format!("{id}.zip"));
            mmk_ext::host::pack(&dir, &zip).unwrap();
            zip
        };
        assert_eq!(
            installed(&make("mmk-extra", "1.2.3")).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(installed(&make("other", "1.0.0")), None);
        assert_eq!(installed(&tmp.path().join("missing.zip")), None);
    }

    #[test]
    fn the_marker_is_kept_in_the_data_folder() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!tmp.path().join(MARKER).exists());
        mark(tmp.path());
        assert!(tmp.path().join(MARKER).exists());
    }
}
