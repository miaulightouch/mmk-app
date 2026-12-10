//! One fight's numbers.

use crate::{Roster, TICK};
use mmk_proto::v1;
use std::collections::HashMap;
use std::sync::Arc;

/// Skill uses kept per entity and fight.
pub const MAX_CASTS: usize = 4000;
/// Hits on a broken target closer than this (seconds) belong to one break.
const BREAK_GAP: f64 = 3.0;
/// Breaks kept per fight.
pub const MAX_BREAKS: usize = 500;

/// Hit flag: critical.
const CRITICAL: u64 = 1 << v1::HitMark::Critical as u64;
/// Hit flags: the sub-stat procs 強擊, 連擊 and 追擊 (the client's UI name for DoubleHit).
const POWERFUL: u64 = 1 << v1::HitMark::Powerful as u64;
const RAPID: u64 = 1 << v1::HitMark::Rapid as u64;
const DOUBLE: u64 = 1 << v1::HitMark::DoubleHit as u64;
/// Hit flags: the target is broken, or this hit broke it.
const ON_BREAK: u64 = 1 << v1::HitMark::OnBroken as u64 | 1 << v1::HitMark::Break as u64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillStats {
    pub total: u64,
    pub hits: u32,
    pub crits: u32,
    /// Hits with the 強擊, 連擊 and 追擊 flag.
    pub powerful: u32,
    pub rapid: u32,
    pub double: u32,
    pub max: u64,
    /// (timeline slot, damage, hits, critical hits) for each `TICK` this skill hit in, in time order.
    pub slots: Vec<(u32, u64, u16, u16)>,
}

impl SkillStats {
    fn add(&mut self, amount: u64, flags: u64, slot: u32) {
        let crit = flags & CRITICAL != 0;
        self.total += amount;
        self.hits += 1;
        self.crits += crit as u32;
        self.powerful += (flags & POWERFUL != 0) as u32;
        self.rapid += (flags & RAPID != 0) as u32;
        self.double += (flags & DOUBLE != 0) as u32;
        self.max = self.max.max(amount);
        let i = self.slots.iter().rposition(|s| s.0 <= slot);
        match i {
            Some(i) if self.slots[i].0 == slot => {
                let s = &mut self.slots[i];
                *s = (
                    slot,
                    s.1 + amount,
                    s.2.saturating_add(1),
                    s.3.saturating_add(crit as u16),
                );
            }
            _ => self
                .slots
                .insert(i.map_or(0, |i| i + 1), (slot, amount, 1, crit as u16)),
        }
    }

    /// Take back a hit added with `add` (it turned out to be of another skill). Leaves `max` as is.
    fn remove(&mut self, amount: u64, flags: u64, slot: u32) {
        let crit = flags & CRITICAL != 0;
        self.total -= amount;
        self.hits -= 1;
        self.crits -= crit as u32;
        self.powerful -= (flags & POWERFUL != 0) as u32;
        self.rapid -= (flags & RAPID != 0) as u32;
        self.double -= (flags & DOUBLE != 0) as u32;
        if let Some(i) = self.slots.iter().rposition(|s| s.0 == slot) {
            let s = &mut self.slots[i];
            *s = (
                slot,
                s.1 - amount,
                s.2.saturating_sub(1),
                s.3.saturating_sub(crit as u16),
            );
            if s.2 == 0 {
                self.slots.remove(i);
            }
        }
    }

