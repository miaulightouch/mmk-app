//! Ephemeral personal timers. Never included in a combat session or archive.
use super::SourceKey;
use mmk_proto::v1::{self, fact::Body};
use std::collections::BTreeSet;
use v1::personal_progress::Entry;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Notice {
    Work,
    Daily,
    Weekly,
    Quest,
}

#[derive(Default)]
struct Reset {
    at: Option<i64>,
    // When the old deadline passes, rows may arrive before the new
    // deadline. They cannot become a job while at is None.
    previous: Option<i64>,
    pending: BTreeSet<i64>,
}

impl Reset {
    fn update(&mut self, now: i64, at: Option<i64>, period: i64, rows: &[Entry]) {
        if self.at.is_some_and(|t| t <= now) {
            self.previous = self.at.take();
            self.pending.clear();
        }
        if self.previous.is_some_and(|old| now >= old + period) {
            *self = Self::default();
        }
        if let Some(t) = at {
            // Never infer the next deadline. Only an explicit consecutive
            // reset can confirm rows observed after the previous boundary.
            let consecutive = self.previous.take().is_some_and(|old| t == old + period);
            let valid =
                (946684800000..4102444800000).contains(&t) && (1..=period).contains(&(t - now));
            if !valid || (!consecutive && self.at != Some(t)) {
                self.pending.clear();
            }
            self.at = valid.then_some(t);
        }
        if self.at.is_some() || self.previous.is_some_and(|old| now > old) {
            for row in rows {
                if row.claimed == Some(false) {
                    self.pending.insert(row.key);
                } else {
                    self.pending.remove(&row.key);
                }
            }
        }
    }

