use super::query::Row;
use mmk_proto::v1::fact::Body;

#[derive(Clone, Copy)]
pub struct Policy {
    pub idle_ns: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            idle_ns: 15_000_000_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Boss,
    Field,
}

/// An idle timestamp excludes all its ties. A zone or boss index excludes only
/// the boundary event and subsequent rows, including at the same time.
/// A recording endpoint includes every row at the final timestamp.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum End {
    Idle(i64),
    Zone(usize),
    Boss(usize),
    RecordingEof(i64),
}

/// Inclusive indices of the first and last qualifying hits in the source.
#[derive(Debug, Eq, PartialEq)]
pub struct Encounter {
    pub first: usize,
    pub last: usize,
    pub hits: u32,
    pub end: Option<End>,
    pub kind: Option<Kind>,
}

impl Encounter {
    /// A history filter only. Never remove field encounters from live queries.
    pub fn passes_field_filter(&self, record_field: bool) -> bool {
        record_field || self.kind != Some(Kind::Field)
    }
}

pub(super) struct Segmenter {
    policy: Policy,
    encounters: Vec<Encounter>,
    last_hit_ns: Option<i64>,
    pending_kind: Option<Kind>,
}

impl Segmenter {
    pub(super) fn new(policy: Policy) -> Self {
        Self {
            policy,
            encounters: Vec::new(),
            last_hit_ns: None,
            pending_kind: None,
        }
    }

    pub(super) fn pending_idle_ns(&self) -> Option<i64> {
        self.last_hit_ns?.checked_add_unsigned(self.policy.idle_ns)
    }

    pub(super) fn advance(&mut self, time: i64) {
        if let Some(deadline) = self.pending_idle_ns()
            && time >= deadline
        {
            let current = self.encounters.last_mut().expect("previous qualifying hit");
            current.end = Some(End::Idle(deadline));
            self.last_hit_ns = None;
        }
    }

    /// Called after all rows and any proven idle deadline have been processed.
    pub(super) fn recording_eof(&mut self, time: i64) {
        if self.last_hit_ns.take().is_some() {
            let current = self.encounters.last_mut().expect("previous qualifying hit");
            current.end = Some(End::RecordingEof(time));
        }
    }

    // Evidence identifies only the next encounter after this boundary.
    // The current public facts provide neither, so queries pass None.
    pub(super) fn observe(
        &mut self,
        index: usize,
        time: i64,
        body: Option<&Body>,
        evidence: Option<Kind>,
    ) {
        // An event at the threshold proves idleness even if it also changes zones.
        self.advance(time);
        let zone = matches!(body, Some(Body::Zone(_)));
        if zone || evidence == Some(Kind::Boss) {
            if self.last_hit_ns.take().is_some() {
                let current = self.encounters.last_mut().expect("previous qualifying hit");
                current.end = Some(if zone {
                    End::Zone(index)
                } else {
                    End::Boss(index)
                });
            }
            self.pending_kind = evidence;
        } else if self.last_hit_ns.is_none() && evidence.is_some() {
            self.pending_kind = evidence;
        }
        let Some(Body::Hit(hit)) = body else { return };
        if super::hits::counted_damage(hit).is_none() {
            return;
        }

        if self.last_hit_ns.replace(time).is_some() {
            let current = self.encounters.last_mut().expect("previous qualifying hit");
            current.last = index;
            current.hits += 1;
        } else {
            self.encounters.push(Encounter {
                first: index,
                last: index,
                hits: 1,
                end: None,
                kind: self.pending_kind.take(),
            });
        }
    }

    pub(super) fn finish(self) -> Vec<Encounter> {
        self.encounters
    }
}

/// One reconciled source, ordered by (ts_ns, ingest_order) as in the query index.
pub fn segment(rows: &[Row], policy: &Policy) -> Vec<Encounter> {
    let mut segments = Segmenter::new(*policy);
    for (i, row) in rows.iter().enumerate() {
        segments.observe(i, row.ts_ns, row.body.as_ref(), None);
    }
    segments.finish()
}

