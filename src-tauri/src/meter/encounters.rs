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
    pub(super) field_channel: bool,
    pending_boss: bool,
    seen_bosses: std::collections::HashSet<u64>,
}

pub(super) fn boss_instance(body: Option<&Body>) -> Option<u64> {
    use mmk_proto::v1::{EntityAction, EntityKind};
    let Body::Entity(e) = body? else { return None };
    (e.boss_appearance
        && e.action() == EntityAction::Upsert
        && e.kind() == EntityKind::Monster
        && e.instance_id != 0)
        .then_some(e.instance_id)
}

impl Segmenter {
    pub(super) fn new(policy: Policy) -> Self {
        Self {
            policy,
            encounters: Vec::new(),
            last_hit_ns: None,
            field_channel: false,
            pending_boss: false,
            seen_bosses: Default::default(),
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

    pub(super) fn observe(&mut self, index: usize, time: i64, body: Option<&Body>) {
        // Instance IDs are unique within a source, even across zones.
        let boss = boss_instance(body).is_some_and(|id| self.seen_bosses.insert(id));
        // An event at the threshold proves idleness even if it also changes zones.
        self.advance(time);
        let zone = matches!(body, Some(Body::Zone(_)));
        if zone || boss {
            if self.last_hit_ns.take().is_some() {
                let current = self.encounters.last_mut().expect("previous qualifying hit");
                current.end = Some(if zone {
                    End::Zone(index)
                } else {
                    End::Boss(index)
                });
            }
            if let Some(Body::Zone(z)) = body {
                self.field_channel = z.field_channel;
            }
            self.pending_boss = boss;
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
                kind: if std::mem::take(&mut self.pending_boss) {
                    Some(Kind::Boss)
                } else {
                    self.field_channel.then_some(Kind::Field)
                },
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
        segments.observe(i, row.ts_ns, row.body.as_ref());
    }
    segments.finish()
}

// Use the same appearance evidence as a paired core.
#[cfg(test)]
pub(crate) fn boss_fixture() -> Body {
    use mmk_proto::v1::{Entity, EntityAction, EntityKind};
    Body::Entity(Entity {
        kind: EntityKind::Monster as i32,
        action: EntityAction::Upsert as i32,
        instance_id: 42,
        boss_appearance: true,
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

    #[test]
    fn boss_appearance_only_splits_once_per_instance() {
        let Body::Entity(boss) = boss_fixture() else {
            unreachable!()
        };
        let row = |e| Row {
            body: Some(Body::Entity(e)),
            ..hit(0)
        };
        let mut invalid = boss.clone();
        invalid.kind = EntityKind::Npc.into();
        let mut removal = boss.clone();
        removal.action = mmk_proto::v1::EntityAction::Remove.into();
        let mut other = boss.clone();
        other.instance_id += 1;
        let rows = [
            hit(0),
            row(invalid),
            hit(0),
            row(boss.clone()),
            hit(0),
            row(boss),
            hit(0),
            row(removal),
            hit(0),
            row(other),
            hit(0),
        ];
        let spans = segment(&rows, &Policy::default());
        assert_eq!(spans.iter().map(|s| s.hits).collect::<Vec<_>>(), [2, 3, 1]);
        assert_eq!(spans[0].end, Some(End::Boss(3)));
        assert_eq!(spans[1].end, Some(End::Boss(9)));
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
        segments.observe(0, 0, Some(&boss_fixture()));
        let body = hit(1).body;
        segments.observe(1, 1, body.as_ref());
        segments.observe(2, 15 * SEC + 1, body.as_ref());
        let spans = segments.finish();
        assert_eq!(spans[0].kind, Some(Kind::Boss));
        assert_eq!(spans[1].kind, None);
    }

    #[test]
    fn boss_cannot_replace_an_idle_or_zone_end_or_create_empty_spans() {
        let body = hit(0).body;
        for zone in [true, false] {
            let mut s = Segmenter::new(Policy::default());
            s.observe(0, 0, Some(&field_zone()));
            s.observe(1, 0, body.as_ref());
            if zone {
                s.observe(2, SEC, Some(&Body::Zone(Default::default())));
            }
            s.observe(3, 15 * SEC, Some(&boss_fixture()));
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

    fn field_zone() -> Body {
        Body::Zone(mmk_proto::v1::Zone {
            zone_generation: 1,
            zone_id: Some(4),
            field_channel: true,
        })
    }

    #[test]
    fn field_channel_survives_idle_and_a_single_boss_encounter_until_zone_change() {
        let zone = Row {
            body: Some(field_zone()),
            ..hit(0)
        };
        let rows = [
            zone,
            hit(0),
            hit(15 * SEC),
            Row {
                body: Some(boss_fixture()),
                ..hit(16 * SEC)
            },
            hit(16 * SEC),
            hit(31 * SEC),
            Row {
                body: Some(Body::Zone(Default::default())),
                ..hit(32 * SEC)
            },
            hit(32 * SEC),
        ];
        let kinds = segment(&rows, &Policy::default())
            .into_iter()
            .map(|s| s.kind)
            .collect::<Vec<_>>();
        use Kind::*;
        assert_eq!(
            kinds,
            [Some(Field), Some(Field), Some(Boss), Some(Field), None]
        );
        assert_eq!(segment(&[hit(0)], &Policy::default())[0].kind, None);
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

        let mut rows = rows;
        rows[1].body = Some(boss_fixture());
        rows[3].body = Some(field_zone());
        let spans = segment(&rows, &policy);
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
