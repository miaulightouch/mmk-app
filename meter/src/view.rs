//! Serializable views of fights, as sent to UIs.

use crate::fight::{ActorStats, Fight};
use crate::{Fights, Roster, TICK};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_ACTORS: usize = 32;
pub const MAX_SKILLS: usize = 48;
pub const MAX_TARGETS: usize = 16;
/// Per-actor timelines are only sent for the top N actors (our own character always): N by default.
pub const TIMELINE_ACTORS: usize = 6;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SkillView {
    pub id: u32,
    pub total: u64,
    pub hits: u32,
    pub crits: u32,
    /// Hits with the 強擊, 連擊 and 追擊 flag.
    pub powerful: u32,
    pub rapid: u32,
    pub double: u32,
    pub max: u64,
}

/// Who an actor on our side is (not the contract's `ActorKind`, which says what an actor is to the game).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ActorKind"))]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Our own character.
    #[serde(rename = "self")]
    Me,
    /// A named player.
    Player,
    /// An NPC fighting on our side.
    Companion,
    Pet,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ActorView {
    pub id: u64,
    /// Character name, when the player was announced to us.
    pub name: Option<String>,
    pub kind: Role,
    /// Job key (players).
    pub job: Option<u32>,
    /// Monster key (NPCs).
    pub npc: Option<u32>,
    /// Companion table key (NPCs fighting with us).
    pub companion: Option<u32>,
    /// Pet table key and owner id (pets).
    pub pet: Option<(u32, u64)>,
    pub total: u64,
    pub hits: u32,
    pub crits: u32,
    /// Hits with the 強擊, the 連擊 and the 追擊 flag. 追擊 is taken to be the DoubleHit flag (INFERRED: a
    /// character's DoubleHit points go with its rate of it, r ≈ 0.55 against ≈ 0.05 for AdditionalHit, but the game's
    /// 追擊 numbers are not yet matched to it hit by hit; the 追擊率 card says so; the core's hit notes say how to confirm).
    pub powerful: u32,
    pub rapid: u32,
    pub double: u32,
    pub max_hit: u64,
    pub dps: f64,
    pub share: f64,
    /// Seconds between this actor's first and last hit.
    pub active: f64,
    /// Its skills by damage, the first [`MAX_SKILLS`].
    pub skills: Vec<SkillView>,
    /// Skills past [`MAX_SKILLS`], not in `skills`.
    pub skills_left_out: u32,
    /// (entity id, damage, monster table key) by damage, the first [`MAX_TARGETS`].
    pub targets: Vec<(u64, u64, Option<u32>)>,
    /// Targets past [`MAX_TARGETS`], not in `targets`.
    pub targets_left_out: u32,
    /// Damage per `MeterView::step`; empty unless the actor is among the top ones charted (`chart`).
    pub timeline: Vec<u64>,
    /// (seconds since start, skill id) of each skill use; empty unless the timeline is sent.
    pub casts: Vec<(f64, u32)>,
    /// Skill uses past what a fight keeps of an actor ([`crate::fight::MAX_CASTS`]), not in `casts`; 0 unless the
    /// timeline is sent.
    pub casts_left_out: u32,
    /// (hits, critical hits) per `MeterView::step`; our own character only.
    #[serde(default)]
    pub hit_timeline: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MeterView {
    pub id: u32,
    /// Unix seconds of the first hit (packet time).
    pub start: f64,
    pub duration: f64,
    pub total: u64,
    pub hits: u32,
    pub crits: u32,
    pub dps: f64,
    pub actor_count: usize,
    /// Seconds covered by each timeline entry.
    pub step: f64,
    /// Our side's damage per `step`.
    pub timeline: Vec<u64>,
    /// Our side's (hits, critical hits) per `step`.
    pub hit_timeline: Vec<(u32, u32)>,
    pub actors: Vec<ActorView>,
    /// Zone key of the zone.
    pub zone: Option<u32>,
    /// (seconds since start, monster table key) of each target broken.
    pub breaks: Vec<(f64, Option<u32>)>,
    /// Breaks past what a fight keeps ([`crate::fight::MAX_BREAKS`]), not in `breaks`.
    pub breaks_left_out: u32,
    /// The game hid the hit points of a target in this fight, so only our own numbers are known: `actors`
    /// holds only our character and its pets.
    #[serde(default)]
    pub personal_only: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FightSummary {
    pub id: u32,
    pub start: f64,
    pub duration: f64,
    pub total: u64,
    pub hits: u32,
    pub actors: usize,
    /// Zone key of the zone.
    pub zone: Option<u32>,
    pub top_actor: Option<u64>,
    pub top_name: Option<String>,
    /// Name of our own character in the fight.
    #[serde(default)]
    pub player: Option<String>,
    pub current: bool,
    /// See [`MeterView::personal_only`].
    #[serde(default)]
    pub personal_only: bool,
}

pub fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Sums of `k` consecutive slots.
fn regroup(tl: &[u64], k: usize) -> Vec<u64> {
    tl.chunks(k).map(|c| c.iter().sum()).collect()
}

/// Sums of `k` consecutive (hits, critical hits).
fn regroup_hits<T: Copy + Into<u32>>(tl: &[(T, T)], k: usize) -> Vec<(u32, u32)> {
    tl.chunks(k)
        .map(|c| {
            c.iter()
                .fold((0, 0), |a, &(h, x)| (a.0 + h.into(), a.1 + x.into()))
        })
        .collect()
}

/// Timeline resolution from a requested step in seconds: a whole number of `TICK`s, 0.1–5 s.
pub fn step_ticks(step: f64) -> usize {
    ((step / TICK).round() as usize).clamp(1, 50)
}

#[allow(clippy::too_many_arguments)]
fn actor_view(
    r: &Roster,
    m: &Fight,
    id: u64,
    kind: Role,
    a: &ActorStats,
    total: u64,
    dur: f64,
    timeline_ticks: Option<usize>,
) -> ActorView {
    let with_timeline = timeline_ticks.is_some();
    let mut skills: Vec<SkillView> = a
        .skills
        .iter()
        .map(|(k, s)| SkillView {
            id: *k,
            total: s.total,
            hits: s.hits,
            crits: s.crits,
            powerful: s.powerful,
            rapid: s.rapid,
            double: s.double,
            max: s.max,
        })
        .collect();
    skills.sort_by(|x, y| y.total.cmp(&x.total));
    let skills_left_out = skills.len().saturating_sub(MAX_SKILLS) as u32;
    skills.truncate(MAX_SKILLS);
    let mut targets: Vec<(u64, u64, Option<u32>)> = a
        .targets
        .iter()
        .map(|(k, v)| (*k, *v, r.npc_kinds.get(k).copied()))
        .collect();
    targets.sort_by(|x, y| y.1.cmp(&x.1));
    let targets_left_out = targets.len().saturating_sub(MAX_TARGETS) as u32;
    targets.truncate(MAX_TARGETS);
    ActorView {
        id,
        name: r.names.get(&id).cloned(),
        kind,
        job: r.jobs.get(&id).copied(),
        npc: r.npc_kinds.get(&id).copied(),
        companion: r.companions.get(&id).copied(),
        pet: r.pets.get(&id).map(|&(owner, k)| (k, owner)),
        total: a.total,
        hits: a.hits,
        crits: a.crits,
        powerful: a.powerful,
        rapid: a.rapid,
        double: a.double,
        max_hit: a.max_hit,
        dps: a.total as f64 / dur,
        share: if total > 0 {
            a.total as f64 / total as f64
        } else {
            0.0
        },
        active: (a.last_ts - a.first_ts).max(0.0),
        skills,
        skills_left_out,
        targets,
        targets_left_out,
        timeline: timeline_ticks.map_or(vec![], |k| regroup(&a.timeline, k)),
        casts: match (with_timeline, m.start, m.casts.get(&id)) {
            (true, Some(start), Some(v)) => v
                .iter()
                .map(|&(t, s)| ((((t - start) * 10.0).round() / 10.0).max(0.0), s))
                .collect(),
            _ => vec![],
        },
        casts_left_out: match with_timeline {
            true => m.casts_left_out.get(&id).copied().unwrap_or(0),
            false => 0,
        },
        hit_timeline: match timeline_ticks {
            Some(k) if kind == Role::Me => regroup_hits(&a.hit_timeline, k),
            _ => vec![],
        },
    }
}

/// Actors on our side of a fight, ranked, with their kind. Enemies are left out: whoever
/// known players hit, whoever hits a known player or another ally, and NPCs that do not fight
/// on our side.
pub(crate) fn party<'a>(r: &Roster, m: &'a Fight) -> Vec<(u64, Role, &'a ActorStats)> {
    if personal_only(r, m) {
        return m
            .ranking()
            .into_iter()
            .filter_map(|(aid, a)| match r.pets.get(&aid) {
                _ if r.self_ids.contains(&aid) => Some((aid, Role::Me, a)),
                Some((owner, _)) if r.self_ids.contains(owner) => Some((aid, Role::Pet, a)),
                _ => None,
            })
            .collect();
    }
    let named = |aid: &u64| {
        r.names.contains_key(aid)
            || r.self_ids.contains(aid)
            || r.companions.contains_key(aid)
            || r.pets.contains_key(aid)
    };
    let mut enemies: HashSet<u64> = m
        .actors
        .iter()
        .filter(|(aid, _)| named(aid))
        .flat_map(|(_, a)| a.targets.keys().copied())
        .collect();
    enemies.extend(
        m.actors
            .iter()
            .filter(|(aid, a)| !named(aid) && a.targets.keys().any(named))
            .map(|(aid, _)| *aid),
    );
    let allies: HashSet<u64> = m
        .actors
        .iter()
        .filter(|(aid, a)| {
            !named(aid) && !enemies.contains(aid) && a.targets.keys().any(|t| enemies.contains(t))
        })
        .map(|(aid, _)| *aid)
        .collect();
    enemies.extend(
        m.actors
            .keys()
            .filter(|aid| r.npc_kinds.contains_key(aid) && !allies.contains(aid)),
    );
    enemies.extend(
        m.actors
            .iter()
            .filter(|(aid, a)| !named(aid) && a.targets.keys().any(|t| allies.contains(t)))
            .map(|(aid, _)| *aid),
    );
    m.ranking()
        .into_iter()
        .filter_map(|(aid, a)| {
            let kind = if r.self_ids.contains(&aid) {
                Role::Me
            } else if r.pets.contains_key(&aid) {
                Role::Pet
            } else if r.companions.contains_key(&aid) {
                Role::Companion
            } else if named(&aid) {
                Role::Player
            } else if enemies.contains(&aid) {
                return None;
            } else {
                Role::Unknown
            };
            Some((aid, kind, a))
        })
        .collect()
}

/// Whether a target in `m` had its hit points hidden by the game: others' hits on it are not known (they are
/// sized by what the target loses), so of the fight only our own numbers are right.
pub fn personal_only(r: &Roster, m: &Fight) -> bool {
    !r.hp_hidden.is_empty()
        && m.actors
            .values()
            .any(|a| a.targets.keys().any(|t| r.hp_hidden.contains(t)))
}

/// The numbers views show of a fight, in brief, for telling whether something changed them. Hits by
/// others (e.g. on us) leave it as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// Actors on our side.
    pub actors: usize,
    /// Their hits, and those not yet put to a skill.
    pub hits: u32,
    pub unnamed: u32,
    /// Time of their last hit (`f64::MIN` with none).
    pub last_hit: f64,
    pub breaks: usize,
}

