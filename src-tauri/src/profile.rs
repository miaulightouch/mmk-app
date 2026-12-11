//! Each game account's own data, apart: `<data>/profiles/<region>-<account>/`, the account being our character's
//! key without its low 16 bits (the contract's `SelfIdentity`: the characters of one account differ only there),
//! written in lowercase hex. A profile holds
//!
//! - `fights/` (saved fights), `world.pb` (who is who, for the next run), `progress.json` (missions, records, what
//!   the characters hold and bought), `guild-chat/`, `barter.json` (the barter shops followed) and `meta.json`
//!   (its service, realm and the characters seen).
//!
//! Until the core says whose game it is, what is made goes to `<region>-pending/`, and moves into the account's
//! profile once it is known (no earlier profile is taken for it). Still not known when MMK ends, it goes to
//! `<region>-unknown/`. Settings, the log, the core, extensions, recordings and the game data cache
//! (`<cache>/<region>/game`) are shared by all.
//!
//! The account's number is never logged.

use crate::history::History;
use crate::tracker::Tracker;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The folder of the profiles, in the data folder.
pub const DIR: &str = "profiles";
const PENDING: &str = "pending";
const UNKNOWN: &str = "unknown";
const META: &str = "meta.json";

/// The account a character key belongs to.
pub fn account_of(character: u64) -> u64 {
    character >> 16
}

/// A profile's folder name.
pub fn key(region: &str, account: u64) -> String {
    format!("{region}-{account:x}")
}

pub fn fights(dir: &Path) -> PathBuf {
    dir.join("fights")
}
pub fn world(dir: &Path) -> PathBuf {
    dir.join("world.pb")
}
pub fn progress(dir: &Path) -> PathBuf {
    dir.join("progress.json")
}
pub fn barter(dir: &Path) -> PathBuf {
    dir.join("barter.json")
}

/// What a profile says of itself (`meta.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub region: String,
    /// The game server group; 0: not known.
    pub realm: u32,
    /// The characters seen playing, the last first.
    pub characters: Vec<String>,
}

/// `meta.json` of the profile in `dir` ([`crate::fs::load_json`]: one that does not read is set aside, one that cannot
/// be opened is left as it is and not written over).
pub fn read_meta(dir: &Path, found: &crate::fs::Found) -> crate::fs::Kept<Meta> {
    crate::fs::load_json("profile meta", &dir.join(META), found)
}

fn write_meta(dir: &Path, m: &Meta) {
    if let Err(e) = serde_json::to_vec_pretty(m)
        .map_err(std::io::Error::other)
        .and_then(|b| crate::fs::write_atomic(&dir.join(META), &b))
    {
        crate::log::warn(format_args!("profile: meta: {e}"));
    }
}

/// The profiles of `region` under `root` (the account's ones, then unknown; not the one waiting), newest first.
pub fn of_region(root: &Path, region: &str) -> Vec<PathBuf> {
    let Some(rd) = crate::fs::read_dir("profile", root) else {
        return vec![];
    };
    let prefix = format!("{region}-");
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            e.file_name().to_str().is_some_and(|n| {
                n.strip_prefix(&prefix)
                    .is_some_and(|rest| rest != PENDING && !rest.is_empty())
            })
        })
        .map(|e| (touched(&e.path()), e.path()))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().map(|(_, p)| p).collect()
}

/// When a profile was last written to: its world, progress or fights index, whichever is newest.
fn touched(dir: &Path) -> std::time::SystemTime {
    [
        world(dir),
        progress(dir),
        fights(dir).join("index.json"),
        dir.join(META),
    ]
    .iter()
    .filter_map(|p| crate::fs::modified("profile", p))
    .max()
    .unwrap_or(std::time::UNIX_EPOCH)
}

/// Every world kept for `region` (by the account profiles, unknown and the one waiting) with when it was written,
/// newest first: a run taking over a connection the last one knew learns from it whose it is (Resume.self_identity),
/// whatever profile kept it.
pub fn worlds(root: &Path, region: &str) -> Vec<(std::time::SystemTime, PathBuf)> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = of_region(root, region)
        .into_iter()
        .chain(std::iter::once(root.join(format!("{region}-{PENDING}"))))
        .map(|d| world(&d))
        .filter_map(|w| Some((crate::fs::modified("profile", &w)?, w)))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v
}

/// Whether `dir` is an account's profile (not the unknown one, nor the one waiting).
pub fn is_account(dir: &Path) -> bool {
    dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        !n.ends_with(&format!("-{UNKNOWN}")) && !n.ends_with(&format!("-{PENDING}"))
    })
}

