//! When the app started, kept in `starts.json` in the data folder. A capture is started each time capturing starts,
//! which is not always a new run of the app (the game started again, say); `--rebuild` (rebuild.rs) reads this to
//! tell whether the app started again between two captures.
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE: &str = "starts.json";

/// The app's starts since `since`, unix milliseconds, in the order they were noted. Before `since` nothing is known:
/// the record was begun then (or begun again, when the one before could not be read).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Starts {
    pub since: u64,
    pub at: Vec<u64>,
}

impl Starts {
    /// `kept` with a start at `now` added; a record begun at `now` when there is none.
    pub fn with(kept: Option<Starts>, now: u64) -> Starts {
        let mut s = kept.unwrap_or(Starts {
            since: now,
            at: vec![],
        });
        s.at.push(now);
        s
    }

    /// Whether the app started between `a` and `b` (unix seconds, as packets' times are). An error when the record
    /// does not reach back to `a`: whether it did is not known.
    pub fn between(&self, a: f64, b: f64) -> Result<bool, String> {
        let ms = |s: u64| s as f64 / 1000.0;
        if a < ms(self.since) {
            return Err(format!(
                "{FILE} begins at {} (unix seconds), after {a}: whether the app started again then is not known",
                ms(self.since)
            ));
        }
        Ok(self.at.iter().any(|&s| a <= ms(s) && ms(s) <= b))
    }
}

/// Note in `dir`'s record that the app started now. A failure is logged; a record that is there but cannot be opened
/// is left as it is, and one that does not read is set aside (both told through `found`).
pub fn record(dir: &Path, found: &crate::fs::Found) {
    let path = dir.join(FILE);
    let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as u64,
        Err(e) => {
            crate::log::error(format_args!(
                "starts: the clock is before 1970 ({e}); not noted"
            ));
            return;
        }
    };
    let kept = crate::fs::load_json::<Starts>("starts", &path, found);
    if !kept.writable() {
        return;
    }
    let r = serde_json::to_vec(&Starts::with(kept.read(), now))
        .map_err(std::io::Error::other)
        .and_then(|b| crate::fs::write_atomic(&path, &b));
    crate::fs::logged("starts", &path, r);
}

/// The record in `path`, only read: `--rebuild` leaves the app's data folder as it is.
pub fn read(path: &Path) -> Result<Starts, String> {
    let bytes = crate::fs::read_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_is_added_and_a_record_begun_when_there_is_none() {
        let s = Starts::with(None, 5_000);
        assert_eq!(
            s,
            Starts {
                since: 5_000,
                at: vec![5_000]
            }
        );
        assert_eq!(
            Starts::with(Some(s), 9_000),
            Starts {
                since: 5_000,
                at: vec![5_000, 9_000]
            }
        );
    }

    #[test]
    fn a_start_between_two_times_is_told_and_one_before_the_record_is_an_error() {
        let s = Starts {
            since: 10_000,
            at: vec![10_000, 20_500],
        };
        assert_eq!(s.between(20.0, 21.0), Ok(true));
        assert_eq!(s.between(20.5, 20.5), Ok(true));
        assert_eq!(s.between(10.0, 20.4), Ok(true));
        assert_eq!(s.between(10.1, 20.4), Ok(false));
        assert_eq!(s.between(20.6, 99.0), Ok(false));
        assert!(s.between(9.9, 30.0).unwrap_err().contains(FILE));
    }

    #[test]
    fn the_record_is_kept_as_this_json() {
        let s = Starts {
            since: 1,
            at: vec![1, 2],
        };
        let json = r#"{"since":1,"at":[1,2]}"#;
        assert_eq!(serde_json::to_string(&s).unwrap(), json);
        assert_eq!(serde_json::from_str::<Starts>(json).unwrap(), s);
        assert!(serde_json::from_str::<Starts>(r#"{"at":[1]}"#).is_err());
    }
}