pub fn shown_numbers(fights: &Fights, e: &Fight) -> Shown {
    let side = party(fights.roster_of(e), e);
    Shown {
        actors: side.len(),
        hits: side.iter().map(|(_, _, a)| a.hits).sum(),
        unnamed: side
            .iter()
            .filter_map(|(_, _, a)| a.skills.get(&0))
            .map(|s| s.hits)
            .sum(),
        last_hit: side
            .iter()
            .map(|(_, _, a)| a.last_ts)
            .fold(f64::MIN, f64::max),
        breaks: e.breaks.len() + e.breaks_left_out.values().sum::<u32>() as usize,
    }
}

/// Seconds from the fight start to our side's last hit (at least 1 s), so hits by others
/// after we stopped (e.g. on us) do not stretch the fight.
fn party_duration(m: &Fight, side: &[(u64, Role, &ActorStats)]) -> f64 {
    let end = side
        .iter()
        .map(|(_, _, a)| a.last_ts)
        .fold(f64::MIN, f64::max);
    match m.start {
        Some(s) if end > f64::MIN => (end - s).max(1.0),
        _ => m.duration(),
    }
}

/// Timelines (and skill uses) only for the top `chart` actors and our own character, as
/// [`meter_view`] makes them: for a view made with more.
pub fn cap_timelines(v: &mut MeterView, chart: usize) {
    for a in v
        .actors
        .iter_mut()
        .skip(chart)
        .filter(|a| a.kind != Role::Me)
    {
        (a.timeline, a.casts, a.hit_timeline) = (vec![], vec![], vec![]);
        a.casts_left_out = 0;
    }
}