/// The largest fight id in a fights folder: of those its index lists and of its fight files' names (`<start>_<id>.…`,
/// history.rs), so ids are not given again when the index is gone or does not read.
fn max_id(fights: &Path) -> u32 {
    let listed = crate::fs::read("profile", &fights.join("index.json"))
        .and_then(|b| {
            serde_json::from_slice::<Vec<serde_json::Value>>(&b)
                .map_err(|e| {
                    crate::log::warn(format_args!(
                        "profile: {}: {e}; ids from the fight files only",
                        fights.display()
                    ))
                })
                .ok()
        })
        .map_or(0, |v| {
            v.iter()
                .filter_map(|s| s.pointer("/summary/id")?.as_u64())
                .max()
                .unwrap_or(0) as u32
        });
    let named = crate::fs::read_dir("profile", fights)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name();
            let stem = n.to_str()?.split('.').next()?;
            stem.rsplit_once('_')?.1.parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0);
    listed.max(named)
}

/// Move what `from` holds into `to` (made if need be), leaving `from` gone. Fights, guild channel lines and missions are joined with what `to` has; a world, the newer;
/// anything else `to` has already stays and the other copy is set aside in `to/leftover-<from's name>/`.
pub fn merge_into(from: &Path, to: &Path, found: &crate::fs::Found) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    let aside = to.join(format!(
        "leftover-{}",
        from.file_name().and_then(|n| n.to_str()).unwrap_or("old")
    ));
    let entries: Vec<PathBuf> = std::fs::read_dir(from)?
        .flatten()
        .map(|e| e.path())
        .collect();
    for src in entries {
        let Some(name) = src.file_name().map(|n| n.to_owned()) else {
            continue;
        };
        let dst = to.join(&name);
        match name.to_str().unwrap_or_default() {
            "fights" => merge_fights(&src, &dst, &aside.join("fights"), found)?,
            "guild-chat" => merge_chat(&src, &dst)?,
            "progress.json" => {
                use crate::progress::{Kept, load, save};
                match (load(&dst, found), load(&src, found)) {
                    // One could not be opened: nothing is joined, and what came is kept aside as it is.
                    (into, from) if !into.writable() || !from.writable() => {
                        move_or_aside(&src, &aside.join(&name), &aside.join(&name))?
                    }
                    (into, Kept::SetAside(bad)) => {
                        save(&dst, &into.or_default());
                        let n = bad.file_name().map(|n| n.to_owned()).unwrap_or_default();
                        move_or_aside(&bad, &to.join(&n), &aside.join(&n))?;
                    }
                    (into, from) => {
                        let joined = crate::progress::join(into.or_default(), from.or_default());
                        match crate::progress::try_save(&dst, &joined) {
                            Ok(()) => std::fs::remove_file(&src)?,
                            // Not written (logged): what came is kept aside as it is, and the rest still moves.
                            Err(_) => move_or_aside(&src, &aside.join(&name), &aside.join(&name))?,
                        }
                    }
                }
            }
            "world.pb" => {
                // Both are there (src is listed, dst checked): one whose time cannot be read stops the move
                // rather than deciding which world is kept.
                let written = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified());
                if !dst.exists() || written(&src)? > written(&dst)? {
                    std::fs::rename(&src, &dst)?;
                } else {
                    std::fs::remove_file(&src)?;
                }
            }
            META => {
                use crate::fs::Kept;
                let (a, b) = match (read_meta(to, found), read_meta(from, found)) {
                    // One could not be opened: nothing is joined, and what came is kept aside as it is.
                    (a, b) if !a.writable() || !b.writable() => {
                        move_or_aside(&src, &aside.join(&name), &aside.join(&name))?;
                        continue;
                    }
                    // What came did not read: set aside beside it; that copy goes with the rest, nothing is joined.
                    (_, Kept::SetAside(bad)) => {
                        let n = bad.file_name().map(|n| n.to_owned()).unwrap_or_default();
                        move_or_aside(&bad, &to.join(&n), &aside.join(&n))?;
                        continue;
                    }
                    (a, b) => (a, b),
                };
                let (mut a, b) = (a.or_default(), b.or_default());
                if a.region.is_empty() {
                    a.region = b.region;
                }
                if a.realm == 0 {
                    a.realm = b.realm;
                }
                for c in b.characters {
                    if !a.characters.contains(&c) {
                        a.characters.push(c);
                    }
                }
                write_meta(to, &a);
                std::fs::remove_file(&src)?;
            }
            _ => move_or_aside(&src, &dst, &aside.join(&name))?,
        }
    }
    crate::fs::remove("profile", from, true);
    Ok(())
}

/// Move `src` to `dst`, or, when something is there already, to `aside` (`aside.2`, `.3` … when that is taken too):
/// nothing already kept is replaced.
fn move_or_aside(src: &Path, dst: &Path, aside: &Path) -> std::io::Result<()> {
    let to = if dst.exists() {
        crate::fs::unused(aside).ok_or_else(|| {
            std::io::Error::other(format!("{}: too many kept already", aside.display()))
        })?
    } else {
        dst.to_path_buf()
    };
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::rename(src, &to)
}

