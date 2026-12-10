//! Fixed places the core saw (`PlaceSeen`: an NPC who gives part-time jobs, a moon gate) and the app keeps, one file
//! per service (`places-<region>.json` in the folder the game data is cached in). They are added to the places the
//! core ships with (`GameData.place_spots`), which they never override, so a place nobody listed yet fills itself in
//! once it has been in view. One seen again and again somewhere else is one that walks about: it is left out.
//! A shipped place seen somewhere else than the core says is counted and logged (a record's layout may have moved
//! with a game update: the shipped table would then give wrong distances without a word).
use crate::game::PlaceSpot;
use crate::log;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Two sightings this close (metres) are the same place.
const SAME: f32 = 3.0;
/// Sightings elsewhere before a place is taken to walk about (one may be a zone told late or a record misread).
const MOVED_AFTER: u32 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Learned {
    zone: u32,
    x: f32,
    y: f32,
    /// Sightings at that place.
    seen: u32,
    /// Sightings elsewhere since; at [`MOVED_AFTER`] the place is no longer used.
    #[serde(default)]
    elsewhere: u32,
}

impl Learned {
    fn moved(&self) -> bool {
        self.elsewhere >= MOVED_AFTER
    }
}

#[derive(Debug, Default)]
pub struct Places {
    path: Option<PathBuf>,
    learned: HashMap<String, Learned>,
    shipped: HashMap<String, PlaceSpot>,
    /// Sightings of shipped places somewhere else than shipped.
    pub drift: u32,
}

impl Places {
    /// Keep in `path` from now on, taking in what is there (what was seen before it was attached stays); `shipped`:
    /// what the core ships with. A file that cannot be read is moved aside (`.bad`), not written over.
    pub fn attach(&mut self, path: PathBuf, shipped: HashMap<String, PlaceSpot>) {
        match std::fs::read(&path) {
            Ok(b) => match serde_json::from_slice::<HashMap<String, Learned>>(&b) {
                Ok(kept) => {
                    for (k, v) in kept {
                        self.learned.entry(k).or_insert(v);
                    }
                }
                Err(e) => {
                    log::warn(format_args!(
                        "places: {} is not readable ({e}); moved aside",
                        path.display()
                    ));
                    let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::warn(format_args!("places: {}: {e}", path.display())),
        }
        self.shipped = shipped;
        self.path = Some(path);
    }

    /// A place seen in `zone` (0: not known, which tells nothing). True if what is kept changed.
    pub fn seen(&mut self, zone: u32, name: &str, x: f32, y: f32) -> bool {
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
        let changed = match self.learned.get_mut(name) {
            None => {
                self.learned.insert(
                    name.to_string(),
                    Learned {
                        zone,
                        x,
                        y,
                        seen: 1,
                        elsewhere: 0,
                    },
                );
                true
            }
            Some(l) if l.zone == zone && (l.x - x).hypot(l.y - y) < SAME => {
                l.seen += 1;
                // Kept at the first sighting and the second; later ones tell nothing new.
                l.seen == 2
            }
            Some(l) if l.moved() => false,
            Some(l) => {
                l.elsewhere += 1;
                true
            }
        };
        if changed {
            self.keep();
        }
        changed
    }

    /// Written in the background (the caller is the game messages' path, which must not wait for a disk).
    fn keep(&self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let Ok(b) = serde_json::to_vec(&self.learned) else {
            return;
        };
        std::thread::spawn(move || {
            if let Err(e) = crate::fs::write_atomic(&path, &b) {
                log::warn(format_args!(
                    "places: could not keep {}: {e}",
                    path.display()
                ));
            }
        });
    }

    /// The places the core ships with, and those seen that it lacks.
    pub fn merged(&self, shipped: &HashMap<String, PlaceSpot>) -> HashMap<String, PlaceSpot> {
        let mut out = shipped.clone();
        for (k, l) in &self.learned {
            if !l.moved() && !out.contains_key(k) {
                out.insert(
                    k.clone(),
                    PlaceSpot {
                        zone: l.zone,
                        x: l.x,
                        y: l.y,
                    },
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_learned_and_one_that_keeps_moving_is_dropped() {
        let mut p = Places::default();
        assert!(!p.seen(0, "Nerys", 1.0, 2.0));
        assert!(p.seen(7, "Nerys", 1.0, 2.0));
        assert!(p.seen(7, "Nerys", 1.5, 2.0));
        assert!(!p.seen(7, "Nerys", 1.0, 2.0));
        let m = p.merged(&HashMap::new());
        assert_eq!((m["Nerys"].zone, m["Nerys"].x), (7, 1.0));
        // Seen elsewhere once or twice (a zone told late, a record misread): still used.
        assert!(p.seen(7, "Nerys", 90.0, 2.0));
        assert!(p.seen(8, "Nerys", 1.0, 2.0));
        assert!(p.merged(&HashMap::new()).contains_key("Nerys"));
        // The third time it walks about.
        assert!(p.seen(7, "Nerys", 40.0, 2.0));
        assert!(!p.merged(&HashMap::new()).contains_key("Nerys"));
        assert!(!p.seen(7, "Nerys", 41.0, 2.0));
    }

    #[test]
    fn a_shipped_place_wins_and_a_different_sighting_is_counted() {
        let spot = PlaceSpot {
            zone: 9,
            x: 5.0,
            y: 6.0,
        };
        let shipped = HashMap::from([("Alvin".to_string(), spot)]);
        let mut p = Places {
            shipped: shipped.clone(),
            ..Default::default()
        };
        assert!(!p.seen(9, "Alvin", 5.5, 6.0));
        assert_eq!(p.drift, 0);
        assert!(!p.seen(9, "Alvin", 50.0, 6.0));
        assert!(!p.seen(8, "Alvin", 5.0, 6.0));
        assert_eq!(p.drift, 2);
        assert_eq!(p.merged(&shipped)["Alvin"].zone, 9);
    }

    #[test]
    fn it_is_kept_in_the_file_and_a_bad_file_is_moved_aside() {
        let dir = std::env::temp_dir().join(format!("mmk-places-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("places-tw.json");
        std::fs::write(&path, b"not json").unwrap();
        let mut p = Places::default();
        p.attach(path.clone(), HashMap::new());
        assert!(dir.join("places-tw.json.bad").exists());
        p.seen(7, "Nerys", 1.0, 2.0);
        // The file is written in the background.
        for _ in 0..50 {
            if path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut q = Places::default();
        q.attach(path, HashMap::new());
        assert_eq!(q.merged(&HashMap::new())["Nerys"].zone, 7);
        let _ = std::fs::remove_dir_all(dir);
    }
}