/// `step`: seconds per timeline entry (see [`step_ticks`]); `chart`: how many of the top actors get
/// their timeline (our own character always does).
pub fn meter_view(fights: &Fights, e: &Fight, step: f64, chart: usize) -> MeterView {
    let k = step_ticks(step);
    let (id, m) = (e.id, e);
    let r = fights.roster_of(e);
    let side = party(r, m);
    let dur = party_duration(m, &side);
    let total: u64 = side.iter().map(|(_, _, a)| a.total).sum();
    let actors: Vec<ActorView> = side
        .iter()
        .take(MAX_ACTORS)
        .enumerate()
        .map(|(i, &(aid, kind, a))| {
            actor_view(
                r,
                m,
                aid,
                kind,
                a,
                total,
                dur,
                (i < chart || kind == Role::Me).then_some(k),
            )
        })
        .collect();
    let mut timeline = vec![
        0u64;
        side.iter()
            .map(|(_, _, a)| a.timeline.len().div_ceil(k))
            .max()
            .unwrap_or(0)
    ];
    for (_, _, a) in &side {
        for (i, v) in a.timeline.iter().enumerate() {
            timeline[i / k] += v;
        }
    }
    let mut hit_timeline = vec![(0u32, 0u32); timeline.len()];
    for (_, _, a) in &side {
        for (i, (h, c)) in regroup_hits(&a.hit_timeline, k).into_iter().enumerate() {
            let t = &mut hit_timeline[i];
            *t = (t.0 + h, t.1 + c);
        }
    }
    let ours: HashSet<u64> = side.iter().map(|&(aid, _, _)| aid).collect();
    let breaks = m
        .breaks
        .iter()
        .filter(|(_, t)| !ours.contains(t))
        .map(|&(s, t)| (s, r.npc_kinds.get(&t).copied()))
        .collect();
    let breaks_left_out = m
        .breaks_left_out
        .iter()
        .filter(|(t, _)| !ours.contains(t))
        .map(|(_, n)| n)
        .sum();
    MeterView {
        id,
        start: m.start.unwrap_or(0.0),
        duration: if m.is_empty() { 0.0 } else { dur },
        total,
        hits: side.iter().map(|(_, _, a)| a.hits).sum(),
        crits: side.iter().map(|(_, _, a)| a.crits).sum(),
        dps: if m.is_empty() {
            0.0
        } else {
            total as f64 / dur
        },
        actor_count: side.len(),
        step: (k as f64 * TICK * 10.0).round() / 10.0,
        timeline,
        hit_timeline,
        actors,
        zone: e.zone,
        breaks,
        breaks_left_out,
        personal_only: personal_only(r, m),
    }
}

