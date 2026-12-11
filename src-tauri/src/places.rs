//! Fixed places the core saw (`PlaceSeen`: an NPC who gives part-time jobs, a moon gate) and the app keeps, one file
//! per service (`places-<region>.json` in the folder the game data is cached in). They are added to the places the
//! core ships with (`GameData.place_spots`), which they never override, so a place nobody listed yet fills itself in
//! once it has been in view. Some walk about (Lassar stands somewhere else from day to day): a kept place is used only
//! once it has been seen at the same spot on more visits than it was ever seen to move, and what was seen on this visit
//! to the zone always comes first.
//! A shipped place seen somewhere else than the core says is counted and logged (a record's layout may have moved
//! with a game update: the shipped table would then give wrong distances without a word).
use crate::fs::{Found, Kept};
use crate::game::PlaceSpot;
use crate::log;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Two sightings this close (metres) are the same place.
const SAME: f32 = 3.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Learned {
    zone: u32,
    x: f32,
    y: f32,
    /// A moon gate (`PlaceSpot.gate`).
    gate: bool,
    /// Visits it was seen at this spot in a row (once per visit to a zone, however often it is told on one: the
    /// core tells it again when its position differs by any amount).
    seen: u32,
    /// Times it was seen to have moved, ever.
    moves: u32,
}

impl Learned {
    /// Seen at this spot on more visits in a row than it ever moved (two at least): one seen once, or one that
    /// walks about and has not stood still long enough since, is not used.
    fn trusted(&self) -> bool {
        self.seen >= 2 + self.moves
    }
}

/// What a places file holds, as [`read`] gives it to [`Places::attach`].
#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct Saved(HashMap<String, Learned>);

/// Read the places kept in `path` ([`crate::fs::load_json`]: one that does not read is set aside as `.bad`, none
/// written over, and the status bar is told through `found`). Reads the disk: call it holding no lock.
pub fn read(path: &Path, found: &Found) -> Kept<Saved> {
    crate::fs::load_json("places", path, found)
}

#[derive(Debug, Default)]
pub struct Places {
    path: Option<PathBuf>,
    learned: HashMap<String, Learned>,
    shipped: HashMap<String, PlaceSpot>,
    /// What was seen on this visit to the zone (not kept: one that walks about stands elsewhere next time).
    here: HashMap<String, PlaceSpot>,
    /// Sightings of shipped places somewhere else than shipped.
    pub drift: u32,
    /// The latest to be written, and whether a writer is at it (one at a time, so an older copy never lands last).
    writing: crate::fs::Pending,
}

impl Places {
    /// Keep in `path` from now on, taking in what was kept there (`kept`, read by [`read`] before: never under a
    /// lock); what was seen before it was attached stays. `shipped`: what the core ships with. Nothing is written
    /// over a file that is there and could not be read ([`Kept::Unreadable`]).
    pub fn attach(
        &mut self,
        path: PathBuf,
        kept: Kept<Saved>,
        shipped: HashMap<String, PlaceSpot>,
    ) {
        self.shipped = shipped;
        let writable = kept.writable();
        if let Kept::Read(Saved(kept)) = kept {
            for (k, v) in kept {
                self.learned.entry(k).or_insert(v);
            }
        }
        if writable {
            self.path = Some(path);
        } else {
            log::warn(format_args!(
                "places: {} is left as it is; places seen are not kept this time",
                path.display()
            ));
        }
    }

    /// A place seen where `at` says (zone 0: not known, which tells nothing). True if what is kept changed.
    pub fn seen(&mut self, name: &str, at: PlaceSpot) -> bool {
        let PlaceSpot { zone, x, y, gate } = at;
        if zone == 0 || name.is_empty() {
            return false;
        }
        if let Some(s) = self.shipped.get(name) {
            if s.zone != zone || (s.x - x).hypot(s.y - y) >= SAME {
                self.drift += 1;
                if self.drift <= 5 {
                    log::warn(format_args!(
                        "places: {name} seen at zone {zone} ({x:.1}, {y:.1}), the table says zone {} ({:.1}, {:.1}); {} such so far",
                        s.zone, s.x, s.y, self.drift
                    ));
                }
            }
            return false;
        }
        // Counted once per visit: later sightings on this visit only say where it stands now.
        if self
            .here
            .insert(name.to_string(), PlaceSpot { zone, x, y, gate })
            .is_some()
        {
            return false;
        }
        let changed = match self.learned.get_mut(name) {
            None => {
                self.learned.insert(
                    name.to_string(),
                    Learned {
                        zone,
                        x,
                        y,
                        gate,
                        seen: 1,
                        moves: 0,
                    },
                );
                true
            }
            Some(l) if l.zone == zone && (l.x - x).hypot(l.y - y) < SAME => {
                l.seen += 1;
                true
            }
            Some(l) => {
                // Somewhere else: it starts over there.
                *l = Learned {
                    zone,
                    x,
                    y,
                    gate,
                    seen: 1,
                    moves: l.moves + 1,
                };
                true
            }
        };
        if changed {
            self.keep();
        }
        changed
    }