/// Fights of two folders in one: the files moved, the indexes joined (a fight file is named by its start and id,
/// which are not given twice).
fn merge_fights(
    from: &Path,
    to: &Path,
    aside: &Path,
    found: &crate::fs::Found,
) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    // An index that does not read is set aside (logged); one that cannot be opened is not written over. Either way the
    // fights it lists are still found: a fights folder lists the files its index lacks from their trailers (history.rs).
    let index = |d: &Path| {
        crate::fs::load_json::<Vec<serde_json::Value>>("fights index", &d.join("index.json"), found)
    };
    let (kept, theirs) = (index(to), index(from));
    let to_writable = kept.writable();
    let (mut kept, theirs) = (kept.or_default(), theirs.or_default());
    for e in std::fs::read_dir(from)?.flatten() {
        let name = e.file_name();
        if name == "index.json" {
            continue;
        }
        move_or_aside(&e.path(), &to.join(&name), &aside.join(&name))?;
    }
    let listed: BTreeSet<String> = kept
        .iter()
        .filter_map(|s| s.get("file")?.as_str().map(String::from))
        .collect();
    kept.extend(theirs.into_iter().filter(|s| {
        s.get("file")
            .and_then(|f| f.as_str())
            .is_some_and(|f| !listed.contains(f) && to.join(f).is_file())
    }));
    kept.sort_by(|a, b| {
        let start = |s: &serde_json::Value| {
            s.pointer("/summary/start")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        };
        start(a).total_cmp(&start(b))
    });
    if to_writable {
        crate::fs::write_atomic(
            &to.join("index.json"),
            &serde_json::to_vec(&kept).map_err(std::io::Error::other)?,
        )?;
    }
    // Gone already when it did not read (set aside, and moved with the rest).
    crate::fs::remove("profile", &from.join("index.json"), false);
    crate::fs::remove("profile", from, true);
    Ok(())
}

/// Guild channel lines of two folders in one: each guild's file appended to the other's (a line kept twice is read
/// once, by its number).
fn merge_chat(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.extension().is_some_and(|x| x == "jsonl") && dst.exists() {
            let body = crate::fs::read_file(&src)?;
            std::fs::OpenOptions::new()
                .append(true)
                .open(&dst)?
                .write_all(&body)?;
            std::fs::remove_file(&src)?;
        } else if dst.exists() {
            std::fs::remove_file(&src)?;
        } else {
            std::fs::rename(&src, &dst)?;
        }
    }
    crate::fs::remove("profile", from, true);
    Ok(())
}

/// Whether `dir` holds anything (a missing one does not).
fn has_content(dir: &Path) -> bool {
    crate::fs::read_dir("profile", dir).is_some_and(|mut d| d.next().is_some())
}

/// The account playing, as far as it is known.
#[derive(Clone, Debug, PartialEq)]
struct Current {
    /// None: not known yet (the pending folder).
    account: Option<u64>,
    character: Option<u64>,
    realm: u32,
    dir: PathBuf,
}

/// What the UI shows of the profile in use.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    /// The account playing is known.
    pub known: bool,
    /// The character playing (empty: not known).
    pub name: String,
}

/// The profiles of one service, and the one in use: where fights, the world, progress and guild lines go.
pub struct Store {
    root: PathBuf,
    region: &'static str,
    keep_days: u32,
    current: Current,
    history: Arc<History>,
    /// The account told and not moved to yet: (character, realm).
    want: Option<(u64, u32)>,
    /// The character playing, by name.
    me: Option<String>,
    /// Where kept files found not to read or open are told.
    found: Arc<crate::fs::Found>,
}

impl Store {
    /// The profiles of `region` in `root`, starting with none known (the pending folder). What a run that ended
    /// without knowing its account left pending goes to the unknown profile first.
    pub fn open(
        root: PathBuf,
        region: &'static str,
        keep_days: u32,
        found: Arc<crate::fs::Found>,
    ) -> Self {
        let pending = root.join(format!("{region}-{PENDING}"));
        if has_content(&pending) {
            let unknown = root.join(format!("{region}-{UNKNOWN}"));
            match merge_into(&pending, &unknown, &found) {
                Ok(()) => crate::log::info(format_args!(
                    "profile: what a run before left of an account not known moved to {region}-{UNKNOWN}"
                )),
                Err(e) => crate::log::warn(format_args!("profile: {e}")),
            }
        }
        let history = History::open(fights(&pending), keep_days, region, &found);
        let current = Current {
            account: None,
            character: None,
            realm: 0,
            dir: pending,
        };
        Self {
            root,
            region,
            keep_days,
            current,
            history,
            want: None,
            me: None,
            found,
        }
    }

