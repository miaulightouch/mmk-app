//! Ephemeral personal timers. Never included in a combat session or archive.
use super::SourceKey;
use mmk_proto::v1::{self, fact::Body};
use std::collections::BTreeSet;

const LEAD_MS: i64 = 60_000;

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
struct Owner {
    account: Option<String>,
    character: String,
    region: i32,
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
struct Job {
    finish: i64,
    facility: i64,
    sheet: i64,
}

#[derive(Clone)]
pub(crate) struct Ticket {
    source: SourceKey,
    epoch: u64,
    jobs: Vec<Job>,
}

#[derive(Default)]
pub(crate) struct Work {
    source: Option<SourceKey>,
    owner: Option<(u64, Owner)>,
    epoch: u64,
    last: Option<i64>,
    jobs: BTreeSet<Job>,
    warned: BTreeSet<(Job, Owner)>,
}

impl Work {
    pub(super) fn start(&mut self, source: Option<SourceKey>) {
        *self = Self {
            source,
            ..Self::default()
        };
    }

    pub(super) fn invalidate(&mut self) {
        self.owner = None;
        self.epoch += 1;
        self.last = None;
        self.jobs.clear();
    }

    pub(super) fn observe(&mut self, f: &v1::Fact, region: i32) {
        if self.source.is_none()
            || !matches!(f.region(), v1::Region::Tw | v1::Region::Jp)
            || (region != 0 && f.region != region)
        {
            return;
        }
        match f.body.as_ref() {
            Some(Body::Entity(e)) if e.instance_id != 0 => {
                if e.action() != v1::EntityAction::Upsert
                    || e.kind() != v1::EntityKind::Player
                    || e.is_local != Some(true)
                {
                    if self
                        .owner
                        .as_ref()
                        .is_some_and(|(id, _)| *id == e.instance_id)
                    {
                        self.invalidate();
                    }
                    return;
                }
                let next = e
                    .character_id
                    .as_ref()
                    .filter(|id| !id.is_empty())
                    .map(|id| {
                        (
                            e.instance_id,
                            Owner {
                                account: f.account_id.clone(),
                                character: id.clone(),
                                region: f.region,
                            },
                        )
                    });
                if next != self.owner {
                    self.invalidate();
                    self.owner = next;
                }
            }
            Some(Body::Inventory(i)) => {
                let Some((id, owner)) = &self.owner else {
                    return;
                };
                if !i.live_capture
                    || i.instance_id != *id
                    || owner.character != i.character_id
                    || owner.account != f.account_id
                    || owner.region != f.region
                    || i.guild_line.is_some()
                    || i.shop_update
                    || i.item_update.is_some()
                    || i.mission_update
                    || i.source_ms <= 0
                    || self.last.is_some_and(|ms| ms > i.source_ms)
                {
                    return;
                }
                if let Some(facility) = i.facility_update {
                    if self.last.is_none() {
                        return;
                    }
                    self.jobs.retain(|j| j.facility != facility);
                } else {
                    self.jobs.clear();
                }
                self.last = Some(i.source_ms);
                let Some(progress) = &i.progress else { return };
                for row in &progress.work {
                    let (Some(finish), Some(facility)) = (row.finish_ms, row.count) else {
                        continue;
                    };
                    if (946684800000..4102444800000).contains(&finish)
                        && finish > i.source_ms
                        && i.facility_update.is_none_or(|id| id == facility)
                    {
                        self.jobs.insert(Job {
                            finish,
                            facility,
                            sheet: row.key,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn seconds(&self, now: i64) -> Option<i64> {
        let next = self.jobs.iter().find(|j| j.finish > now)?;
        Some((next.finish - now + 999) / 1000)
    }

    // Claim before checking channels. Quiet hours and unavailable channels
    // consume the reminder too. A replayed snapshot cannot cause a late burst.
    pub(crate) fn take_due(&mut self, now: i64) -> Option<Ticket> {
        let source = self.source?;
        self.warned.retain(|(j, _)| j.finish > now);
        let (_, owner) = self.owner.as_ref()?;
        self.jobs.retain(|j| j.finish > now);
        // All jobs already in the lead window share the same quiet-hours
        // decision and one notification, even at the minute boundary.
        let mut jobs = Vec::new();
        for &job in self.jobs.iter().take_while(|j| j.finish - now <= LEAD_MS) {
            if self.warned.insert((job, owner.clone())) {
                jobs.push(job);
            }
        }
        (!jobs.is_empty()).then_some(Ticket {
            source,
            epoch: self.epoch,
            jobs,
        })
    }
    pub(crate) fn valid(&self, t: &Ticket, now: i64) -> bool {
        self.source == Some(t.source)
            && self.epoch == t.epoch
            && t.jobs
                .iter()
                .any(|job| self.jobs.contains(job) && (1..=LEAD_MS).contains(&(job.finish - now)))
    }
}
#[cfg(test)]
mod tests {
    use super::super::{Meter, SourceKey};
    use mmk_proto::v1::{
        self, configure::Source, event::Body as Event, fact::Body, personal_progress::Entry,
    };
    const NOW: i64 = 1_800_000_000_000;

    fn meter(live: bool) -> Meter {
        let mut m = Meter::default();
        m.observed = true;
        m.configured(
            1,
            &v1::Configure {
                client: Some(v1::Client {
                    region: v1::Region::Tw as i32,
                    ..Default::default()
                }),
                source: Some(if live {
                    Source::Live(Default::default())
                } else {
                    Source::Recording(Default::default())
                }),
                ..Default::default()
            },
        );
        start(&mut m, 1);
        m
    }
    fn start(m: &mut Meter, n: u64) {
        m.observe(
            1,
            &v1::Event {
                body: Some(Event::SourceStarted(v1::SourceStarted {
                    source_generation: n,
                })),
            },
        );
    }
    fn actor(id: u64) -> Body {
        Body::Entity(v1::Entity {
            instance_id: id,
            character_id: Some("owner".into()),
            is_local: Some(true),
            action: v1::EntityAction::Upsert as i32,
            kind: v1::EntityKind::Player as i32,
            ..Default::default()
        })
    }
    fn full() -> v1::InventorySnapshot {
        v1::InventorySnapshot {
            instance_id: 1,
            live_capture: true,
            character_id: "owner".into(),
            source_ms: NOW,
            progress: Some(v1::PersonalProgress {
                work: vec![
                    Entry {
                        key: 11,
                        count: Some(2),
                        finish_ms: Some(NOW + 61000),
                        ..Default::default()
                    },
                    Entry {
                        key: 12,
                        count: Some(3),
                        finish_ms: Some(NOW + 120000),
                        ..Default::default()
                    },
                    Entry {
                        key: 13,
                        count: Some(4),
                        finish_ms: Some(NOW),
                        ..Default::default()
                    },
                    Entry {
                        key: 14,
                        count: Some(5),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    fn send(m: &mut Meter, source: u64, body: Body) {
        m.observe(
            1,
            &v1::Event {
                body: Some(Event::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        source_generation: source,
                        region: v1::Region::Tw as i32,
                        body: Some(body),
                        ..Default::default()
                    }],
                })),
            },
        );
    }
    fn seed(m: &mut Meter, source: u64) {
        send(m, source, actor(1));
        send(m, source, Body::Inventory(full()));
    }
    #[test]
    fn live_work_once_per_generation_and_only_before_finish() {
        let mut m = meter(true);
        seed(&mut m, 1);
        assert_eq!(m.work.seconds(NOW + 1), Some(61));
        assert!(m.work.take_due(NOW + 999).is_none());
        let ticket = m.work.take_due(NOW + 1000).unwrap();
        seed(&mut m, 1);
        assert!(m.work.valid(&ticket, NOW + 1001));
        assert!(m.work.take_due(NOW + 1001).is_none());
        start(&mut m, 2);
        seed(&mut m, 1);
        assert!(m.work.seconds(NOW).is_none());
        seed(&mut m, 2);
        assert!(!m.work.valid(&ticket, NOW + 1001));
        assert!(m.work.take_due(NOW + 1001).is_some());
        assert!(m.work.take_due(NOW + 120000).is_none());
    }
    #[test]
    fn item_updates_leave_the_live_work_queue_intact() {
        let mut m = meter(true);
        seed(&mut m, 1);
        send(&mut m, 1, Body::Inventory(v1::InventorySnapshot {
            item_update: Some(Default::default()),
            progress: None,
            ..full()
        }));
        assert_eq!(m.work.seconds(NOW + 1), Some(61));
    }
    #[test]
    fn mission_updates_leave_the_live_work_queue_intact() {
        let mut m = meter(true);
        seed(&mut m, 1);
        send(
            &mut m,
            1,
            Body::Inventory(v1::InventorySnapshot {
                mission_update: true,
                source_ms: NOW + 1,
                progress: Some(Default::default()),
                ..full()
            }),
        );
        assert_eq!(m.work.seconds(NOW + 1), Some(61));
        assert!(m.work.take_due(NOW + 1000).is_some());
    }
    #[test]
    fn facility_cancellation_retires_the_notice_and_stale_full_cannot_revive_it() {
        let mut m = meter(true);
        seed(&mut m, 1);
        let ticket = m.work.take_due(NOW + 1000).unwrap();
        send(
            &mut m,
            1,
            Body::Inventory(v1::InventorySnapshot {
                facility_update: Some(2),
                source_ms: NOW + 1,
                progress: Some(Default::default()),
                ..full()
            }),
        );
        send(&mut m, 1, Body::Inventory(full()));
        assert!(!m.work.valid(&ticket, NOW + 1002));
        assert_eq!(m.work.seconds(NOW), Some(120));
        assert!(m.work.take_due(NOW + 1002).is_none());
        assert!(m.work.take_due(NOW + 60000).is_some());
    }
    #[test]
    fn recording_nonlocal_and_unconfirmed_work_stay_silent() {
        let mut m = meter(false);
        seed(&mut m, 1);
        assert!(m.work.take_due(NOW + 1000).is_none());
        let mut m = meter(true);
        send(&mut m, 1, Body::Inventory(full()));
        send(&mut m, 1, actor(1));
        for inv in [
            v1::InventorySnapshot {
                live_capture: false,
                ..full()
            },
            v1::InventorySnapshot {
                character_id: "other".into(),
                ..full()
            },
            v1::InventorySnapshot {
                instance_id: 2,
                ..full()
            },
            v1::InventorySnapshot {
                facility_update: Some(2),
                ..full()
            },
        ] {
            send(&mut m, 1, Body::Inventory(inv));
            assert!(m.work.take_due(NOW + 1000).is_none());
        }
    }
    #[test]
    fn quiet_boundary_consumes_all_simultaneously_due_jobs() {
        use crate::desktop::reminders::dispatch;
        use crate::meter::{field_recording::Desktop, query::CombatReader};
        use std::sync::{Arc, Mutex};
        let prefs = Desktop {
            in_app: true,
            windows: true,
            on_overlay: true,
            overlay: true,
            quiet: true,
            ..Default::default()
        };
        let mut m = meter(true);
        seed(&mut m, 1);
        let reader = CombatReader::new(Arc::new(Mutex::new(m)));
        assert!(dispatch(&reader, prefs, 419, || NOW + 60000, |_| panic!("quiet")).is_none());
        assert!(
            dispatch(
                &reader,
                prefs,
                420,
                || NOW + 60150,
                |_| panic!("late batch retry")
            )
            .is_none()
        );
    }
    #[test]
    fn midnight_quiet_is_consumed_and_each_selected_channel_submits_once() {
        use crate::desktop::notification::Outcome;
        use crate::desktop::reminders::dispatch;
        use crate::meter::{field_recording::Desktop, query::CombatReader};
        use std::sync::{Arc, Mutex};
        let prefs = Desktop {
            in_app: true,
            windows: true,
            on_overlay: true,
            overlay: true,
            quiet: true,
            ..Default::default()
        };
        let mut m = meter(true);
        seed(&mut m, 1);
        let meter = Arc::new(Mutex::new(m));
        let reader = CombatReader::new(meter.clone());
        assert!(dispatch(&reader, prefs, 0, || NOW + 1000, |_| panic!("quiet")).is_none());
        assert!(dispatch(&reader, prefs, 420, || NOW + 1001, |_| panic!("late retry")).is_none());
        let mut count = 0;
        let routed = dispatch(
            &reader,
            prefs,
            420,
            || NOW + 60001,
            |_| {
                count += 1;
                Outcome::Submitted
            },
        );
        assert!(routed.is_some());
        assert_eq!(count, 3);
        assert!(dispatch(&reader, prefs, 420, || NOW + 60002, |_| panic!("duplicate")).is_none());
        let mut m = meter.lock().unwrap();
        start(&mut m, 2);
        seed(&mut m, 2);
        drop(m);
        count = 0;
        let _ = dispatch(
            &reader,
            prefs,
            420,
            || NOW + 1000,
            |_| {
                count += 1;
                meter.lock().unwrap().stop(SourceKey {
                    process: 1,
                    source: 2,
                });
                Outcome::Submitted
            },
        );
        assert_eq!(count, 1);
    }

    #[test]
    fn shutdown_loss_reset_or_actor_change_invalidates_work() {
        let key = SourceKey {
            process: 1,
            source: 1,
        };
        for case in 0..6 {
            let mut m = meter(true);
            seed(&mut m, 1);
            let t = m.work.take_due(NOW + 1000).unwrap();
            match case {
                0 => m.stop(key),
                1 => m.lost(key),
                2 => m.process_ended(1),
                3 => send(&mut m, 1, actor(2)),
                4 => m.observe(
                    1,
                    &v1::Event {
                        body: Some(Event::CoreReset(Default::default())),
                    },
                ),
                _ => m.pong(
                    1,
                    &v1::Status {
                        state: v1::CaptureState::Idle as i32,
                        ..Default::default()
                    },
                ),
            }
            assert!(!m.work.valid(&t, NOW + 1001));
            assert!(m.work.seconds(NOW).is_none());
        }
    }
}
