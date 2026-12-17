//! Full snapshot replacement. The query path stores locators instead of decoded hits.
use super::SourceKey;
use mmk_proto::v1::Hit;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

pub(super) fn counted_damage(hit: &Hit) -> Option<u64> {
    hit.damage.filter(|_| hit.countable)
}

#[derive(Default)]
pub struct Hits<T = Hit>(BTreeMap<(SourceKey, u64), Snapshot<T>>);

struct Snapshot<T> {
    origin: (i64, u64),
    first_revision: u32,
    revision: u32,
    current: T,
}

impl Hits {
    pub fn replace(&mut self, key: SourceKey, ts_ns: i64, hit: Hit) -> bool {
        self.update(key, (ts_ns, 0), hit.hit_id, hit.revision, hit)
    }
    pub fn get(&self, key: SourceKey, id: u64) -> Option<(i64, &Hit)> {
        self.0.get(&(key, id)).map(|s| (s.origin.0, &s.current))
    }
}

impl<T> Hits<T> {
    fn update(
        &mut self,
        key: SourceKey,
        origin: (i64, u64),
        id: u64,
        revision: u32,
        current: T,
    ) -> bool {
        match self.0.entry((key, id)) {
            Entry::Vacant(slot) => {
                slot.insert(Snapshot {
                    origin,
                    first_revision: revision,
                    revision,
                    current,
                });
            }
            Entry::Occupied(mut slot) => {
                let previous = slot.get_mut();
                // An out-of-order original restores the source time and tie
                // position, never its obsolete payload.
                if revision < previous.first_revision {
                    previous.first_revision = revision;
                    previous.origin = origin;
                }
                if revision <= previous.revision {
                    return false;
                }
                previous.current = current;
                previous.revision = revision;
            }
        }
        true
    }
}

impl Hits<u64> {
    pub(super) fn index(&mut self, key: SourceKey, time: i64, loc: u64, hit: &Hit) {
        self.update(key, (time, loc), hit.hit_id, hit.revision, loc);
    }
    pub(super) fn entries(self) -> impl Iterator<Item = ((i64, u64), u64)> {
        self.0.into_values().map(|s| (s.origin, s.current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_snapshot_is_scoped_to_the_process_and_source() {
        let mut hits = Hits::default();
        let key = SourceKey {
            process: 1,
            source: 1,
        };
        let update = |revision| Hit {
            hit_id: 7,
            revision,
            damage: Some(11),
            countable: true,
            ..Default::default()
        };
        assert!(hits.replace(key, 5, update(1)));
        assert!(hits.replace(
            key,
            10,
            Hit {
                hit_id: 7,
                revision: 2,
                ..Default::default()
            }
        ));
        assert!(!hits.replace(key, 12, update(2)));
        assert!(!hits.replace(key, 12, update(1)));
        for other in [
            SourceKey { source: 2, ..key },
            SourceKey { process: 2, ..key },
        ] {
            assert!(hits.replace(other, 12, update(1)));
            assert_eq!(hits.get(other, 7), Some((12, &update(1))));
        }
        let (ts, current) = hits.get(key, 7).unwrap();
        assert_eq!((ts, current.damage, current.countable), (5, None, false));
    }
}