    pub fn region(&self) -> &'static str {
        self.region
    }

    /// Where kept files found not to read or open are told.
    pub fn found(&self) -> &Arc<crate::fs::Found> {
        &self.found
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The fights of the profile in use.
    pub fn history(&self) -> Arc<History> {
        self.history.clone()
    }

    /// The profile in use's folder.
    pub fn dir(&self) -> &Path {
        &self.current.dir
    }

    pub fn world(&self) -> PathBuf {
        world(&self.current.dir)
    }

    pub fn progress(&self) -> PathBuf {
        progress(&self.current.dir)
    }

    /// The account playing is known.
    pub fn known(&self) -> bool {
        self.current.account.is_some()
    }

    pub fn info(&self) -> ProfileInfo {
        ProfileInfo {
            known: self.known(),
            name: if self.known() {
                self.me.clone().unwrap_or_default()
            } else {
                String::new()
            },
        }
    }

    /// Fights older than `days` are not kept, in this profile and those it moves to: the history in use, to drop
    /// those it has ([`History::set_keep_days`], which deletes files) once the store is unlocked.
    pub fn set_keep_days(&mut self, days: u32) -> Arc<History> {
        self.keep_days = days;
        self.history.clone()
    }

    /// The first id for fights of this run: after every fight any profile of the service kept, so fights moved from one to another never share one.
    pub fn first_id(&self) -> u32 {
        let mut dirs = of_region(&self.root, self.region);
        dirs.push(self.current.dir.clone());
        dirs.iter()
            .map(|d| max_id(&fights(d)))
            .max()
            .unwrap_or(0)
            .max(self.history.next_id().saturating_sub(1))
            + 1
    }

    /// The core told whose game it is: moved to (see [`Store::settle`]) when it is another account's.
    pub fn identity(&mut self, character: u64, realm: u32) {
        let account = account_of(character);
        if self.current.account == Some(account) {
            self.want = None;
            if self.current.character != Some(character) {
                // Another character of the account: its name comes after.
                self.me = None;
            }
            self.current.character = Some(character);
            if realm != 0 && realm != self.current.realm {
                self.current.realm = realm;
                self.write_meta();
            }
        } else {
            self.want = Some((character, realm));
        }
    }

    /// The character playing is `name`: kept in the profile's list.
    pub fn named(&mut self, name: &str) {
        if self.me.as_deref() == Some(name) {
            return;
        }
        self.me = Some(name.to_string());
        if self.known() && self.want.is_none() {
            self.write_meta();
        }
    }

    fn write_meta(&self) {
        if !self.known() {
            return;
        }
        let kept = read_meta(&self.current.dir, &self.found);
        if !kept.writable() {
            return;
        }
        let mut m = kept.or_default();
        m.region = self.region.into();
        if self.current.realm != 0 {
            m.realm = self.current.realm;
        }
        if let Some(n) = &self.me {
            m.characters.retain(|c| c != n);
            m.characters.insert(0, n.clone());
        }
        write_meta(&self.current.dir, &m);
    }

    /// The history whose saves [`Store::settle`] is about to wait for, when it would move now: the caller waits for
    /// them first with nothing locked (up to 30 s on a slow disk), so the wait in `settle`, under the tracker's and
    /// the store's locks, finds them written.
    pub fn due(&self, tracker: &Tracker) -> Option<Arc<History>> {
        self.would_settle(tracker).then(|| self.history.clone())
    }

    fn would_settle(&self, tracker: &Tracker) -> bool {
        self.want.is_some() && tracker.fights.current.is_empty() && !self.history.recording()
    }

    /// Move to the account told ([`Store::identity`]) once no fight is being recorded (one goes on until the zone
    /// changes, which a new connection does): what the pending folder holds goes with it. True if it moved.
    pub fn settle(&mut self, tracker: &mut Tracker) -> bool {
        if !self.would_settle(tracker) {
            return false;
        }
        let Some((character, realm)) = self.want else {
            return false;
        };
        self.want = None;
        self.history.wait();
        let account = account_of(character);
        let to = self.root.join(key(self.region, account));
        tracker.progress.save(&self.progress());
        if self.current.account.is_none()
            && let Err(e) = merge_into(&self.current.dir, &to, &self.found)
        {
            crate::log::warn(format_args!("profile: {e}"));
        }
        let name_known = self
            .me
            .clone()
            .filter(|_| self.current.character == Some(character));
        self.current = Current {
            account: Some(account),
            character: Some(character),
            realm,
            dir: to,
        };
        self.me = name_known;
        crate::log::info(format_args!(
            "profile: the account playing is known ({} profile)",
            self.region
        ));
        self.reopen(tracker);
        self.write_meta();
        true
    }

    /// The profile in use's fights, missions and guild lines, read again.
    fn reopen(&mut self, tracker: &mut Tracker) {
        self.history = History::open(
            fights(&self.current.dir),
            self.keep_days,
            self.region,
            &self.found,
        );
        tracker
            .progress
            .replace(crate::progress::load(&self.progress(), &self.found));
        tracker.chat = crate::chat::ChatBook::load(&self.current.dir, &self.found);
        let next = tracker.fights.current.id.max(self.first_id());
        tracker.fights.number_from(next);
    }

    /// MMK ends: what is pending still goes to the unknown profile.
    pub fn finish(&mut self) {
        if self.known() || !has_content(&self.current.dir) {
            return;
        }
        self.history.wait();
        let unknown = self.root.join(format!("{}-{UNKNOWN}", self.region));
        if let Err(e) = merge_into(&self.current.dir, &unknown, &self.found) {
            crate::log::warn(format_args!("profile: {e}"));
        }
    }
}