// Test-only stand-in for independent appearance evidence, also after replay.
#[cfg(test)]
pub(crate) fn boss_fixture() -> Body {
    use mmk_proto::v1::{Entity, EntityAction, EntityKind};
    Body::Entity(Entity {
        kind: EntityKind::Monster as i32,
        action: EntityAction::Upsert as i32,
        instance_id: 0xb055,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmk_proto::v1::{Entity, EntityKind, Hit};

    const SEC: i64 = 1_000_000_000;

    fn hit(time: i64) -> Row {
        Row {
            ts_ns: time,
            ingest_order: 0,
            body: Some(Body::Hit(Hit {
                damage: Some(0),
                countable: true,
                ..Default::default()
            })),
        }
    }

    fn sizes(rows: &[Row], policy: &Policy) -> Vec<u32> {
        segment(rows, policy).iter().map(|s| s.hits).collect()
    }

    #[test]
    fn split_on_source_time() {
        let policy = Policy {
            idle_ns: 10_000_000_000,
        };
        assert_eq!(
            sizes(&[hit(0), hit(9 * SEC), hit(19 * SEC)], &policy),
            [2, 1]
        );
        let policy = Policy::default();
        for (delta, want) in [(-1, vec![2]), (0, vec![1, 1]), (1, vec![1, 1])] {
            assert_eq!(sizes(&[hit(0), hit(15 * SEC + delta)], &policy), want);
        }
        assert_eq!(
            sizes(
                &[
                    hit(i64::MIN),
                    hit(i64::MAX - 1),
                    hit(i64::MAX),
                    hit(i64::MAX)
                ],
                &policy
            ),
            [1, 3]
        );
    }

    #[test]
    fn only_countable_known_damage_keeps_the_encounter_open() {
        let policy = Policy::default();
        for body in [
            Body::SkillCast(Default::default()),
            Body::HealthObservation(Default::default()),
            Body::Hit(Hit {
                countable: true,
                ..Default::default()
            }),
            Body::Hit(Hit {
                damage: Some(2),
                countable: false,
                ..Default::default()
            }),
        ] {
            let event = Row {
                body: Some(body),
                ..hit(10 * SEC)
            };
            assert!(segment(std::slice::from_ref(&event), &policy).is_empty());
            assert_eq!(sizes(&[hit(0), event, hit(15 * SEC)], &policy), [1, 1]);
        }
    }

    #[test]
    fn boss_appearance_does_not_classify_a_later_encounter() {
        let mut segments = Segmenter::new(Policy::default());
        segments.observe(
            0,
            0,
            Some(&Body::Entity(Default::default())),
            Some(Kind::Boss),
        );
        let body = hit(1).body;
        segments.observe(1, 1, body.as_ref(), None);
        segments.observe(2, 15 * SEC + 1, body.as_ref(), None);
        let spans = segments.finish();
        assert_eq!(spans[0].kind, Some(Kind::Boss));
        assert_eq!(spans[1].kind, None);
    }

    #[test]
    fn boss_cannot_replace_an_idle_or_zone_end_or_create_empty_spans() {
        let body = hit(0).body;
        for zone in [true, false] {
            let mut s = Segmenter::new(Policy::default());
            s.observe(0, 0, None, Some(Kind::Field));
            s.observe(1, 0, body.as_ref(), None);
            if zone {
                s.observe(2, SEC, Some(&Body::Zone(Default::default())), None);
            }
            s.observe(3, 15 * SEC, None, Some(Kind::Boss));
            s.recording_eof(15 * SEC);
            let spans = s.finish();
            assert_eq!(spans.len(), 1);
            assert_eq!(
                spans[0].end,
                Some(if zone {
                    End::Zone(2)
                } else {
                    End::Idle(15 * SEC)
                })
            );
            assert!(!spans[0].passes_field_filter(false));
            assert!(spans[0].passes_field_filter(true));
        }
    }

    #[test]
    fn zone_boss_field_are_independent() {
        let monster = Body::Entity(Entity {
            kind: EntityKind::Monster as i32,
            ..Default::default()
        });
        let zone = Body::Zone(Default::default());
        let rows = [
            hit(0),
            Row {
                body: Some(monster),
                ..hit(1)
            },
            hit(2),
            Row {
                body: Some(zone),
                ..hit(3)
            },
            hit(4),
            Row {
                body: Some(Body::Zone(Default::default())),
                ..hit(5)
            },
            hit(6),
        ];
        let policy = Policy::default();
        let unknown = segment(&rows, &policy);
        assert_eq!(unknown[0].hits, 2);
        assert_eq!(unknown.len(), 3);
        assert!(unknown.iter().all(|s| s.kind.is_none()));

        let mut classified = Segmenter::new(policy);
        for (i, row) in rows.iter().enumerate() {
            let evidence = match i {
                1 => Some(Kind::Boss),
                3 => Some(Kind::Field),
                _ => None,
            };
            classified.observe(i, row.ts_ns, row.body.as_ref(), evidence);
        }
        let spans = classified.finish();
        assert_eq!(
            spans.iter().map(|s| s.kind).collect::<Vec<_>>(),
            [None, Some(Kind::Boss), Some(Kind::Field), None]
        );
        assert!(spans[1].passes_field_filter(false));
        assert!(!spans[2].passes_field_filter(false));
        assert!(spans[2].passes_field_filter(true));
        assert!(spans[3].passes_field_filter(false));
    }
}
