//! Fixed places the core saw (`PlaceSeen`: an NPC who gives part-time jobs, a moon gate) and the app keeps, one file
//! per service (`places-<region>.json` in the folder the game data is cached in). They are added to the places the
//! core ships with (`GameData.place_spots`), which they never override, so a place nobody listed yet fills itself in
//! once it has been in view. One that is seen somewhere else later is one that walks about: it is left out for good.
use crate::game::PlaceSpot;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Two sightings this close (metres) are the same place.
const SAME: f32 = 3.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Learned {
    zone: u32,
    x: f32,
    y: f32,
    /// Sightings at that place.
    seen: u32,
    /// Seen at another place since: it walks about.
    #[serde(default)]
    moved: bool,
}

#[derive(Debug, Default)]
pub struct Places {
    path: Option<PathBuf>,
    learned: HashMap<String, Learned>,
}

impl Places {
    /// Keep in `path` from now on, taking in what is there (what was seen before it was attached stays).
    pub fn attach(&mut self, path: PathBuf) {
        let kept: HashMap<String, Learned> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for (k, v) in kept {
            self.learned.entry(k).or_insert(v);
        }
        self.path = Some(path);
    }

    /// A place seen in `zone` (0: not known, which tells nothing). True if what is kept changed.
    pub fn seen(&mut self, zone: u32, name: &str, x: f32, y: f32) -> bool {
        if zone == 0 || name.is_empty() {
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
                        moved: false,
                    },
                );
                true
            }
            Some(l) if l.moved => false,
            Some(l) if l.zone == zone && (l.x - x).hypot(l.y - y) < SAME => {
                l.seen += 1;
                // Kept at the second sighting, not at each one.
                l.seen == 2
            }
            Some(l) => {
                l.moved = true;
                true
            }
        };
        if changed {
            self.keep();
        }
        changed
    }

    fn keep(&self) {
        let Some(path) = &self.path else { return };
        if let Ok(b) = serde_json::to_vec(&self.learned) {
            let _ = crate::fs::write_atomic(path, &b);
        }
    }

    /// The places the core ships with, and those seen that it lacks.
    pub fn merged(&self, shipped: &HashMap<String, PlaceSpot>) -> HashMap<String, PlaceSpot> {
        let mut out = shipped.clone();
        for (k, l) in &self.learned {
            if !l.moved && !out.contains_key(k) {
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
    fn a_place_is_learned_and_one_that_walks_is_dropped() {
        let mut p = Places::default();
        assert!(!p.seen(0, "Nerys", 1.0, 2.0));
        assert!(p.seen(7, "Nerys", 1.0, 2.0));
        assert!(p.seen(7, "Nerys", 1.5, 2.0));
        assert!(!p.seen(7, "Nerys", 1.0, 2.0));
        let spot = PlaceSpot {
            zone: 9,
            x: 5.0,
            y: 6.0,
        };
        let shipped = HashMap::from([("Alvin".to_string(), spot)]);
        let m = p.merged(&shipped);
        assert_eq!((m["Nerys"].zone, m["Nerys"].x), (7, 1.0));
        assert_eq!(m["Alvin"].zone, 9);
        // The shipped one wins.
        p.seen(8, "Alvin", 0.0, 0.0);
        assert_eq!(p.merged(&shipped)["Alvin"].zone, 9);
        // Seen elsewhere: it walks about.
        assert!(p.seen(7, "Nerys", 90.0, 2.0));
        assert!(!p.merged(&HashMap::new()).contains_key("Nerys"));
        assert!(!p.seen(7, "Nerys", 1.0, 2.0));
    }

    #[test]
    fn it_is_kept_in_the_file() {
        let dir = std::env::temp_dir().join(format!("mmk-places-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("places-tw.json");
        let mut p = Places::default();
        p.attach(path.clone());
        p.seen(7, "Nerys", 1.0, 2.0);
        let mut q = Places::default();
        q.attach(path);
        assert_eq!(q.merged(&HashMap::new())["Nerys"].zone, 7);
        let _ = std::fs::remove_dir_all(dir);
    }
}