/// The same view with `step` seconds per point; `v.step` must divide it (the finest view can be
/// turned into any other).
pub fn restep(mut v: MeterView, step: f64) -> MeterView {
    let k = ((step / v.step).round() as usize).max(1);
    if k > 1 {
        v.timeline = regroup(&v.timeline, k);
        v.hit_timeline = regroup_hits(&v.hit_timeline, k);
        for a in &mut v.actors {
            a.timeline = regroup(&a.timeline, k);
            a.hit_timeline = regroup_hits(&a.hit_timeline, k);
        }
        v.step = (v.step * k as f64 * 10.0).round() / 10.0;
    }
    v
}

/// Damage of one skill over time, for the fight timeline.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SkillSeries {
    pub id: u32,
    pub total: u64,
    /// (point index, damage, hits, critical hits), for points with hits only.
    pub points: Vec<(u32, u64, u32, u32)>,
    /// In a detail cut at a point ([`cut_detail`]): damage and hits of the points left out before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub before: Option<(u64, u32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ActorSeries {
    pub id: u64,
    pub skills: Vec<SkillSeries>,
    /// Who it is, with its numbers (no timelines): also for those past the view's [`MAX_ACTORS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub actor: Option<ActorView>,
}

/// Actors a detail has at most: everyone on our side, short of a crowd no list could show.
pub const MAX_DETAIL_ACTORS: usize = 200;