    /// A new visit to a zone: what was seen on the last one no longer tells where things stand.
    pub fn visit(&mut self) {
        self.here.clear();
    }

    /// Written in the background (the caller is the game messages' path, which must not wait for a disk), by one
    /// writer at a time, which writes the latest copy last.
    fn keep(&self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let b = match serde_json::to_vec(&self.learned) {
            Ok(b) => b,
            Err(e) => return log::warn(format_args!("places: {e}")),
        };
        crate::fs::write_latest(&self.writing, &path, b, "places");
    }

    /// The places the core ships with, and those seen that it lacks.
    pub fn merged(&self, shipped: &HashMap<String, PlaceSpot>) -> HashMap<String, PlaceSpot> {
        let mut out = shipped.clone();
        for (k, l) in &self.learned {
            if l.trusted() && !out.contains_key(k) {
                out.insert(
                    k.clone(),
                    PlaceSpot {
                        zone: l.zone,
                        x: l.x,
                        y: l.y,
                        gate: l.gate,
                    },
                );
            }
        }
        for (k, h) in &self.here {
            if !self.shipped.contains_key(k) {
                out.insert(k.clone(), h.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn npc(zone: u32, x: f32, y: f32) -> PlaceSpot {
        PlaceSpot {
            zone,
            x,
            y,
            gate: false,
        }
    }

    #[test]
    fn a_place_is_used_once_seen_twice_and_this_visit_comes_first() {
        let mut p = Places::default();
        let none = HashMap::new();
        assert!(!p.seen("Nerys", npc(0, 1.0, 2.0)));
        assert!(p.seen("Nerys", npc(7, 1.0, 2.0)));
        // Seen on this visit: used.
        assert_eq!(p.merged(&none)["Nerys"].x, 1.0);
        // Next visit, not seen yet: one sighting is not enough to go by.
        p.visit();
        assert!(!p.merged(&none).contains_key("Nerys"));
        assert!(p.seen("Nerys", npc(7, 1.5, 2.0)));
        p.visit();
        assert_eq!(p.merged(&none)["Nerys"].x, 1.0);
    }

    #[test]
    fn a_moon_gate_seen_stays_a_moon_gate() {
        let mut p = Places::default();
        let none = HashMap::new();
        let gate = PlaceSpot {
            gate: true,
            ..npc(7, 3.0, 4.0)
        };
        p.seen("Gate", gate.clone());
        // This visit's sighting, and the learned place once trusted.
        assert!(p.merged(&none)["Gate"].gate);
        p.visit();
        p.seen("Gate", gate);
        p.visit();
        assert!(p.merged(&none)["Gate"].gate);
        assert!(!p.merged(&none).get("Nerys").is_some_and(|n| n.gate));
        // Seen elsewhere on later visits (it starts over there): still a gate once trusted again.
        let moved = PlaceSpot {
            gate: true,
            ..npc(7, 30.0, 40.0)
        };
        for _ in 0..3 {
            p.seen("Gate", moved.clone());
            p.visit();
        }
        assert_eq!(p.merged(&none)["Gate"].x, 30.0);
        assert!(p.merged(&none)["Gate"].gate);
    }

    #[test]
    fn one_that_walks_about_needs_longer_to_be_trusted_again() {
        // Lassar's sightings over the recordings: (-66, -16) twice, then elsewhere.
        let mut p = Places::default();
        let none = HashMap::new();
        for (x, y) in [(-66.0, -16.0), (-66.0, -16.0)] {
            p.seen("Lassar", npc(7, x, y));
            p.visit();
        }
        assert_eq!(p.merged(&none)["Lassar"].x, -66.0);
        p.seen("Lassar", npc(7, 66.0, 82.0));
        // Seen there now: shown there.
        assert_eq!(p.merged(&none)["Lassar"].x, 66.0);
        p.visit();
        assert!(!p.merged(&none).contains_key("Lassar"));
        // Having moved twice (to here, then on), four visits in a row at one spot to go by it again.
        for _ in 0..3 {
            p.seen("Lassar", npc(7, 84.0, -128.0));
            p.visit();
            assert!(!p.merged(&none).contains_key("Lassar"));
        }
        p.seen("Lassar", npc(7, 84.0, -128.0));
        p.visit();
        assert_eq!(p.merged(&none)["Lassar"].x, 84.0);
    }

    #[test]
    fn a_shipped_place_wins_and_a_different_sighting_is_counted() {
        let spot = npc(9, 5.0, 6.0);
        let shipped = HashMap::from([("Alvin".to_string(), spot)]);
        let mut p = Places {
            shipped: shipped.clone(),
            ..Default::default()
        };
        assert!(!p.seen("Alvin", npc(9, 5.5, 6.0)));
        assert_eq!(p.drift, 0);
        assert!(!p.seen("Alvin", npc(9, 50.0, 6.0)));
        assert!(!p.seen("Alvin", npc(8, 5.0, 6.0)));
        assert_eq!(p.drift, 2);
        assert_eq!(p.merged(&shipped)["Alvin"].zone, 9);
    }

    #[test]
    fn one_visit_counts_once_however_often_it_is_told() {
        let mut p = Places::default();
        let none = HashMap::new();
        // Told twice on one visit with slightly different positions (the core tells each change).
        assert!(p.seen("Nerys", npc(7, 1.0, 2.0)));
        assert!(!p.seen("Nerys", npc(7, 1.2, 2.0)));
        assert!(!p.seen("Nerys", npc(7, 1.4, 2.1)));
        assert_eq!(p.learned["Nerys"].seen, 1);
        // Shown where it stands now on this visit.
        assert_eq!(p.merged(&none)["Nerys"].x, 1.4);
        p.visit();
        // One visit is not enough to go by.
        assert!(!p.merged(&none).contains_key("Nerys"));
    }

    /// `path` read and attached, as `load_game` does.
    fn attached(path: &Path, found: &Found) -> Places {
        let mut p = Places::default();
        p.attach(path.to_path_buf(), read(path, found), HashMap::new());
        p
    }

    #[test]
    fn a_bad_file_that_cannot_be_moved_aside_is_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("places-tw.json");
        std::fs::write(&path, b"not json").unwrap();
        // Every name it could be set aside as is taken: the move is refused.
        crate::fs::take_every_aside_name(&path);
        let found = Found::default();
        let mut p = attached(&path, &found);
        assert!(p.path.is_none());
        assert_eq!(found.told().len(), 1, "the status bar is told");
        p.seen("Nerys", npc(7, 1.0, 2.0));
        p.visit();
        p.seen("Nerys", npc(7, 1.0, 2.0));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(std::fs::read(&path).unwrap(), b"not json");
        // Still used while the app runs.
        assert!(p.merged(&HashMap::new()).contains_key("Nerys"));
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be: there, and not to be opened as one.
        let path = dir.path().join("places-tw.json");
        std::fs::create_dir(&path).unwrap();
        let found = Found::default();
        let p = attached(&path, &found);
        assert!(p.path.is_none());
        assert_eq!(found.told().len(), 1, "the status bar is told");
        assert!(path.is_dir());
    }

    #[test]
    fn a_bad_file_is_set_aside_beside_one_set_aside_before_and_the_status_bar_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("places-tw.json");
        std::fs::write(dir.path().join("places-tw.json.bad"), b"set aside before").unwrap();
        std::fs::write(&path, b"not json").unwrap();
        let found = Found::default();
        let p = attached(&path, &found);
        assert_eq!(p.path.as_deref(), Some(path.as_path()));
        assert_eq!(
            std::fs::read(dir.path().join("places-tw.json.bad")).unwrap(),
            b"set aside before"
        );
        assert_eq!(
            std::fs::read(dir.path().join("places-tw.json.bad.2")).unwrap(),
            b"not json"
        );
        assert_eq!(found.told().len(), 1, "the status bar is told");
    }

    #[test]
    fn it_is_kept_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("places-tw.json");
        let found = Found::default();
        let mut p = attached(&path, &found);
        assert_eq!(p.path.as_deref(), Some(path.as_path()));
        p.seen("Nerys", npc(7, 1.0, 2.0));
        p.visit();
        p.seen("Nerys", npc(7, 1.0, 2.0));
        // The file is written in the background, the latest copy last.
        let mut kept = None;
        for _ in 0..100 {
            let q = attached(&path, &found);
            if q.learned.get("Nerys").is_some_and(|l| l.seen == 2) {
                kept = Some(q);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(kept.expect("kept").merged(&HashMap::new())["Nerys"].zone, 7);
        assert!(
            found.told().is_empty(),
            "nothing to tell of a file that reads"
        );
    }
}
