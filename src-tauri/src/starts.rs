//! When the app started, kept in `starts.json` in the data folder. A capture is started each time capturing starts,
//! which is not always a new run of the app (the game started again, say); `--rebuild` (rebuild.rs) reads this to
//! tell whether the app started again between two captures.
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE: &str = "starts.json";

/// Left beside [`FILE`] by a start that could not be noted in it (it could not be read, or not written): the next start
/// noted begins the record again from then, so the time of the one missed is not taken as a time with no start.
pub const MISSED: &str = "starts.missed";

/// The app's starts since `since`, unix milliseconds, in the order they were noted. Before `since` nothing is known:
/// the record was begun then (or begun again, when the one before could not be read).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Starts {
    pub since: u64,
    pub at: Vec<u64>,
    /// A start after the last one here was not noted ([`MISSED`] is beside the record; read only).
    #[serde(skip)]
    pub missed: bool,
}

impl Starts {
    /// `kept` with a start at `now` added; a record begun at `now` when there is none, or when a start was `missed`
    /// since (what it holds is kept, but nothing before `now` is known any more).
    pub fn with(kept: Option<Starts>, now: u64, missed: bool) -> Starts {
        let mut s = kept.unwrap_or(Starts {
            since: now,
            at: vec![],
            missed: false,
        });
        if missed {
            s.since = now;
        }
        s.at.push(now);
        s
    }

    /// Whether the app started between `a` and `b` (unix seconds, as packets' times are). An error when the record
    /// does not reach back to `a`: whether it did is not known.
    pub fn between(&self, a: f64, b: f64) -> Result<bool, String> {
        let ms = |s: u64| s as f64 / 1000.0;
        if a < ms(self.since) {
            return Err(format!(
                "{FILE} begins at {} (local time), after {}: whether the app started again then is not known; \
                 captures before it cannot be rebuilt",
                crate::engine::local_stamp(ms(self.since)),
                crate::engine::local_stamp(a)
            ));
        }
        if self.at.iter().any(|&s| a <= ms(s) && ms(s) <= b) {
            return Ok(true);
        }
        match self.at.last() {
            Some(&l) if self.missed && b >= ms(l) => Err(format!(
                "a start after {} (local time) was not noted in {FILE} ({MISSED} is beside it): whether the app \
                 started again then is not known",
                crate::engine::local_stamp(ms(l))
            )),
            _ => Ok(false),
        }
    }
}

/// Note in `dir`'s record that the app started now. A record that is there but cannot be opened is left as it is, and
/// one that does not read is set aside (both told through `found`). A start not noted (that, or the write failing:
/// logged) leaves [`MISSED`], so the record is begun again at the next start noted.
pub fn record(dir: &Path, found: &crate::fs::Found) {
    let path = dir.join(FILE);
    let missed = dir.join(MISSED);
    let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as u64,
        Err(e) => {
            crate::log::error(format_args!(
                "starts: the clock is before 1970 ({e}); not noted"
            ));
            crate::fs::logged("starts", &missed, crate::fs::write_atomic(&missed, b""));
            return;
        }
    };
    let kept = crate::fs::load_json::<Starts>("starts", &path, found);
    let noted = kept.writable() && {
        let was_missed = marked(&missed);
        let r = serde_json::to_vec(&Starts::with(kept.read(), now, was_missed))
            .map_err(std::io::Error::other)
            .and_then(|b| crate::fs::write_atomic(&path, &b));
        crate::fs::logged("starts", &path, r).is_some() && {
            if was_missed {
                crate::fs::remove("starts", &missed, false);
            }
            true
        }
    };
    if !noted {
        crate::fs::logged("starts", &missed, crate::fs::write_atomic(&missed, b""));
    }
}

/// Whether the mark of a start missed ([`MISSED`]) is at `path`. One that is there but cannot be read is taken as
/// there (and logged): a start missed is never taken for none.
fn marked(path: &Path) -> bool {
    match crate::fs::read_file(path) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            crate::log::warn(format_args!(
                "starts: {}: {e}; taken as a start missed",
                path.display()
            ));
            true
        }
    }
}