/// Per-skill damage over time of each actor on our side (also those past the view's [`MAX_ACTORS`]), for
/// the fight analysis.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TimelineDetail {
    /// Seconds per point.
    pub step: f64,
    /// Our side by damage, the first [`MAX_DETAIL_ACTORS`].
    pub actors: Vec<ActorSeries>,
    /// Actors past [`MAX_DETAIL_ACTORS`], not in `actors`.
    pub actors_left_out: u32,
    /// Set when cut ([`cut_detail`]): the first point sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from: Option<u32>,
}

/// Points of `slots` (TICK slots) grouped `k` to a point.
fn group_points(
    slots: impl Iterator<Item = (u32, u64, u32, u32)>,
    k: u32,
) -> Vec<(u32, u64, u32, u32)> {
    let mut out: Vec<(u32, u64, u32, u32)> = vec![];
    for (s, d, h, c) in slots {
        let p = s / k;
        match out.last_mut() {
            Some(l) if l.0 == p => *l = (p, l.1 + d, l.2 + h, l.3 + c),
            _ => out.push((p, d, h, c)),
        }
    }
    out
}

/// ``step``: seconds per point (see [``step_ticks``]).
pub fn timeline_detail(fights: &Fights, e: &Fight, step: f64) -> TimelineDetail {
    let k = step_ticks(step);
    let (r, m) = (fights.roster_of(e), e);
    let side = party(r, m);
    let dur = party_duration(m, &side);
    let total: u64 = side.iter().map(|(_, _, a)| a.total).sum();
    let actors = side
        .iter()
        .take(MAX_DETAIL_ACTORS)
        .map(|&(id, kind, a)| {
            let mut skills: Vec<SkillSeries> = a
                .skills
                .iter()
                .map(|(sid, s)| SkillSeries {
                    id: *sid,
                    total: s.total,
                    points: group_points(
                        s.slots
                            .iter()
                            .map(|&(sl, d, h, c)| (sl, d, h as u32, c as u32)),
                        k as u32,
                    ),
                    before: None,
                })
                .collect();
            skills.sort_by(|x, y| y.total.cmp(&x.total));
            ActorSeries {
                id,
                skills,
                actor: Some(actor_view(r, m, id, kind, a, total, dur, None)),
            }
        })
        .collect();
    TimelineDetail {
        step: (k as f64 * TICK * 10.0).round() / 10.0,
        actors,
        actors_left_out: side.len().saturating_sub(MAX_DETAIL_ACTORS) as u32,
        from: None,
    }
}

/// `d` from point `from` on only, for a receiver that has it up to there: each skill keeps its points
/// from `from` and carries the sums of those it leaves out, for the receiver to check that what it has
/// before `from` is still so (damage can be moved between skills after the fact). Actors not in `have`
/// (new among those shown, or back after dropping out) are sent whole.
pub fn cut_detail(d: &mut TimelineDetail, from: u32, have: &[u64]) {
    let known = d.actors.iter_mut().filter(|a| have.contains(&a.id));
    for s in known.flat_map(|a| a.skills.iter_mut()) {
        let n = s.points.partition_point(|p| p.0 < from);
        let (dmg, hits) = s.points[..n]
            .iter()
            .fold((0u64, 0u32), |(d, h), p| (d + p.1, h + p.2));
        s.points.drain(..n);
        s.before = Some((dmg, hits));
    }
    d.from = Some(from);
}