    fn job(&self, notice: Notice) -> Option<Job> {
        let finish = self.at?;
        (!self.pending.is_empty()).then_some(Job {
            finish,
            kind: Kind::Reset(notice),
        })
    }
}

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
    kind: Kind,
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Kind {
    Processing { facility: i64, sheet: i64 },
    Reset(Notice),
    Quest(u64),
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
    daily: Reset,
    weekly: Reset,
    active_quests: Option<BTreeSet<u64>>,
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
        self.active_quests = None;
        self.epoch += 1;
        self.last = None;
        self.daily = Reset::default();
        self.weekly = Reset::default();
        self.jobs.clear();
    }

    fn schedule_quest(&mut self, id: u64, row: &Entry, source_ms: i64) {
        if row.claimed == Some(false)
            && let Some(finish) = row.time_raw
            && (946684800000..4102444800000).contains(&finish)
            && finish > source_ms
        {
            self.jobs.insert(Job {
                finish,
                kind: Kind::Quest(id),
            });
        }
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
                if f.source_zone.is_some()
                    && let (Some((id, owner)), Some((next_id, updated))) = (&mut self.owner, &next)
                    && id == next_id
                    && owner.character == updated.character
                    && owner.region == updated.region
                    && owner.account.is_none()
                    && updated.account.is_some()
                {
                    let claimed = self
                        .warned
                        .iter()
                        .filter(|(_, prior)| prior == owner)
                        .map(|(job, _)| (*job, updated.clone()))
                        .collect::<Vec<_>>();
                    self.warned.extend(claimed);
                    owner.account = updated.account.clone();
                }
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
                    || i.source_ms <= 0
                    || self.last.is_some_and(|ms| ms > i.source_ms)
                {
                    return;
                }
                if let Some(update) = &i.quest_update {
                    use v1::quest_update::Change;
                    let Some(active) = &mut self.active_quests else {
                        return;
                    };
                    let (id, row) = match &update.change {
                        Some(Change::Add(row)) => {
                            let Some(id) = row.quest_instance else { return };
                            active.insert(id);
                            (id, Some(row))
                        }
                        Some(Change::Update(row)) => {
                            let Some(id) = row.quest_instance else { return };
                            if !active.contains(&id) {
                                // Keep a delayed add from reviving a newer, unknown claim.
                                self.last = Some(i.source_ms);
                                return;
                            };
                            (id, Some(row))
                        }
                        Some(Change::Remove(id)) => {
                            active.remove(id);
                            (*id, None)
                        }
                        None => return,
                    };
                    self.last = Some(i.source_ms);
                    self.jobs.retain(|j| j.kind != Kind::Quest(id));
                    if let Some(row) = row {
                        self.schedule_quest(id, row, i.source_ms);
                    }
                    return;
                }
                // Match the character view's snapshot clock. Other inventory
                // changes advance it without seeding or replacing timers.
                if i.item_update.is_some() || i.shop_update {
                    if self.last.is_some()
                        && (i.item_update.as_ref().is_some_and(|u| u.change.is_some())
                            || (i.shop_update && i.progress.is_some()))
                    {
                        self.last = Some(i.source_ms);
                    }
                    return;
                }
                if (i.mission_update || i.facility_update.is_some())
                    && (self.last.is_none() || i.progress.is_none())
                {
                    return;
                }
                self.last = Some(i.source_ms);
                if let Some(facility) = i.facility_update {
                    self.jobs.retain(|j| !matches!(j.kind, Kind::Processing { facility: id, .. } if id == facility));
                } else {
                    if i.mission_update {
                        self.jobs.retain(|j| !matches!(j.kind, Kind::Reset(_)));
                    } else {
                        self.jobs.clear();
                        self.active_quests = None;
                        self.daily = Reset::default();
                        self.weekly = Reset::default();
                    }
                    let Some(p) = &i.progress else { return };
                    const DAY: i64 = 86_400_000;
                    self.daily.update(i.source_ms, p.daily_reset, DAY, &p.daily);
                    self.weekly
                        .update(i.source_ms, p.account_reset, 7 * DAY, &p.weekly);
                    self.jobs.extend(self.daily.job(Notice::Daily));
                    self.jobs.extend(self.weekly.job(Notice::Weekly));
                    if i.mission_update {
                        return;
                    }
                    if p.quests_ready {
                        let mut active = BTreeSet::new();
                        for row in &p.quests {
                            if let Some(id) = row.quest_instance {
                                active.insert(id);
                                self.schedule_quest(id, row, i.source_ms);
                            }
                        }
                        self.active_quests = Some(active);
                    }
                }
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
                            kind: Kind::Processing {
                                facility,
                                sheet: row.key,
                            },
                        });
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn seconds(&self, now: i64) -> Option<i64> {
        let next = self
            .jobs
            .iter()
            .find(|j| j.finish > now && matches!(j.kind, Kind::Processing { .. }))?;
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
        !self.notices(t, now).is_empty()
    }

    pub(crate) fn notices(&self, t: &Ticket, now: i64) -> BTreeSet<Notice> {
        if self.source != Some(t.source) || self.epoch != t.epoch {
            return BTreeSet::new();
        }
        t.jobs
            .iter()
            .filter(|job| self.jobs.contains(job) && (1..=LEAD_MS).contains(&(job.finish - now)))
            .map(|job| match job.kind {
                Kind::Processing { .. } => Notice::Work,
                Kind::Reset(notice) => notice,
                Kind::Quest(_) => Notice::Quest,
            })
            .collect()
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
    fn quest(id: u64, due: i64) -> Entry {
        Entry {
            quest_instance: Some(id),
            key: 9,
            time_raw: Some(NOW + due),
            claimed: Some(false),
            ..Default::default()
        }
    }
    fn quests(rows: Vec<Entry>) -> v1::InventorySnapshot {
        v1::InventorySnapshot {
            progress: Some(v1::PersonalProgress {
                quests_ready: true,
                quests: rows,
                ..Default::default()
            }),
            ..full()
        }
    }
    fn delta(change: v1::quest_update::Change) -> v1::InventorySnapshot {
        v1::InventorySnapshot {
            quest_update: Some(v1::QuestUpdate {
                change: Some(change),
            }),
            progress: None,
            source_ms: NOW + 1,
            ..full()
        }
    }
    #[test]
    fn unknown_quest_update_excludes_a_stale_add() {
        use v1::quest_update::Change::*;
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, Body::Inventory(quests(vec![])));
        let mut claim = delta(Update(Entry {
            claimed: Some(true),
            ..quest(1, 60000)
        }));
        claim.source_ms += 1;
        send(&mut m, 1, Body::Inventory(claim));
        send(&mut m, 1, Body::Inventory(delta(Add(quest(1, 60000)))));
        assert!(m.work.take_due(NOW + 3).is_none());
    }

    #[test]
    fn quest_expiry_tracks_each_instance_and_revokes_changed_deadlines() {
        use v1::quest_update::Change::*;
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        let add = delta(Add(quest(1, 61000)));
        send(&mut m, 1, Body::Inventory(add.clone()));
        assert!(m.work.take_due(NOW + 1000).is_none());
        send(&mut m, 1, Body::Inventory(quests(vec![quest(2, 61000)])));
        send(&mut m, 1, Body::Inventory(add));
        assert!(m.work.take_due(NOW + 999).is_none());
        let t = m.work.take_due(NOW + 1000).expect("two expiring quests");
        assert_eq!(t.jobs.len(), 2);
        assert!(m.work.take_due(NOW + 1001).is_none());
        send(&mut m, 1, Body::Inventory(delta(Remove(1))));
        assert!(m.work.valid(&t, NOW + 1002));
        let later = delta(Update(quest(2, 65000)));
        send(&mut m, 1, Body::Inventory(later.clone()));
        assert!(!m.work.valid(&t, NOW + 1002));
        send(&mut m, 1, Body::Inventory(delta(Update(quest(1, 63000)))));
        assert!(m.work.take_due(NOW + 4999).is_none());
        let next = m.work.take_due(NOW + 5000).unwrap();
        send(&mut m, 1, Body::Inventory(later));
        assert!(m.work.take_due(NOW + 5001).is_none());
        assert!(!m.work.valid(&next, NOW + 65000));
        send(
            &mut m,
            1,
            Body::Inventory(delta(Update(Entry {
                claimed: Some(true),
                ..quest(2, 65000)
            }))),
        );
        assert!(!m.work.valid(&next, NOW + 5002));
    }

    #[test]
    fn quest_expiry_needs_live_valid_unclaimed_baseline_and_current_owner() {
        for live in [true, false] {
            let mut m = meter(live);
            send(&mut m, 1, actor(1));
            send(
                &mut m,
                1,
                Body::Inventory(quests(vec![
                    quest(1, 0),
                    Entry {
                        claimed: None,
                        ..quest(2, 1)
                    },
                    Entry {
                        claimed: Some(true),
                        ..quest(3, 1)
                    },
                    Entry {
                        time_raw: None,
                        ..quest(4, 1)
                    },
                    Entry {
                        quest_instance: None,
                        ..quest(5, 1)
                    },
                ])),
            );
            assert!(m.work.take_due(NOW).is_none());
            let base = quests(vec![quest(1, 60000)]);
            send(&mut m, 1, Body::Inventory(base));
            let t = m.work.take_due(NOW);
            if !live {
                assert!(t.is_none());
                continue;
            }
            let t = t.unwrap();
            send(&mut m, 1, Body::Inventory(quests(vec![])));
            assert!(!m.work.valid(&t, NOW));
            send(&mut m, 1, Body::Inventory(quests(vec![quest(2, 60000)])));
            let t = m.work.take_due(NOW).unwrap();
            send(&mut m, 1, actor(2));
            assert!(!m.work.valid(&t, NOW));
            start(&mut m, 2);
            assert!(!m.work.valid(&t, NOW));
        }
    }

    #[test]
    fn late_confirmation_never_repeats_warned_jobs() {
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, Body::Inventory(missions()));
        assert!(m.work.take_due(NOW + 1000).is_some());
        m.observe(
            1,
            &v1::Event {
                body: Some(Event::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        source_generation: 1,
                        source_zone: Some(1),
                        region: v1::Region::Tw as i32,
                        account_id: Some("synthetic".into()),
                        body: Some(actor(1)),
                        ..Default::default()
                    }],
                })),
            },
        );
        assert!(m.work.take_due(NOW + 1001).is_none());
    }
    #[test]
    fn late_confirmation_preserves_reminders() {
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, Body::Inventory(missions()));
        m.observe(
            1,
            &v1::Event {
                body: Some(Event::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        source_generation: 1,
                        source_zone: Some(1),
                        region: v1::Region::Tw as i32,
                        account_id: Some("synthetic".into()),
                        body: Some(actor(1)),
                        ..Default::default()
                    }],
                })),
            },
        );
        assert!(m.work.take_due(NOW + 1000).is_some());
    }
    #[test]
    fn daily_and_weekly_reset_independently_with_claim_cancellation() {
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, Body::Inventory(missions()));
        assert_eq!(m.work.seconds(NOW), None);
        assert!(m.work.take_due(NOW + 999).is_none());
        let daily = m.work.take_due(NOW + 1000).expect("daily reset");
        assert!(m.work.valid(&daily, NOW + 1000));
        assert!(!m.work.valid(&daily, NOW + 61000));
        send(&mut m, 1, Body::Inventory(missions()));
        assert!(m.work.take_due(NOW + 1001).is_none());
        let mut claim = missions();
        claim.source_ms += 2;
        claim.mission_update = true;
        claim.progress = Some(v1::PersonalProgress {
            daily: vec![Entry {
                key: 1,
                claimed: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        });
        send(&mut m, 1, Body::Inventory(claim));
        send(&mut m, 1, Body::Inventory(missions()));
        assert!(!m.work.valid(&daily, NOW + 1002));
        let weekly = m.work.take_due(NOW + 60000).expect("weekly reset");
        assert!(m.work.valid(&weekly, NOW + 60000));
        start(&mut m, 2);
        assert!(!m.work.valid(&weekly, NOW + 60001));
        assert!(m.work.take_due(NOW + 60001).is_none());
    }

    fn missions() -> v1::InventorySnapshot {
        let pending = Entry {
            key: 1,
            claimed: Some(false),
            ..Default::default()
        };
        v1::InventorySnapshot {
            progress: Some(v1::PersonalProgress {
                daily_reset: Some(NOW + 61000),
                account_reset: Some(NOW + 120000),
                daily: vec![
                    pending.clone(),
                    Entry {
                        key: 2,
                        ..Default::default()
                    },
                ],
                weekly: vec![pending],
                ..Default::default()
            }),
            ..full()
        }
    }

    #[test]
    fn reset_time_alone_cannot_carry_unclaimed_rows_into_a_new_cycle() {
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, Body::Inventory(missions()));
        let mut change = missions();
        change.source_ms += 130000;
        change.mission_update = true;
        change.progress = Some(v1::PersonalProgress {
            daily_reset: Some(NOW + 180000),
            ..Default::default()
        });
        send(&mut m, 1, Body::Inventory(change.clone()));
        assert!(m.work.take_due(NOW + 130000).is_none());
        change.progress = Some(v1::PersonalProgress {
            daily: vec![Entry {
                key: 3,
                claimed: Some(false),
                ..Default::default()
            }],
            ..Default::default()
        });
        send(&mut m, 1, Body::Inventory(change));
        assert!(m.work.take_due(NOW + 130001).is_some());
        assert!(m.work.take_due(NOW + 180000).is_none());
    }

    #[test]
    fn rows_between_verified_boundaries_require_the_matching_next_reset() {
        use super::Notice::{Daily, Weekly};
        for (weekly, old, period, kind) in [
            (false, NOW + 61_000, 86_400_000, Daily),
            (true, NOW + 120_000, 604_800_000, Weekly),
        ] {
            let mut m = meter(true);
            send(&mut m, 1, actor(1));
            send(&mut m, 1, Body::Inventory(missions()));
            let change = |ms, reset, row: Option<Entry>| {
                let mut p = v1::PersonalProgress::default();
                if weekly {
                    p.account_reset = reset;
                    p.weekly.extend(row);
                } else {
                    p.daily_reset = reset;
                    p.daily.extend(row);
                }
                Body::Inventory(v1::InventorySnapshot {
                    source_ms: ms,
                    mission_update: true,
                    progress: Some(p),
                    ..missions()
                })
            };
            let row = Entry {
                key: 3,
                claimed: Some(false),
                ..Default::default()
            };
            let next = old + period;
            send(&mut m, 1, change(old + 1, None, Some(row.clone())));
            assert!(m.work.take_due(next - 60_000).is_none());
            send(&mut m, 1, change(old + 2, Some(next), None));
            let ticket = m
                .work
                .take_due(next - 60_000)
                .expect("fresh row before reset info");
            assert_eq!(m.work.notices(&ticket, next - 60_000), [kind].into());
            send(&mut m, 1, change(old + 2, Some(next), None));
            assert!(m.work.take_due(next - 1).is_none());
            let claim = Entry {
                claimed: Some(true),
                ..row
            };
            send(&mut m, 1, change(old + 3, None, Some(claim)));
            assert!(!m.work.valid(&ticket, next - 1));
        }
    }

    #[test]
    fn no_reset_without_both_boundaries_or_after_claim_while_waiting() {
        let old = NOW + 61_000;
        for (deadline, row_ms, next, claim) in [
            (None, old + 1, old + 86_400_000, false),
            (Some(old), old - 1, old + 86_400_000, false),
            (Some(old), old, old + 86_400_000, false),
            (Some(old), old + 1, old + 85_000_000, false),
            (Some(old), old + 1, old + 86_400_000, true),
        ] {
            let mut m = meter(true);
            send(&mut m, 1, actor(1));
            let mut snapshot = missions();
            snapshot.progress.as_mut().unwrap().daily_reset = deadline;
            send(&mut m, 1, Body::Inventory(snapshot));
            for claimed in [false, claim] {
                send(
                    &mut m,
                    1,
                    Body::Inventory(v1::InventorySnapshot {
                        source_ms: row_ms,
                        mission_update: true,
                        progress: Some(v1::PersonalProgress {
                            daily: vec![Entry {
                                key: 3,
                                claimed: Some(claimed),
                                ..Default::default()
                            }],
                            ..Default::default()
                        }),
                        ..missions()
                    }),
                );
            }
            send(
                &mut m,
                1,
                Body::Inventory(v1::InventorySnapshot {
                    source_ms: old + 2,
                    mission_update: true,
                    progress: Some(v1::PersonalProgress {
                        daily_reset: Some(next),
                        ..Default::default()
                    }),
                    ..missions()
                }),
            );
            assert!(m.work.take_due(next - 1).is_none());
        }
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
        send(
            &mut m,
            1,
            Body::Inventory(v1::InventorySnapshot {
                item_update: Some(Default::default()),
                progress: None,
                ..full()
            }),
        );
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
    fn simultaneous_missions_are_rechecked_between_channels_and_quiet_is_final() {
        use super::Notice::{Daily, Quest, Weekly};
        let combined = || {
            let mut s = missions();
            let p = s.progress.as_mut().unwrap();
            p.quests_ready = true;
            p.quests.push(quest(1, 120000));
            Body::Inventory(s)
        };
        use crate::desktop::{notification::Outcome, reminders::dispatch};
        use crate::meter::{field_recording::Desktop, query::CombatReader};
        use std::sync::{Arc, Mutex};
        let prefs = Desktop {
            in_app: true,
            windows: true,
            mobile: true,
            on_overlay: true,
            overlay: true,
            quiet: true,
            ..Default::default()
        };
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, combined());
        let meter = Arc::new(Mutex::new(m));
        let reader = CombatReader::new(meter.clone());
        let mut count = 0;
        let _ = dispatch(
            &reader,
            prefs,
            420,
            || NOW + 60000,
            |(_, _, notices)| {
                if count == 0 {
                    assert_eq!(*notices, [Daily, Weekly, Quest].into());
                    let mut claim = missions();
                    claim.mission_update = true;
                    claim.source_ms += 1;
                    claim.progress = Some(v1::PersonalProgress {
                        weekly: vec![Entry {
                            key: 1,
                            claimed: Some(true),
                            ..Default::default()
                        }],
                        ..Default::default()
                    });
                    send(&mut meter.lock().unwrap(), 1, Body::Inventory(claim));
                } else {
                    assert_eq!(*notices, [Daily, Quest].into());
                }
                count += 1;
                Outcome::Submitted
            },
        );
        assert_eq!(count, 4);
        let mut m = meter.lock().unwrap();
        start(&mut m, 2);
        send(&mut m, 2, actor(1));
        send(&mut m, 2, combined());
        drop(m);
        for minute in [419, 420] {
            assert!(
                dispatch(
                    &reader,
                    prefs,
                    minute,
                    || NOW + 60000,
                    |_| panic!("quiet or late")
                )
                .is_none()
            );
        }
    }

    #[test]
    fn unconfirmed_or_out_of_range_mission_deadlines_stay_silent() {
        for mut snapshot in [
            v1::InventorySnapshot {
                live_capture: false,
                ..missions()
            },
            v1::InventorySnapshot {
                instance_id: 2,
                ..missions()
            },
            v1::InventorySnapshot {
                mission_update: true,
                ..missions()
            },
            missions(),
        ] {
            let mut m = meter(true);
            send(&mut m, 1, actor(1));
            if snapshot.live_capture && snapshot.instance_id == 1 && !snapshot.mission_update {
                let p = snapshot.progress.as_mut().unwrap();
                p.daily_reset = Some(NOW + 86_400_001);
                p.account_reset = Some(NOW + 604_800_001);
            }
            send(&mut m, 1, Body::Inventory(snapshot));
            for offset in [1000, 60000, 86_400_000, 604_800_000] {
                assert!(m.work.take_due(NOW + offset).is_none());
            }
        }
        let mut m = meter(false);
        send(&mut m, 1, actor(1));
        send(&mut m, 1, Body::Inventory(missions()));
        assert!(m.work.take_due(NOW + 60000).is_none());
    }

    #[test]
    fn newer_inventory_delta_blocks_stale_missions_but_never_seeds_a_snapshot() {
        for shop in [true, false] {
            let mut m = meter(true);
            send(&mut m, 1, actor(1));
            let delta = v1::InventorySnapshot {
                shop_update: shop,
                item_update: (!shop).then(|| v1::ItemUpdate {
                    change: Some(v1::item_update::Change::Remove(12)),
                }),
                source_ms: NOW + 2,
                progress: shop.then(Default::default),
                ..missions()
            };
            send(&mut m, 1, Body::Inventory(delta.clone()));
            assert!(m.work.last.is_none());
            let mut base = missions();
            base.details = Some(Default::default());
            base.progress.as_mut().unwrap().daily[0].claimed = Some(true);
            send(&mut m, 1, Body::Inventory(base));
            send(&mut m, 1, Body::Inventory(delta));
            for mission_update in [false, true] {
                let old = v1::InventorySnapshot {
                    source_ms: NOW + 1,
                    mission_update,
                    ..missions()
                };
                send(&mut m, 1, Body::Inventory(old));
                assert!(m.work.take_due(NOW + 1000).is_none());
            }
            assert!(m.work.take_due(NOW + 60000).is_some());
        }
    }

    #[test]
    fn early_reset_change_requires_fresh_rows_and_preserves_other_timers() {
        use super::Notice::{Daily, Weekly, Work};
        let mut m = meter(true);
        send(&mut m, 1, actor(1));
        let mut snapshot = missions();
        snapshot.progress.as_mut().unwrap().work = full().progress.unwrap().work;
        send(&mut m, 1, Body::Inventory(snapshot));
        let ticket = m.work.take_due(NOW + 60000).unwrap();
        assert_eq!(
            m.work.notices(&ticket, NOW + 60000),
            [Work, Daily, Weekly].into()
        );
        assert_eq!(m.work.notices(&ticket, NOW + 61000), [Work, Weekly].into());
        let change = v1::InventorySnapshot {
            source_ms: NOW + 60001,
            mission_update: true,
            progress: Some(v1::PersonalProgress {
                daily_reset: Some(NOW + 90000),
                ..Default::default()
            }),
            ..missions()
        };
        send(&mut m, 1, Body::Inventory(change));
        assert_eq!(m.work.notices(&ticket, NOW + 60001), [Work, Weekly].into());
        assert!(m.work.take_due(NOW + 60001).is_none());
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
