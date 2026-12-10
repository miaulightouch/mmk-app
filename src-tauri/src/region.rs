//! The game's services (regions): TW and JP. MMK follows one at a time, and keeps each one's game data apart, and
//! each account's data of it (profile.rs):
//!
//! - `<data>/profiles/<region>-<account>/` (fights, world, progress, guild lines, barter shops followed)
//! - `<cache>/<region>/game` (the game data and icons read from that service's client)
//!
//! Settings, the log, the core, extensions and recordings (`<data>/captures`, unless the settings name a folder)
//! are shared. Which service: the setting (`Config::region`), or
//! with it on auto, the one whose client runs (the client folder says which: [`of_folder`]), else the one
//! followed last.
use std::path::{Path, PathBuf};

/// The services, by their stable short id (the contract's `Region`, in [`to_v1`] / [`of_v1`]).
pub const REGIONS: [&str; 2] = ["tw", "jp"];

/// The contract's value for a service id ([`REGIONS`]; any other: UNSPECIFIED).
pub fn to_v1(id: &str) -> mmk_proto::v1::Region {
    use mmk_proto::v1::Region as R;
    match known(id) {
        Some("tw") => R::Tw,
        Some("jp") => R::Jp,
        _ => R::Unspecified,
    }
}

/// The service id ([`REGIONS`]) of the contract's value; None for UNSPECIFIED.
pub fn of_v1(r: mmk_proto::v1::Region) -> Option<&'static str> {
    use mmk_proto::v1::Region as R;
    match r {
        R::Tw => Some("tw"),
        R::Jp => Some("jp"),
        R::Unspecified => None,
    }
}
/// `Config::region` that follows the client running.
pub const AUTO: &str = "auto";

/// The id as one of [`REGIONS`].
pub fn known(id: &str) -> Option<&'static str> {
    REGIONS.into_iter().find(|r| r.eq_ignore_ascii_case(id))
}

/// The publisher's app id of each service's client, as its download manifest names it.
const APP_IDS: [(&str, &str); 2] = [("tw", "59826"), ("jp", "2943")];

/// The service a client folder (or the one above it) belongs to, by its download manifest's name
/// (`59826-obd-manifest`, `obd-manifest-2943`).
pub fn of_folder(dir: &Path) -> Option<&'static str> {
    for d in [Some(dir), dir.parent()].into_iter().flatten() {
        let Some(rd) = crate::fs::read_dir("region", d) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if let Some((r, _)) = APP_IDS.iter().find(|(_, id)| {
                name == format!("{id}-obd-manifest") || name == format!("obd-manifest-{id}")
            }) {
                return Some(r);
            }
        }
    }
    None
}

/// The services whose client runs now. A client whose folder does not say counts as TW, the first supported.
pub fn running() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = crate::sysstat::image_paths(crate::config::GAME_EXE)
        .iter()
        .map(|exe| exe.parent().and_then(of_folder).unwrap_or("tw"))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The service to follow: the one set, else (auto) the one running (the one followed last when both are, else
/// TW first), else the one followed last, else TW.
pub fn resolve(setting: &str, last: &str, running: &[&'static str]) -> &'static str {
    if let Some(r) = known(setting) {
        return r;
    }
    let last = known(last);
    match running {
        [] => last.unwrap_or("tw"),
        [one] => one,
        many => last.filter(|l| many.contains(l)).unwrap_or(many[0]),
    }
}

/// The folders of the service followed.
#[derive(Clone, Debug)]
pub struct Dirs {
    pub region: &'static str,
    /// The data folder.
    pub data: PathBuf,
    /// `<cache>/<region>`.
    pub cache: PathBuf,
}

impl Dirs {
    pub fn new(region: &'static str, data_dir: &Path, cache_dir: &Path) -> Self {
        Self {
            region,
            data: data_dir.to_path_buf(),
            cache: cache_dir.join(region),
        }
    }
    /// The accounts' profiles (profile.rs).
    pub fn profiles(&self) -> PathBuf {
        self.data.join(crate::profile::DIR)
    }
    /// Recordings, of every service.
    pub fn captures(&self) -> PathBuf {
        self.data.join("captures")
    }
    pub fn game(&self) -> PathBuf {
        self.cache.join("game")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_service_is_its_own_contract_value_both_ways() {
        use mmk_proto::v1::Region as R;
        for (id, r) in [("tw", R::Tw), ("jp", R::Jp)] {
            assert_eq!(to_v1(id), r);
            assert_eq!(to_v1(&id.to_uppercase()), r);
            assert_eq!(of_v1(r), Some(id));
        }
        assert_eq!(to_v1("kr"), R::Unspecified);
        assert_eq!(to_v1(AUTO), R::Unspecified);
        assert_eq!(of_v1(R::Unspecified), None);
    }

    #[test]
    fn the_setting_wins_then_the_client_running_then_the_last() {
        assert_eq!(resolve("jp", "tw", &["tw"]), "jp");
        assert_eq!(resolve("auto", "tw", &["jp"]), "jp");
        assert_eq!(resolve("auto", "jp", &[]), "jp");
        assert_eq!(resolve("auto", "", &[]), "tw");
        assert_eq!(resolve("auto", "jp", &["jp", "tw"]), "jp");
        assert_eq!(resolve("auto", "", &["jp", "tw"]), "jp");
        assert_eq!(resolve("bogus", "kr", &[]), "tw");
    }

    #[test]
    fn a_client_folder_names_its_service() {
        let t = tempfile::tempdir().unwrap();
        let (tw, jp) = (t.path().join("tw"), t.path().join("jp"));
        std::fs::create_dir_all(tw.join("appdata")).unwrap();
        std::fs::create_dir_all(&jp).unwrap();
        std::fs::write(tw.join("appdata").join("59826-obd-manifest"), b"").unwrap();
        std::fs::write(jp.join("obd-manifest-2943"), b"").unwrap();
        assert_eq!(of_folder(&tw.join("appdata")), Some("tw"));
        assert_eq!(of_folder(&jp), Some("jp"));
        assert_eq!(of_folder(t.path()), None);
    }

    #[test]
    fn each_service_keeps_its_own_folders() {
        let d = Dirs::new("jp", Path::new("D"), Path::new("C"));
        assert_eq!(
            (d.profiles(), d.captures(), d.game()),
            (
                Path::new("D/profiles").into(),
                Path::new("D/captures").into(),
                Path::new("C/jp/game").into()
            )
        );
    }
}