/// The same detail with ``step`` seconds per point; ``d.step`` must divide it.
pub fn restep_detail(mut d: TimelineDetail, step: f64) -> TimelineDetail {
    let k = ((step / d.step).round() as u32).max(1);
    if k > 1 {
        for a in &mut d.actors {
            for s in &mut a.skills {
                s.points = group_points(s.points.iter().copied(), k);
            }
        }
        d.step = (d.step * k as f64 * 10.0).round() / 10.0;
    }
    d
}

/// One fight's summary.
pub fn summary(fights: &Fights, e: &Fight) -> FightSummary {
    summaries_of(fights, std::iter::once(e)).remove(0)
}

pub fn summaries(fights: &Fights) -> Vec<FightSummary> {
    summaries_of(fights, fights.all())
}

fn summaries_of<'a>(fights: &Fights, list: impl Iterator<Item = &'a Fight>) -> Vec<FightSummary> {
    list.map(|e| {
        let r = fights.roster_of(e);
        let side = party(r, e);
        let top = side.first().map(|(id, _, _)| *id);
        FightSummary {
            id: e.id,
            start: e.start.unwrap_or(0.0),
            duration: party_duration(e, &side),
            total: side.iter().map(|(_, _, a)| a.total).sum(),
            hits: side.iter().map(|(_, _, a)| a.hits).sum(),
            actors: side.len(),
            zone: e.zone,
            top_actor: top,
            top_name: top.and_then(|id| r.names.get(&id).cloned()),
            player: side
                .iter()
                .find(|(_, k, _)| *k == Role::Me)
                .and_then(|(id, _, _)| r.names.get(id).cloned()),
            current: e.id == fights.current.id,
            personal_only: personal_only(r, e),
        }
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmk_proto::v1::{self, ActorKind as Kind, event::Kind as E};

    fn ev(k: E) -> v1::Event {
        v1::Event { kind: Some(k) }
    }

    fn hit(seq: u64, t: f64, src: u64, amount: u64) -> v1::Event {
        ev(E::Hit(v1::Hit {
            seq,
            t,
            src,
            dst: 9,
            skill: 7,
            amount,
            flags: 1,
            ..Default::default()
        }))
    }

    #[test]
    fn timeline_regrouped_to_the_step() {
        assert_eq!(step_ticks(1.0), 10);
        assert_eq!(step_ticks(0.2), 2);
        assert_eq!(step_ticks(0.0), 1);
        assert_eq!(regroup(&[1, 2, 3, 4, 5], 2), vec![3, 7, 5]);
    }

    #[test]
    fn only_the_top_actors_charted_and_our_own_always() {
        let mut f = Fights::new(20.0);
        // Us (id 4) last of four players, all hitting monster 9.
        f.event(&ev(E::Actor(v1::Actor {
            id: 4,
            kind: Kind::Self_ as i32,
            name: Some("me".into()),
            ..Default::default()
        })));
        for id in 1..4 {
            f.event(&ev(E::Actor(v1::Actor {
                id,
                kind: Kind::Player as i32,
                name: Some(format!("p{id}")),
                ..Default::default()
            })));
        }
        for (seq, (src, amount)) in [(1, 40), (2, 30), (3, 20), (4, 10)].into_iter().enumerate() {
            f.event(&hit(seq as u64, 0.1, src, amount));
            f.event(&ev(E::Cast(v1::Cast {
                t: 0.1,
                src,
                skill: 7,
            })));
        }
        let charted = |v: &MeterView| {
            v.actors
                .iter()
                .filter(|a| !a.timeline.is_empty())
                .map(|a| a.id)
                .collect::<Vec<_>>()
        };
        let all = meter_view(&f, &f.current, TICK, MAX_ACTORS);
        assert_eq!(charted(&all), [1, 2, 3, 4]);
        assert_eq!(all.actors[3].kind, Role::Me);
        assert_eq!(charted(&meter_view(&f, &f.current, TICK, 2)), [1, 2, 4]);
        // A saved view (made with all) capped when shown: the same as one made with the cap.
        let mut capped = all.clone();
        cap_timelines(&mut capped, 2);
        let made = meter_view(&f, &f.current, TICK, 2);
        assert_eq!(
            serde_json::to_value(&capped.actors).unwrap(),
            serde_json::to_value(&made.actors).unwrap()
        );
        let s = summaries(&f);
        assert_eq!(
            (
                s.len(),
                s[0].player.as_deref(),
                s[0].top_name.as_deref(),
                s[0].current
            ),
            (1, Some("me"), Some("p1"), true)
        );
    }

    #[test]
    fn only_our_own_numbers_when_a_target_hides_its_hit_points() {
        let mut f = Fights::new(20.0);
        f.event(&ev(E::Actor(v1::Actor {
            id: 4,
            kind: Kind::Self_ as i32,
            name: Some("me".into()),
            ..Default::default()
        })));
        f.event(&ev(E::Actor(v1::Actor {
            id: 1,
            kind: Kind::Player as i32,
            name: Some("p1".into()),
            ..Default::default()
        })));
        f.event(&ev(E::Actor(v1::Actor {
            id: 5,
            kind: Kind::Pet as i32,
            pet: Some(30),
            owner: Some(4),
            ..Default::default()
        })));
        f.event(&ev(E::Actor(v1::Actor {
            id: 6,
            kind: Kind::Pet as i32,
            pet: Some(30),
            owner: Some(1),
            ..Default::default()
        })));
        for (seq, (src, amount)) in [(1, 40), (4, 10), (5, 5), (6, 7)].into_iter().enumerate() {
            f.event(&hit(seq as u64, 0.1, src, amount));
        }
        let v = meter_view(&f, &f.current, TICK, MAX_ACTORS);
        assert_eq!((v.personal_only, v.actors.len()), (false, 4));
        // Monster 9, hit by all, turns out to hide its hit points.
        f.event(&ev(E::Actor(v1::Actor {
            id: 9,
            kind: Kind::Npc as i32,
            npc: Some(100),
            hp_hidden: Some(true),
            ..Default::default()
        })));
        let v = meter_view(&f, &f.current, TICK, MAX_ACTORS);
        let ids: Vec<u64> = v.actors.iter().map(|a| a.id).collect();
        assert_eq!(
            (v.personal_only, ids, v.total, v.actors[0].share),
            (true, vec![4, 5], 15, 10.0 / 15.0)
        );
        let s = summaries(&f);
        assert_eq!(
            (
                s[0].personal_only,
                s[0].actors,
                s[0].total,
                s[0].top_name.as_deref()
            ),
            (true, 2, 15, Some("me"))
        );
        // Who hides its hit points is in a record's snapshot too.
        assert!(f.snapshot(0.2).iter().any(
            |e| matches!(&e.kind, Some(E::Actor(a)) if a.id == 9 && a.hp_hidden == Some(true))
        ));
    }

    #[test]
    fn finest_view_restepped() {
        let mut f = Fights::new(20.0);
        for (seq, (t, amount)) in [(0.0, 1), (0.15, 2), (1.05, 4)].into_iter().enumerate() {
            f.event(&hit(seq as u64, t, 1, amount));
        }
        let fine = meter_view(&f, &f.current, TICK, TIMELINE_ACTORS);
        assert_eq!(fine.timeline, vec![1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 4]);
        let d = restep_detail(timeline_detail(&f, &f.current, TICK), 1.0);
        assert_eq!(
            d.actors[0].skills[0].points,
            vec![(0, 3, 2, 2), (1, 4, 1, 1)]
        );
        let v = restep(fine, 1.0);
        assert_eq!(
            (v.step, v.timeline, v.hit_timeline),
            (1.0, vec![3, 4], vec![(2, 2), (1, 1)])
        );
    }

    #[test]
    fn detail_cut_at_a_point_carries_the_sums_before_it() {
        let mut d = TimelineDetail {
            step: 1.0,
            actors: [1, 2]
                .map(|id| ActorSeries {
                    id,
                    actor: None,
                    skills: vec![SkillSeries {
                        id: 7,
                        total: 15,
                        points: vec![(0, 3, 2, 0), (2, 4, 1, 1), (5, 8, 1, 0)],
                        before: None,
                    }],
                })
                .into(),
            actors_left_out: 0,
            from: None,
        };
        cut_detail(&mut d, 2, &[1, 3]);
        let s = &d.actors[0].skills[0];
        assert_eq!(
            (d.from, s.points.clone(), s.before),
            (Some(2), vec![(2, 4, 1, 1), (5, 8, 1, 0)], Some((3, 2)))
        );
        // An actor the receiver does not have: whole.
        let s = &d.actors[1].skills[0];
        assert_eq!((s.points.len(), s.before), (3, None));
        let json = serde_json::to_value(&d).unwrap();
        assert_eq!(
            (
                json["from"].clone(),
                json["actors"][0]["skills"][0]["before"].clone()
            ),
            (serde_json::json!(2), serde_json::json!([3, 2]))
        );
        // Uncut: neither is sent.
        let whole = serde_json::to_value(TimelineDetail {
            from: None,
            actors: vec![],
            actors_left_out: 0,
            step: 1.0,
        })
        .unwrap();
        assert!(whole.get("from").is_none());
    }

    #[test]
    fn what_a_view_leaves_out_is_counted() {
        let mut f = Fights::new(20.0);
        let mut actor = |id: u64, kind: Kind| {
            f.event(&ev(E::Actor(v1::Actor {
                id,
                kind: kind as i32,
                name: Some(format!("p{id}")),
                ..Default::default()
            })));
        };
        actor(1, Kind::Self_);
        for id in 2..=(MAX_DETAIL_ACTORS as u64 + 3) {
            actor(id, Kind::Player);
        }
        let (skills, targets) = (MAX_SKILLS as u32 + 2, MAX_TARGETS as u64 + 3);
        let mut seq = 0;
        let mut at = |f: &mut Fights, src: u64, skill: u32, dst: u64, amount: u64| {
            seq += 1;
            f.event(&ev(E::Hit(v1::Hit {
                seq,
                t: 0.1,
                src,
                dst: 1000 + dst,
                skill,
                amount,
                ..Default::default()
            })));
        };
        // Us: the most damage, with more skills and targets than a view lists.
        for k in 0..skills.max(targets as u32) {
            at(&mut f, 1, 1 + k % skills, k as u64 % targets, 1000);
        }
        for id in 2..=(MAX_DETAIL_ACTORS as u64 + 3) {
            at(&mut f, id, 1, 0, 10);
        }
        // Breaks and our skill uses past what the fight keeps (one of the breaks on one of ours: not shown).
        f.current.breaks_left_out = [(1000, 2), (2, 5)].into();
        f.current.casts_left_out = [(1, 4), (3, 6)].into();
        let v = meter_view(&f, &f.current, TICK, 1);
        let me = &v.actors[0];
        assert_eq!(me.kind, Role::Me);
        assert_eq!((me.skills.len(), me.skills_left_out), (MAX_SKILLS, 2));
        assert_eq!((me.targets.len(), me.targets_left_out), (MAX_TARGETS, 3));
        assert_eq!(me.casts_left_out, 4);
        // 3 is not charted: neither its uses nor what was left out of them are sent.
        let p3 = v.actors.iter().find(|a| a.id == 3).unwrap();
        assert_eq!((p3.casts.len(), p3.casts_left_out), (0, 0));
        assert_eq!(v.breaks_left_out, 2);
        assert_eq!(v.actors.len(), MAX_ACTORS);
        let d = timeline_detail(&f, &f.current, TICK);
        assert_eq!((d.actors.len(), d.actors_left_out), (MAX_DETAIL_ACTORS, 3));
    }
}