/// What the facts just counted told of whose game it is (`tracker.take_identity`), given to the store.
pub fn told(store: &mut Store, tracker: &mut Tracker) {
    if let Some((character, realm)) = tracker.take_identity() {
        store.identity(character, realm);
    }
}

/// Follow what the facts just counted told of whose game it is (`tracker.take_identity`) and who plays: the
/// profile in use changes when the account does. True if it did (or data was moved in).
pub fn follow(store: &mut Store, tracker: &mut Tracker) -> bool {
    told(store, tracker);
    let moved = store.settle(tracker);
    if let Some(name) = tracker.progress.me().map(String::from) {
        store.named(&name);
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The days kept are the store's, for the profiles it opens later too ([`Store::reopen`]); the history in use
    /// is handed back to drop what is older.
    #[test]
    fn the_days_kept_are_kept_for_the_profiles_opened_later() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Store::open(tmp.path().to_path_buf(), "tw", 30, Default::default());
        let history = s.set_keep_days(7);
        assert!(Arc::ptr_eq(&history, &s.history()));
        assert_eq!(s.keep_days, 7);
    }
    use crate::progress::{CharacterProgress, Progress};

    fn chars(names: &[(&str, f64)]) -> Progress {
        Progress {
            characters: names
                .iter()
                .map(|(n, u)| CharacterProgress {
                    id: format!("id-{n}"),
                    name: n.to_string(),
                    updated: *u,
                    ..Default::default()
                })
                .collect(),
        }
    }

    #[test]
    fn a_profile_is_named_by_service_and_account() {
        assert_eq!(account_of(0x1234_5678_0001), 0x1234_5678);
        assert_eq!(account_of(0x1234_5678_0000), account_of(0x1234_5678_0013));
        assert_eq!(key("tw", account_of(0x1234_5678_0001)), "tw-12345678");
    }

    #[test]
    fn merging_joins_fights_lines_and_missions_and_sets_aside_the_rest() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("tw-pending"), t.path().join("tw-abc"));
        for d in [&a, &b] {
            std::fs::create_dir_all(fights(d)).unwrap();
            std::fs::create_dir_all(d.join("guild-chat")).unwrap();
        }
        let idx = |entries: &[(&str, u32, f64)]| {
            serde_json::to_vec(&entries.iter().map(|(f, id, s)| serde_json::json!({ "file": f, "summary": { "id": id, "start": s } })).collect::<Vec<_>>()).unwrap()
        };
        std::fs::write(fights(&b).join("1_1.mmkr"), b"x").unwrap();
        std::fs::write(fights(&b).join("index.json"), idx(&[("1_1.mmkr", 1, 1.0)])).unwrap();
        std::fs::write(fights(&a).join("5_2.mmkr"), b"y").unwrap();
        std::fs::write(fights(&a).join("index.json"), idx(&[("5_2.mmkr", 2, 5.0)])).unwrap();
        std::fs::write(b.join("guild-chat").join("7.jsonl"), "{\"id\":\"1\"}\n").unwrap();
        std::fs::write(a.join("guild-chat").join("7.jsonl"), "{\"id\":\"2\"}\n").unwrap();
        crate::progress::save(&progress(&b), &chars(&[("甲", 10.0), ("乙", 10.0)]));
        crate::progress::save(&progress(&a), &chars(&[("甲", 20.0)]));
        std::fs::write(barter(&b), b"kept").unwrap();
        std::fs::write(barter(&a), b"other").unwrap();
        merge_into(&a, &b, &crate::fs::Found::default()).unwrap();

        assert!(!a.exists());
        let index: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(fights(&b).join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index
                .iter()
                .map(|s| s["file"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["1_1.mmkr", "5_2.mmkr"]
        );
        assert!(fights(&b).join("5_2.mmkr").is_file());
        assert_eq!(
            std::fs::read_to_string(b.join("guild-chat").join("7.jsonl")).unwrap(),
            "{\"id\":\"1\"}\n{\"id\":\"2\"}\n"
        );
        let p = crate::progress::load(&progress(&b), &crate::fs::Found::default()).or_default();
        assert_eq!(
            p.characters
                .iter()
                .map(|c| (c.name.as_str(), c.updated))
                .collect::<Vec<_>>(),
            [("甲", 20.0), ("乙", 10.0)]
        );
        assert_eq!(std::fs::read(barter(&b)).unwrap(), b"kept");
        assert_eq!(
            std::fs::read(b.join("leftover-tw-pending").join("barter.json")).unwrap(),
            b"other"
        );
    }

    #[test]
    fn a_pending_progress_file_that_does_not_read_is_kept_and_the_rest_still_moves() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("tw-pending"), t.path().join("tw-abc"));
        std::fs::create_dir_all(&a).unwrap();
        // As kept by a build that kept characters by name (no `id`).
        let old = br#"{"characters":[{"name":"x","updated":1}]}"#;
        std::fs::write(progress(&a), old).unwrap();
        std::fs::write(barter(&a), b"b").unwrap();
        crate::progress::save(&progress(&b), &chars(&[("甲", 1.0)]));
        merge_into(&a, &b, &crate::fs::Found::default()).unwrap();

        assert!(!a.exists(), "nothing is left pending");
        assert_eq!(std::fs::read(b.join("progress.json.bad")).unwrap(), old);
        assert_eq!(std::fs::read(barter(&b)).unwrap(), b"b");
        let p = crate::progress::load(&progress(&b), &crate::fs::Found::default()).or_default();
        assert_eq!(p.characters.len(), 1);
    }

    #[test]
    fn a_meta_or_fights_index_that_does_not_read_is_set_aside_not_read_as_empty() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("tw-pending"), t.path().join("tw-abc"));
        for d in [&a, &b] {
            std::fs::create_dir_all(fights(d)).unwrap();
        }
        // Of another shape (a value missing): not read in part.
        std::fs::write(a.join(META), br#"{"region":"tw"}"#).unwrap();
        std::fs::write(
            b.join(META),
            br#"{"region":"tw","realm":3,"characters":["x"]}"#,
        )
        .unwrap();
        std::fs::write(fights(&b).join("1_1.mmkr"), b"x").unwrap();
        std::fs::write(fights(&b).join("index.json"), b"[{").unwrap();
        std::fs::write(fights(&a).join("5_2.mmkr"), b"y").unwrap();
        merge_into(&a, &b, &crate::fs::Found::default()).unwrap();

        assert!(!a.exists());
        assert_eq!(
            read_meta(&b, &crate::fs::Found::default())
                .or_default()
                .characters,
            ["x"]
        );
        assert_eq!(
            std::fs::read(b.join("meta.json.bad")).unwrap(),
            br#"{"region":"tw"}"#
        );
        assert_eq!(
            std::fs::read(fights(&b).join("index.json.bad")).unwrap(),
            b"[{"
        );
        // Ids are not given again: the fight files' names tell them.
        assert_eq!(max_id(&fights(&b)), 2);
    }

    #[test]
    fn merging_again_keeps_every_copy_set_aside() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("tw-pending"), t.path().join("tw-abc"));
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(barter(&b), b"kept").unwrap();
        let old = br#"{"characters":[{"name":"x","updated":1}]}"#;
        for n in [b"1", b"2", b"3"] {
            std::fs::create_dir_all(&a).unwrap();
            std::fs::write(barter(&a), n).unwrap();
            std::fs::write(progress(&a), old).unwrap();
            merge_into(&a, &b, &crate::fs::Found::default()).unwrap();
            assert!(!a.exists());
        }
        let left = b.join("leftover-tw-pending");
        assert_eq!(std::fs::read(barter(&b)).unwrap(), b"kept");
        assert_eq!(std::fs::read(left.join("barter.json")).unwrap(), b"1");
        assert_eq!(std::fs::read(left.join("barter.json.2")).unwrap(), b"2");
        assert_eq!(std::fs::read(left.join("barter.json.3")).unwrap(), b"3");
        // The progress file set aside each time: the first in the profile, the others beside it.
        assert_eq!(std::fs::read(b.join("progress.json.bad")).unwrap(), old);
        assert_eq!(std::fs::read(left.join("progress.json.bad")).unwrap(), old);
        assert_eq!(
            std::fs::read(left.join("progress.json.bad.2")).unwrap(),
            old
        );
    }

    #[test]
    fn progress_of_two_profiles_is_joined_by_character_key_not_name() {
        let mut x = chars(&[("甲", 1.0)]);
        let mut y = chars(&[("甲", 2.0)]);
        x.characters[0].id = "1".into();
        y.characters[0].id = "2".into();
        assert_eq!(crate::progress::join(x, y).characters.len(), 2);
    }

    #[test]
    fn the_newest_world_of_a_service_is_found_among_its_profiles() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            t.path().join("tw-1"),
            t.path().join("tw-2"),
            t.path().join("jp-3"),
        );
        for (d, age) in [(&a, 100), (&b, 10), (&c, 1)] {
            std::fs::create_dir_all(d).unwrap();
            let f = std::fs::File::create(world(d)).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
                .unwrap();
        }
        assert_eq!(
            worlds(t.path(), "tw")
                .into_iter()
                .map(|(_, w)| w)
                .collect::<Vec<_>>(),
            [world(&b), world(&a)]
        );
        assert_eq!(of_region(t.path(), "tw"), [b.clone(), a.clone()]);
    }

    fn tracker() -> Tracker {
        Tracker::new(20.0)
    }

    #[test]
    fn data_waits_pending_until_the_account_is_known_then_goes_to_its_profile() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(DIR);
        let mut s = Store::open(root.clone(), "tw", 30, Default::default());
        let mut tr = tracker();
        assert!(!s.known() && s.dir().ends_with("tw-pending"));
        crate::progress::save(&s.progress(), &chars(&[("甲", 5.0)]));
        tr.progress
            .replace(crate::progress::Kept::Read(chars(&[("甲", 5.0)])));
        s.identity(0xabc_0001, 3);
        assert!(s.settle(&mut tr));
        assert!(s.known());
        assert_eq!(s.dir(), root.join("tw-abc"));
        assert!(!root.join("tw-pending").exists());
        assert_eq!(
            crate::progress::load(
                &progress(&root.join("tw-abc")),
                &crate::fs::Found::default()
            )
            .or_default()
            .characters
            .len(),
            1
        );
        assert_eq!(
            read_meta(s.dir(), &crate::fs::Found::default())
                .or_default()
                .realm,
            3
        );
        // Another character of the same account: no move.
        s.identity(0xabc_0002, 3);
        assert!(!s.settle(&mut tr));
        // Another account: moved to, nothing of the first taken along.
        s.identity(0xdef_0000, 3);
        assert!(s.settle(&mut tr));
        assert_eq!(s.dir(), root.join("tw-def"));
        assert!(root.join("tw-abc").join("progress.json").exists());
    }

    #[test]
    fn a_move_is_due_exactly_when_settle_would_move_and_names_the_history_left_behind() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(DIR);
        let mut s = Store::open(root.clone(), "tw", 30, Default::default());
        let mut tr = tracker();
        // Nothing told: no move, nothing to wait for.
        assert!(s.due(&tr).is_none());
        assert!(!s.settle(&mut tr));
        // Another account told: due, with the saves of the profile being left (what `settle` waits for).
        let left = s.history();
        s.identity(0xabc_0001, 3);
        // Not while a fight goes on: it is recorded where it began.
        let mut fighting = tracker();
        fighting.facts(vec![mmk_proto::v1::Event {
            kind: Some(mmk_proto::v1::event::Kind::Hit(mmk_proto::v1::Hit {
                seq: 1,
                t: 1.0,
                src: 1,
                dst: 9,
                amount: 10,
                ..Default::default()
            })),
        }]);
        assert!(s.due(&fighting).is_none());
        assert!(!s.settle(&mut fighting));
        let due = s.due(&tr).expect("due");
        assert!(Arc::ptr_eq(&due, &left));
        due.wait();
        assert!(s.settle(&mut tr));
        // Moved: nothing more due; the same account told again moves nothing.
        assert!(s.due(&tr).is_none());
        s.identity(0xabc_0002, 3);
        assert!(s.due(&tr).is_none());
        assert!(!s.settle(&mut tr));
    }

    #[test]
    fn moving_to_a_profile_whose_progress_cannot_be_opened_keeps_it_unwritten() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(DIR);
        let mut s = Store::open(root.clone(), "tw", 30, Default::default());
        let mut tr = tracker();
        // A folder in the file's place: there, but it does not open as a file.
        std::fs::create_dir_all(progress(&root.join("tw-abc"))).unwrap();
        s.identity(0xabc_0001, 3);
        assert!(s.settle(&mut tr));
        assert!(!tr.progress.writable());
        tr.progress.save(&s.progress());
        assert!(progress(&root.join("tw-abc")).is_dir());
    }

    #[test]
    fn a_run_that_never_knew_its_account_leaves_its_data_to_the_unknown_profile() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(DIR);
        let mut s = Store::open(root.clone(), "jp", 30, Default::default());
        crate::progress::save(&s.progress(), &chars(&[("乙", 5.0)]));
        s.finish();
        assert!(root.join("jp-unknown").join("progress.json").exists());
        assert!(!root.join("jp-pending").exists());
        // Left pending by a run that did not end normally: moved when the next starts.
        std::fs::create_dir_all(root.join("jp-pending")).unwrap();
        std::fs::write(root.join("jp-pending").join("world.pb"), b"w").unwrap();
        let _ = Store::open(root.clone(), "jp", 30, Default::default());
        assert!(root.join("jp-unknown").join("world.pb").exists());
    }

    #[test]
    fn the_character_playing_is_kept_in_the_profiles_list_once_the_account_is_known() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(DIR);
        let mut s = Store::open(root.clone(), "tw", 30, Default::default());
        let mut tr = tracker();
        // Named before the account is: kept for when it is.
        s.named("甲");
        assert!(!root.join("tw-pending").join(META).exists());
        s.identity(0x222_0000, 3);
        s.settle(&mut tr);
        s.named("甲");
        s.named("乙");
        assert_eq!(
            read_meta(s.dir(), &crate::fs::Found::default())
                .or_default()
                .characters,
            ["乙", "甲"]
        );
        assert!(s.info().known);
        assert_eq!(s.info().name, "乙");
    }
    #[test]
    fn fight_ids_follow_every_profile_of_the_service() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join(DIR);
        std::fs::create_dir_all(fights(&root.join("tw-1"))).unwrap();
        std::fs::write(
            fights(&root.join("tw-1")).join("index.json"),
            b"[{\"file\":\"x\",\"summary\":{\"id\":41}}]",
        )
        .unwrap();
        let s = Store::open(root, "tw", 30, Default::default());
        assert_eq!(s.first_id(), 42);
    }

    /// Every file under `dir` with its bytes, to tell whether a folder was touched.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = vec![];
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else {
                    out.push((
                        p.strip_prefix(dir).unwrap().to_path_buf(),
                        std::fs::read(&p).unwrap(),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    /// Run `f` on a thread; a hang is a failure (the thread is left behind).
    fn within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(std::time::Duration::from_secs(secs))
            .expect("deadlock: did not finish in time")
    }

    /// The first identification of an account with the earlier folder (`<data>/<region>/`) in place, driven the way
    /// the capture thread does it (engine.rs: tracker, then store; the profile changing reported after both are
    /// released) while other threads read the same locks as the page's commands do. It must finish, leave the
    /// earlier folder as it was, and make the profile (what was pending going with it).
    #[test]
    fn the_first_identification_with_the_earlier_folder_in_place_does_not_hang_nor_touch_it() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().to_path_buf();
        let old = data.join("tw");
        std::fs::create_dir_all(fights(&old)).unwrap();
        std::fs::create_dir_all(old.join("guild-chat")).unwrap();
        std::fs::write(
            fights(&old).join("index.json"),
            b"[{\"file\":\"9_1.mmkr\",\"summary\":{\"id\":1,\"start\":9.0}}]",
        )
        .unwrap();
        std::fs::write(fights(&old).join("9_1.mmkr"), b"old fight").unwrap();
        std::fs::write(old.join("guild-chat").join("7.jsonl"), "{\"id\":\"1\"}\n").unwrap();
        std::fs::write(old.join("world.pb"), b"old world").unwrap();
        crate::progress::save(&progress(&old), &chars(&[("舊", 1.0)]));
        std::fs::write(barter(&old), b"old barter").unwrap();
        std::fs::write(data.join("notify.json"), b"{}").unwrap();
        let before = snapshot(&old);

        let root = data.join(DIR);
        // A profile of the account already there (an earlier run knew it).
        let target = root.join("tw-abc");
        std::fs::create_dir_all(fights(&target)).unwrap();
        crate::progress::save(&progress(&target), &chars(&[("乙", 2.0)]));

        let engine = std::sync::Arc::new(crate::engine::Engine::new(
            20.0,
            Store::open(root.clone(), "tw", 30, Default::default()),
        ));
        // What was heard before the account was known sits in the pending folder.
        {
            let s = engine.store().lock();
            crate::progress::save(&s.progress(), &chars(&[("甲", 5.0)]));
            std::fs::write(world(s.dir()), b"pending world").unwrap();
        }
        engine
            .tracker
            .lock()
            .progress
            .replace(crate::progress::Kept::Read(chars(&[("甲", 5.0)])));

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let readers: Vec<_> = (0..3)
            .map(|i| {
                let (engine, stop) = (engine.clone(), stop.clone());
                std::thread::spawn(move || {
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        // As the page's commands: profile, status, fights, progress, character.
                        let _ = engine.store().lock().info();
                        let _ = engine.history().summaries(vec![]);
                        let _ = engine.tracker.lock().progress.progress.clone();
                        if i == 0 {
                            let history = engine.store().lock().set_keep_days(30);
                            history.set_keep_days(30);
                        }
                    }
                })
            })
            .collect();

        let moved = within(20, {
            let engine = engine.clone();
            move || {
                {
                    let mut tracker = engine.tracker.lock();
                    tracker.fights.set_recording(true);
                }
                // The decoder told whose game it is (SelfIdentity), as `Tracker::take_identity` hands it on.
                engine.store().lock().identity(0xabc_0001, 3);
                let moved = {
                    let mut tracker = engine.tracker.lock();
                    follow(&mut engine.store().lock(), &mut tracker)
                };
                // `profile_changed`: the store and the tracker, one at a time.
                let _ = engine.store().lock().info();
                let _ = engine.tracker.lock().progress.progress.clone();
                // Shutdown.
                engine.shutdown();
                moved
            }
        });
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        for r in readers {
            r.join().unwrap();
        }

        assert!(moved, "the profile follows the account");
        assert_eq!(
            snapshot(&old),
            before,
            "the earlier folder is not touched (nor moved from)"
        );
        assert!(
            !root.join("tw-pending").exists(),
            "what was pending went to the profile"
        );
        let p =
            crate::progress::load(&progress(&target), &crate::fs::Found::default()).or_default();
        assert_eq!(
            p.characters
                .iter()
                .map(|c| c.name.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            ["乙", "甲"].into_iter().collect()
        );
        assert_eq!(
            read_meta(&target, &crate::fs::Found::default())
                .or_default()
                .realm,
            3
        );
        assert_eq!(std::fs::read(data.join("notify.json")).unwrap(), b"{}");
    }
}