    fn merge(&mut self, o: SkillStats) {
        self.total += o.total;
        self.hits += o.hits;
        self.crits += o.crits;
        self.powerful += o.powerful;
        self.rapid += o.rapid;
        self.double += o.double;
        self.max = self.max.max(o.max);
        for (slot, amount, hits, crits) in o.slots {
            match self.slots.binary_search_by_key(&slot, |s| s.0) {
                Ok(i) => {
                    let s = &mut self.slots[i];
                    *s = (
                        slot,
                        s.1 + amount,
                        s.2.saturating_add(hits),
                        s.3.saturating_add(crits),
                    );
                }
                Err(i) => self.slots.insert(i, (slot, amount, hits, crits)),
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActorStats {
    pub total: u64,
    pub hits: u32,
    pub crits: u32,
    /// Hits with the 強擊, the 連擊 and the 追擊 flag.
    pub powerful: u32,
    pub rapid: u32,
    pub double: u32,
    pub max_hit: u64,
    pub first_ts: f64,
    pub last_ts: f64,
    /// Keyed by skill id; 0 = not known.
    pub skills: HashMap<u32, SkillStats>,
    /// Damage dealt per target entity.
    pub targets: HashMap<u64, u64>,
    /// Damage per `TICK` since the fight start.
    pub timeline: Vec<u64>,
    /// (hits, critical hits) per `TICK`, like `timeline`.
    pub hit_timeline: Vec<(u16, u16)>,
}

fn bump(tl: &mut Vec<u64>, slot: usize, amount: u64) {
    if tl.len() <= slot {
        tl.resize(slot + 1, 0);
    }
    tl[slot] += amount;
}

impl ActorStats {
    fn merge(&mut self, o: ActorStats) {
        self.total += o.total;
        self.hits += o.hits;
        self.crits += o.crits;
        self.powerful += o.powerful;
        self.rapid += o.rapid;
        self.double += o.double;
        self.max_hit = self.max_hit.max(o.max_hit);
        self.first_ts = self.first_ts.min(o.first_ts);
        self.last_ts = self.last_ts.max(o.last_ts);
        for (k, s) in o.skills {
            self.skills.entry(k).or_default().merge(s);
        }
        for (k, v) in o.targets {
            *self.targets.entry(k).or_default() += v;
        }
        for (i, v) in o.timeline.into_iter().enumerate() {
            bump(&mut self.timeline, i, v);
        }
        if self.hit_timeline.len() < o.hit_timeline.len() {
            self.hit_timeline.resize(o.hit_timeline.len(), (0, 0));
        }
        for (h, x) in self.hit_timeline.iter_mut().zip(o.hit_timeline) {
            *h = (h.0.saturating_add(x.0), h.1.saturating_add(x.1));
        }
    }
}

/// One hit, as counted.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub seq: u64,
    pub t: f64,
    pub src: u64,
    pub dst: u64,
    /// As counted (0 until a skill is known for it).
    pub skill: u32,
    pub amount: u64,
    pub crit: bool,
    /// All the hit flags.
    pub flags: u64,
    /// Damage a shield took instead.
    pub absorbed: u64,
    /// Sized by the target's loss of hit points (not told by the game).
    pub estimated: bool,
}

/// A hit counted with no skill, until a correction names it: (src, amount, flags, slot, index in `hits`).
type Unnamed = (u64, u64, u64, u32, Option<usize>);

/// A finished or running fight.
#[derive(Debug, Default)]
pub struct Fight {
    pub id: u32,
    /// Zone key of the zone it took place in.
    pub zone: Option<u32>,
    pub actors: HashMap<u64, ActorStats>,
    /// Time of the first hit.
    pub start: Option<f64>,
    /// Time of the last hit.
    pub last: f64,
    /// Time of the last hit that keeps the fight going: the idle time counts from it (`Fights::keeps_going`).
    pub active: f64,
    /// Targets broken, as (seconds since start, target entity): the first of the hits on a broken target
    /// after BREAK_GAP without one.
    pub breaks: Vec<(f64, u64)>,
    /// Breaks past [`MAX_BREAKS`], not in `breaks`, per target entity.
    pub breaks_left_out: HashMap<u64, u32>,
    break_last: HashMap<u64, f64>,
    /// Skill uses per entity, as (time, skill id).
    pub casts: HashMap<u64, Vec<(f64, u32)>>,
    /// Skill uses per entity past [`MAX_CASTS`], not in `casts`.
    pub casts_left_out: HashMap<u64, u32>,
    /// Every hit, in order, when kept (`Fights::keep_hits`).
    pub hits: Option<Vec<Hit>>,
    /// Who was who, once closed; the current fight uses the zone's own (`Fights::roster`).
    pub roster: Option<Arc<Roster>>,
    /// Hits with no skill yet, by seq.
    unnamed: HashMap<u64, Unnamed>,
}

impl Fight {
    pub fn new(id: u32, zone: Option<u32>) -> Self {
        Self {
            id,
            zone,
            ..Default::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.start.is_none()
    }

    /// No more corrections come for a closed fight.
    pub(crate) fn close(&mut self) {
        self.unnamed = HashMap::new();
    }

    pub(crate) fn hit(&mut self, h: &v1::Hit) {
        let start = *self.start.get_or_insert(h.t);
        self.last = h.t;
        let slot = ((h.t - start).max(0.0) * (1.0 / TICK)) as usize;
        let crit = h.flags & CRITICAL != 0;
        let log_i = self.hits.as_ref().map(|v| v.len());
        let skill = crate::skill_of(h.source.as_ref());
        if skill == 0 {
            self.unnamed
                .insert(h.seq, (h.src, h.amount, h.flags, slot as u32, log_i));
        }
        if let Some(log) = &mut self.hits {
            log.push(Hit {
                seq: h.seq,
                t: h.t,
                src: h.src,
                dst: h.dst,
                skill,
                amount: h.amount,
                crit,
                flags: h.flags,
                absorbed: h.absorbed,
                estimated: h.estimated,
            });
        }
        if h.flags & ON_BREAK != 0 {
            let prev = self.break_last.insert(h.dst, h.t);
            if prev.is_none_or(|p| h.t - p > BREAK_GAP) {
                if self.breaks.len() < MAX_BREAKS {
                    self.breaks
                        .push((((h.t - start) * 10.0).round() / 10.0, h.dst));
                } else {
                    *self.breaks_left_out.entry(h.dst).or_default() += 1;
                }
            }
        }
        let a = self.actors.entry(h.src).or_insert_with(|| ActorStats {
            first_ts: h.t,
            ..Default::default()
        });
        a.total += h.amount;
        a.hits += 1;
        a.crits += crit as u32;
        a.powerful += (h.flags & POWERFUL != 0) as u32;
        a.rapid += (h.flags & RAPID != 0) as u32;
        a.double += (h.flags & DOUBLE != 0) as u32;
        a.max_hit = a.max_hit.max(h.amount);
        a.last_ts = h.t;
        *a.targets.entry(h.dst).or_default() += h.amount;
        bump(&mut a.timeline, slot, h.amount);
        if a.hit_timeline.len() <= slot {
            a.hit_timeline.resize(slot + 1, (0, 0));
        }
        let x = &mut a.hit_timeline[slot];
        *x = (x.0.saturating_add(1), x.1.saturating_add(crit as u16));
        a.skills
            .entry(skill)
            .or_default()
            .add(h.amount, h.flags, slot as u32);
    }

    /// Hit `seq`, counted with no skill, is of `skill`. False when it is not one of this fight's.
    pub(crate) fn correct(&mut self, seq: u64, skill: u32) -> bool {
        let Some((src, amount, flags, slot, log_i)) = self.unnamed.remove(&seq) else {
            return false;
        };
        if let Some(a) = self.actors.get_mut(&src) {
            if let Some(u) = a.skills.get_mut(&0) {
                u.remove(amount, flags, slot);
                if u.hits == 0 {
                    a.skills.remove(&0);
                }
            }
            a.skills.entry(skill).or_default().add(amount, flags, slot);
        }
        if let (Some(i), Some(log)) = (log_i, &mut self.hits) {
            log[i].skill = skill;
        }
        true
    }

    pub(crate) fn cast(&mut self, t: f64, src: u64, skill: u32) {
        let v = self.casts.entry(src).or_default();
        if v.len() < MAX_CASTS {
            v.push((t, skill));
        } else {
            *self.casts_left_out.entry(src).or_default() += 1;
        }
    }

    pub fn total(&self) -> u64 {
        self.actors.values().map(|a| a.total).sum()
    }

    pub fn hit_count(&self) -> u32 {
        self.actors.values().map(|a| a.hits).sum()
    }

    pub fn crits(&self) -> u32 {
        self.actors.values().map(|a| a.crits).sum()
    }

    /// Fight duration in seconds (at least 1 s to keep DPS finite).
    pub fn duration(&self) -> f64 {
        self.start.map_or(0.0, |s| (self.last - s).max(1.0))
    }

    /// Actors sorted by total damage, descending.
    pub fn ranking(&self) -> Vec<(u64, &ActorStats)> {
        let mut v: Vec<_> = self.actors.iter().map(|(k, v)| (*k, v)).collect();
        v.sort_by(|a, b| b.1.total.cmp(&a.1.total).then(a.0.cmp(&b.0)));
        v
    }

    /// Entity `old` goes on as `new`: what it did and took so far counts as `new`'s.
    pub(crate) fn rename(&mut self, old: u64, new: u64) {
        let re = |id: u64| if id == old { new } else { id };
        if let Some(a) = self.actors.remove(&old) {
            match self.actors.get_mut(&new) {
                Some(b) => b.merge(a),
                None => {
                    self.actors.insert(new, a);
                }
            }
        }
        for a in self.actors.values_mut() {
            if let Some(v) = a.targets.remove(&old) {
                *a.targets.entry(new).or_default() += v;
            }
        }
        for u in self.unnamed.values_mut() {
            u.0 = re(u.0);
        }
        if let Some(t) = self.break_last.remove(&old) {
            let n = self.break_last.entry(new).or_insert(t);
            *n = n.max(t);
        }
        for b in &mut self.breaks {
            b.1 = re(b.1);
        }
        if let Some(n) = self.breaks_left_out.remove(&old) {
            *self.breaks_left_out.entry(new).or_default() += n;
        }
        if let Some(mut v) = self.casts.remove(&old) {
            let n = self.casts.entry(new).or_default();
            n.append(&mut v);
            n.sort_by(|x, y| x.0.total_cmp(&y.0));
            let over = n.len().saturating_sub(MAX_CASTS) as u32;
            n.truncate(MAX_CASTS);
            if over > 0 {
                *self.casts_left_out.entry(new).or_default() += over;
            }
        }
        if let Some(n) = self.casts_left_out.remove(&old) {
            *self.casts_left_out.entry(new).or_default() += n;
        }
        if let Some(log) = &mut self.hits {
            for h in log {
                (h.src, h.dst) = (re(h.src), re(h.dst));
            }
        }
    }
}