/// The record in `path`, only read: `--rebuild` leaves the app's data folder as it is.
pub fn read(path: &Path) -> Result<Starts, String> {
    let bytes = crate::fs::read_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut s: Starts =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    s.missed = marked(&path.with_file_name(MISSED));
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_is_added_and_a_record_begun_when_there_is_none() {
        let s = Starts::with(None, 5_000, false);
        assert_eq!(
            s,
            Starts {
                since: 5_000,
                at: vec![5_000],
                missed: false,
            }
        );
        assert_eq!(
            Starts::with(Some(s), 9_000, false),
            Starts {
                since: 5_000,
                at: vec![5_000, 9_000],
                missed: false,
            }
        );
    }

    #[test]
    fn a_start_missed_since_begins_the_record_again() {
        let s = Starts {
            since: 5_000,
            at: vec![5_000],
            missed: false,
        };
        assert_eq!(
            Starts::with(Some(s), 9_000, true),
            Starts {
                since: 9_000,
                at: vec![5_000, 9_000],
                missed: false,
            }
        );
    }

    fn kept(dir: &Path) -> Starts {
        read(&dir.join(FILE)).unwrap()
    }

    /// Each start adds to what is kept, in `starts.json` in the folder.
    #[test]
    fn each_start_is_added_to_the_record_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let found = crate::fs::Found::default();
        record(dir.path(), &found);
        let first = kept(dir.path());
        assert_eq!(first.at, [first.since]);
        record(dir.path(), &found);
        let second = kept(dir.path());
        assert_eq!(second.since, first.since);
        assert_eq!(second.at.len(), 2);
        assert_eq!(second.at[0], first.at[0]);
        assert!(second.at[1] >= second.at[0]);
        assert!(!dir.path().join(MISSED).exists());
        assert!(found.told().is_empty());
    }

    /// A record that does not read is set aside (and told), and one is begun again.
    #[test]
    fn a_record_that_does_not_read_is_set_aside_and_begun_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"{damaged").unwrap();
        let found = crate::fs::Found::default();
        record(dir.path(), &found);
        assert_eq!(
            std::fs::read(dir.path().join("starts.json.bad")).unwrap(),
            b"{damaged"
        );
        let s = kept(dir.path());
        assert_eq!(s.at, [s.since]);
        assert_eq!(found.told().len(), 1);
    }

    /// A record that cannot be opened (here: it did not read and could not be set aside) is not written over, and is
    /// told; the start missed begins the record again at the next start noted, so the time before is not known.
    #[test]
    fn a_start_not_noted_begins_the_record_again_at_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"{damaged").unwrap();
        crate::fs::take_every_aside_name(&path);
        let found = crate::fs::Found::default();
        record(dir.path(), &found);
        assert_eq!(std::fs::read(&path).unwrap(), b"{damaged");
        assert_eq!(found.told().len(), 1);
        assert!(dir.path().join(MISSED).exists());
        // Readable again, as it was before: the next start begins it again.
        std::fs::write(&path, br#"{"since":1000,"at":[1000]}"#).unwrap();
        record(dir.path(), &found);
        let s = kept(dir.path());
        assert_eq!(s.at.len(), 2);
        assert_eq!(s.since, s.at[1]);
        assert!(s.between(1.0, 2.0).is_err());
        assert!(!dir.path().join(MISSED).exists());
    }

    /// A record read but not written over leaves the mark too: on Windows, while another program has it open without
    /// letting it be replaced (as a virus scanner may).
    #[cfg(windows)]
    #[test]
    fn a_record_not_written_leaves_the_mark() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let found = crate::fs::Found::default();
        record(dir.path(), &found);
        let before = std::fs::read(dir.path().join(FILE)).unwrap();
        // FILE_SHARE_READ only: others may read it, not replace it.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(dir.path().join(FILE))
            .unwrap();
        record(dir.path(), &found);
        drop(held);
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), before);
        assert!(dir.path().join(MISSED).exists());
        record(dir.path(), &found);
        let s = kept(dir.path());
        assert_eq!((s.at.len(), s.since), (2, s.at[1]));
    }

    /// With a start missed after the last one kept, a time after that one is not known; one before still is.
    #[test]
    fn after_a_start_missed_the_time_after_the_last_kept_is_not_known() {
        let s = Starts {
            since: 10_000,
            at: vec![10_000, 20_500],
            missed: true,
        };
        assert_eq!(s.between(20.0, 21.0), Ok(true));
        assert_eq!(s.between(10.1, 20.4), Ok(false));
        let e = s.between(20.6, 30.0).unwrap_err();
        assert!(e.contains(MISSED), "{e}");
        let last = crate::engine::local_stamp(20.5);
        assert!(
            e.contains(&format!("a start after {last} (local time)")),
            "{e}"
        );
        // As read: the mark beside the record.
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), &crate::fs::Found::default());
        assert!(!kept(dir.path()).missed);
        std::fs::write(dir.path().join(MISSED), b"").unwrap();
        assert!(kept(dir.path()).missed);
    }

    /// A mark that is there but cannot be read (here a folder in its place) is taken as there, and logged.
    #[test]
    fn a_mark_that_cannot_be_read_is_taken_as_there() {
        let dir = tempfile::tempdir().unwrap();
        let found = crate::fs::Found::default();
        record(dir.path(), &found);
        std::fs::create_dir(dir.path().join(MISSED)).unwrap();
        crate::log::take_logged();
        assert!(kept(dir.path()).missed);
        record(dir.path(), &found);
        let s = kept(dir.path());
        assert_eq!((s.at.len(), s.since), (2, s.at[1]));
        let logged = crate::log::take_logged();
        assert!(
            logged
                .iter()
                .any(|l| l.starts_with("WARN") && l.contains("taken as a start missed")),
            "{logged:?}"
        );
    }

    #[test]
    fn a_start_between_two_times_is_told_and_one_before_the_record_is_an_error() {
        let s = Starts {
            since: 10_000,
            at: vec![10_000, 20_500],
            missed: false,
        };
        assert_eq!(s.between(20.0, 21.0), Ok(true));
        assert_eq!(s.between(20.5, 20.5), Ok(true));
        assert_eq!(s.between(10.0, 20.4), Ok(true));
        assert_eq!(s.between(10.1, 20.4), Ok(false));
        assert_eq!(s.between(20.6, 99.0), Ok(false));
        let e = s.between(9.9, 30.0).unwrap_err();
        assert!(e.contains(FILE), "{e}");
        let (since, a) = (
            crate::engine::local_stamp(10.0),
            crate::engine::local_stamp(9.9),
        );
        assert!(
            e.contains(&format!("begins at {since} (local time), after {a}:")),
            "{e}"
        );
    }

    #[test]
    fn the_record_is_kept_as_this_json() {
        let s = Starts {
            since: 1,
            at: vec![1, 2],
            missed: false,
        };
        let json = r#"{"since":1,"at":[1,2]}"#;
        assert_eq!(serde_json::to_string(&s).unwrap(), json);
        assert_eq!(serde_json::from_str::<Starts>(json).unwrap(), s);
        assert!(serde_json::from_str::<Starts>(r#"{"at":[1]}"#).is_err());
    }
}
