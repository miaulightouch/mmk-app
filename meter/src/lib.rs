//! Fights from the core's facts ([`mmk_proto::v1::Event`]): where one fight ends and the next begins, and
//! each fight's numbers (per actor and skill, over time), breaks, skill uses and who was who in it.
//!
//! The core tells what happened; everything made of it is here.

pub mod calc;
pub mod feed;
mod fight;
pub mod hits;
pub mod record;
mod roster;
pub mod view;

pub use fight::{ActorStats, Fight, Hit, SkillStats};
pub use roster::Roster;

use mmk_proto::v1::{self, event::Kind};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Width of a timeline slot, in seconds. Views add slots up to the resolution they show.
pub const TICK: f64 = 0.1;
/// Skill uses this long (seconds) before a fight's first hit belong to it.
pub(crate) const LEAD_IN: f64 = 3.0;
/// A boss first hit this long (seconds) after our side last hit anything starts a fight of its own: bosses wait
/// for everyone to come in, which the idle time alone does not always tell from a pause.
pub const BOSS_WAIT: f64 = 10.0;
/// Hit flag: the hit killed its target.
const KILLED: u64 = 1 << v1::HitMark::Killed as u64;
/// Seconds past the idle time that [`Fights::close_idle`] waits (the clock there is not the packets').
const IDLE_GRACE: f64 = 0.5;

/// The skill id the meter keeps a hit under (`Hit.skill`, views, the UI's names) for extra damage of no skill or
/// status effect ([`v1::HitSource`]'s `extra`).
pub const EXTRA_SKILL: u32 = 1;
/// Set in the skill id the meter keeps a status effect's damage under: the other bits are the effect's key.
pub const EFFECT_SKILL: u32 = 1 << 31;

/// The skill id the meter keeps a hit under, from where the core says its damage comes from (0: not known).
pub fn skill_of(source: Option<&v1::HitSource>) -> u32 {
    use v1::hit_source::Of;
    match source.and_then(|s| s.of.as_ref()) {
        Some(Of::Skill(k)) => *k,
        Some(Of::Effect(k)) => EFFECT_SKILL | k,
        Some(Of::Extra(_)) => EXTRA_SKILL,
        None => 0,
    }
}

/// Where a hit's damage comes from, for a skill id the meter keeps (the other way from [`skill_of`]). Only tests
/// make hits by the meter's skill id; the app only reads the core's.
#[cfg(test)]
pub(crate) fn source_of(skill: u32) -> Option<v1::HitSource> {
    use v1::hit_source::Of;
    let of = match skill {
        0 => return None,
        EXTRA_SKILL => Of::Extra(v1::ExtraDamage {}),
        s if s & EFFECT_SKILL != 0 => Of::Effect(s & !EFFECT_SKILL),
        s => Of::Skill(s),
    };
    Some(v1::HitSource { of: Some(of) })
}

/// What an event changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// The current fight's numbers, or who is who in it, changed.
    pub updated: bool,
    /// The fight before was closed (moved to `done`).
    pub closed: bool,
}

/// Splits hits into fights separated by `idle` seconds without a hit that keeps them going
/// ([`Fights::keeps_going`]), or by a change of zone.
pub struct Fights {
    pub idle: f64,
    /// Open-world field zones, whose hits are not counted unless `record_fields`.
    pub fields: HashSet<u32>,
    pub record_fields: bool,
    /// Zones of the fields' boss maps: always counted, whatever `record_fields`; the idle time counts as in a field
    /// ([`Fights::keeps_going`]).
    pub field_boss_zones: HashSet<u32>,
    /// Monster keys the game ranks as a boss. What was fought on the way to one and the boss are two fights:
    /// the current fight closes when one is first hit `BOSS_WAIT` or longer after our side's last hit. Once a
    /// boss was hit in a fight, pauses (to dodge what it does) split nothing but by the idle time.
    pub bosses: HashSet<u32>,
    /// Those of `bosses` that are bosses of a field. One killed is the end of its fight: the next of its kind,
    /// met again right away with no wait, starts a new one. (Other bosses come with several things of one kind.)
    pub field_bosses: HashSet<u32>,
    /// In the current fight: when our side last hit, whether a boss was hit, and the kinds of the bosses killed.
    ours_last: Option<f64>,
    boss_hit: bool,
    bosses_killed: HashSet<u32>,
    /// The bosses of a field hit in the current fight, by entity.
    field_bosses_hit: HashSet<u64>,
    /// Oldest finished fights are dropped beyond this many.
    pub keep: usize,
    /// Keep every hit of each fight (`Fight::hits`).
    keep_hits: bool,
    pub current: Fight,
    pub done: Vec<Fight>,
    next_id: u32,
    /// Who is who in the zone we are in; shared with the fights closed in it until it changes.
    pub roster: Arc<Roster>,
    /// Zone key of the zone we are in.
    pub zone: Option<u32>,
    /// Recent skill uses outside any running fight: (time, entity, skill).
    pub(crate) lead: Vec<(f64, u64, u32)>,
    /// Records each fight, when on (`set_recording`).
    pub(crate) rec: Option<record::Recorder>,
    /// The fights closed last, oldest first, whose own character has no name yet: of those in `done`.
    unnamed: Vec<u32>,
    /// The fights kept (in `done`, and only while there) while which character is ours was not known, oldest
    /// first: told once it is (`rejudge`).
    unjudged: Vec<u32>,
    /// The current fight, when `close_idle` found it worth keeping (not asked again).
    judged_idle: Option<u32>,
    /// Fights whose own character got its name only later, since last asked: (fight, name, job).
    named: Vec<(u32, String, Option<u32>)>,
    /// Corrections of hits no longer in the current fight (left as they were).
    pub late: u32,
    /// Status effects on now, by (entity, instance), while recording: a record starts with them.
    pub(crate) effects: HashMap<(u64, u64), v1::Effect>,
}

impl Fights {
    pub fn new(idle: f64) -> Self {
        Self {
            idle,
            fields: HashSet::new(),
            record_fields: false,
            field_boss_zones: HashSet::new(),
            bosses: HashSet::new(),
            field_bosses: HashSet::new(),
            ours_last: None,
            boss_hit: false,
            bosses_killed: HashSet::new(),
            field_bosses_hit: HashSet::new(),
            keep: 100,
            keep_hits: false,
            current: Fight::new(1, None),
            done: vec![],
            next_id: 2,
            roster: Arc::default(),
            zone: None,
            lead: vec![],
            rec: None,
            unnamed: vec![],
            unjudged: vec![],
            judged_idle: None,
            named: vec![],
            late: 0,
            effects: HashMap::new(),
        }
    }

    /// Keep every hit of each fight from the next one on (of the current one too, while it has none).
    pub fn keep_hits(&mut self) {
        self.keep_hits = true;
        if self.current.is_empty() {
            self.current.hits.get_or_insert_with(Vec::new);
        }
    }

    /// Number fights from `id` on (e.g. after those kept by an earlier run).
    pub fn number_from(&mut self, id: u32) {
        self.current.id = id;
        self.next_id = id + 1;
    }

    /// Whether `f`, closing, is not worth keeping: a fight is ours when our own character hit in it, and one hit
    /// is no fight. Where which character is ours is not known, one hit by our whole side is none either: also
    /// in a zone not known (its start was not seen), where the one told as ours may be of the zone before.
    fn passing(&self, f: &Fight) -> bool {
        let r = &self.roster;
        match self.self_known(f) {
            true => {
                r.self_ids
                    .iter()
                    .filter_map(|id| f.actors.get(id))
                    .map(|a| a.hits)
                    .sum::<u32>()
                    <= 1
            }
            false => view::shown_numbers(self, f).hits == 1,
        }
    }

    /// Whether which character is ours is known for `f`, closing now (see `passing`).
    fn self_known(&self, f: &Fight) -> bool {
        f.zone.is_some() && !self.roster.self_ids.is_empty()
    }

    /// Close the current fight (if it has hits) and start a fresh one. A fight not worth keeping (`passing`) is
    /// dropped, its record too: true all the same, as what is shown changed.
    pub fn split(&mut self) -> bool {
        if self.current.is_empty() {
            return false;
        }
        (self.ours_last, self.boss_hit) = (None, false);
        self.bosses_killed.clear();
        self.field_bosses_hit.clear();
        let mut fresh = Fight::new(self.next_id, self.zone);
        fresh.hits = self.keep_hits.then(Vec::new);
        self.next_id += 1;
        let mut closed = std::mem::replace(&mut self.current, fresh);
        let keep = !self.passing(&closed);
        if let Some(r) = &mut self.rec {
            r.close(keep);
        }
        if !keep {
            return true;
        }
        closed.roster = Some(self.roster.clone());
        closed.close();
        if !self.self_known(&closed) {
            self.unjudged.push(closed.id);
        }
        if self
            .roster
            .self_ids
            .iter()
            .any(|id| !self.roster.names.contains_key(id))
        {
            self.unnamed.push(closed.id);
        } else {
            self.unnamed.clear();
        }
        self.done.push(closed);
        if self.done.len() > self.keep {
            // Both lists name fights in `done` only: one dropped from it is nothing to them.
            let gone = self.done.remove(0).id;
            self.unnamed.retain(|&id| id != gone);
            self.unjudged.retain(|&id| id != gone);
        }
        true
    }

    /// As the app starts anew: the fight going on closes (true if it had hits), and where we are and who is who
    /// are not known until told again. Numbering and settings go on.
    pub fn restart(&mut self) -> bool {
        let closed = self.split();
        self.zone = None;
        self.current.zone = None;
        self.roster = Arc::default();
        self.lead.clear();
        self.effects.clear();
        self.unnamed.clear();
        closed
    }

    pub fn event(&mut self, e: &v1::Event) -> Change {
        let mut corrected = false;
        let c = self.handle(e, &mut corrected);
        if self.rec.is_some() {
            self.record(e, corrected);
        }
        c
    }

    fn handle(&mut self, e: &v1::Event, corrected: &mut bool) -> Change {
        let mut c = Change::default();
        match e.kind.as_ref() {
            Some(Kind::Zone(z)) => {
                // A fight never spans zones; ids are given anew in each, also in the zone we were in when it is
                // entered again (the same dungeon once more): the core tells a zone only when it starts.
                // Key 0: a zone not known, as before any was told.
                self.zone = (z.zone != 0).then_some(z.zone);
                c.updated = true;
                c.closed = self.split();
                self.current.zone = self.zone;
                let grades = std::mem::take(&mut Arc::make_mut(&mut self.roster).grades);
                self.roster = Arc::new(Roster {
                    grades,
                    ..Default::default()
                });
                self.lead.clear();
                self.effects.clear();
            }
            Some(Kind::CoreReset(_)) => {
                // The core forgot who is who and where we are (as at the start of a capture): what it tells next
                // cannot be tied to what came before, so the fight going on closes, as when the app starts anew.
                // The skill grades are the character's, kept as with a zone.
                c.updated = true;
                c.closed = self.split();
                self.zone = None;
                self.current.zone = None;
                let grades = std::mem::take(&mut Arc::make_mut(&mut self.roster).grades);
                self.roster = Arc::new(Roster {
                    grades,
                    ..Default::default()
                });
                self.lead.clear();
                self.effects.clear();
                self.unnamed.clear();
            }
            Some(Kind::Actor(a)) => {
                Arc::make_mut(&mut self.roster).learn(a);
                c.updated =
                    self.current.actors.contains_key(&a.id) || self.roster.self_ids.contains(&a.id);
            }
            Some(Kind::IdChanged(x)) => {
                if x.old != x.new {
                    Arc::make_mut(&mut self.roster).rename(x.old, x.new);
                    self.current.rename(x.old, x.new);
                    if self.field_bosses_hit.remove(&x.old) {
                        self.field_bosses_hit.insert(x.new);
                    }
                    let moved: Vec<(u64, u64)> = self
                        .effects
                        .keys()
                        .filter(|k| k.0 == x.old)
                        .copied()
                        .collect();
                    for k in moved {
                        let mut v = self.effects.remove(&k).unwrap();
                        v.entity = x.new;
                        self.effects.insert((x.new, k.1), v);
                    }
                    for l in &mut self.lead {
                        if l.1 == x.old {
                            l.1 = x.new;
                        }
                    }
                    c.updated = self.current.actors.contains_key(&x.new);
                }
            }
            Some(Kind::SkillGrades(g)) => {
                Arc::make_mut(&mut self.roster)
                    .grades
                    .extend(g.grades.iter().map(|(k, v)| (*k, *v)));
            }
            Some(Kind::SelfNamed(n)) => {
                c.closed = self.rejudge(&n.name);
                self.name_earlier(&n.name, n.job);
            }
            Some(Kind::Cast(x)) => {
                let f = &self.current;
                if !f.is_empty() && x.t - f.active <= self.idle {
                    self.current.cast(x.t, x.src, x.skill);
                    // Shown live too, also a use that hits nothing.
                    c.updated = true;
                } else {
                    self.lead.retain(|&(t, _, _)| x.t - t <= LEAD_IN);
                    self.lead.push((x.t, x.src, x.skill));
                }
            }
            Some(Kind::Hit(h)) => {
                if self.untracked() {
                    return c;
                }
                c.closed = self.close_if_idle(h.t);
                // Our side's hits: not a monster's (those on our side are told as companions or pets).
                let r = &self.roster;
                let ours = !r.npc_kinds.contains_key(&h.src)
                    || r.companions.contains_key(&h.src)
                    || r.pets.contains_key(&h.src);
                if ours {
                    let kind = r
                        .npc_kinds
                        .get(&h.dst)
                        .copied()
                        .filter(|k| self.bosses.contains(k));
                    let boss = kind.is_some();
                    let waited =
                        !self.boss_hit && self.ours_last.is_some_and(|t| h.t - t >= BOSS_WAIT);
                    // Another one of the kind: the one killed may be hit on in the same instant, after the killing hit.
                    let again = kind.is_some_and(|k| self.bosses_killed.contains(&k))
                        && !self.field_bosses_hit.contains(&h.dst);
                    if boss && (waited || again) {
                        c.closed |= self.split();
                    }
                    self.ours_last = Some(h.t);
                    self.boss_hit |= boss;
                    if let Some(k) = kind.filter(|k| self.field_bosses.contains(k)) {
                        self.field_bosses_hit.insert(h.dst);
                        if h.flags & KILLED != 0 {
                            self.bosses_killed.insert(k);
                        }
                    }
                }
                if self.rec.is_some() && self.current.is_empty() {
                    let snapshot = self.snapshot(h.t);
                    let id = self.current.id;
                    if let Some(rec) = self.rec.as_mut() {
                        rec.open(id, h.t, &snapshot);
                    }
                }
                self.take_lead(h.t);
                let first = self.current.is_empty();
                let going = self.keeps_going(h);
                self.current.hit(h);
                if first || going {
                    self.current.active = h.t;
                }
                c.updated = true;
            }
            Some(Kind::Effect(x)) if self.rec.is_some() => {
                self.effects.insert((x.entity, x.instance), *x);
            }
            Some(Kind::EffectEnd(x)) => {
                self.effects.remove(&(x.entity, x.instance));
            }
            Some(Kind::HitCorrected(x)) => {
                if self.current.correct(x.seq, skill_of(x.source.as_ref())) {
                    *corrected = true;
                    c.updated = true;
                } else {
                    self.late += 1;
                }
            }
            // Nothing for the fights in these (an effect only while recording, above): each kind listed, so a kind
            // added to the contract is decided here (it does not compile until it is).
            Some(
                Kind::Effect(_)
                | Kind::Status(_)
                | Kind::RawPacket(_)
                | Kind::Joined(_)
                | Kind::Missions(_)
                | Kind::Records(_)
                | Kind::CaptureEnded(_)
                | Kind::GuildChat(_)
                | Kind::Character(_)
                | Kind::SelfIdentity(_)
                | Kind::Positions(_)
                | Kind::PartyRoster(_)
                | Kind::MapObject(_)
                | Kind::MapObjectGone(_)
                | Kind::PlaceSeen(_)
                | Kind::PositionGone(_),
            ) => {}
            // The app drops an event of a kind it does not know as it comes from the core (counted and logged), and
            // record::decode refuses one: none is given here.
            None => unreachable!("an event with no kind"),
        }
        c
    }

    fn untracked(&self) -> bool {
        !self.record_fields && self.in_field()
    }

    /// We are in an open-world field zone.
    fn in_field(&self) -> bool {
        self.zone.is_some_and(|z| self.fields.contains(&z))
    }

    /// We are on a field's boss map.
    fn in_field_boss_zone(&self) -> bool {
        self.zone
            .is_some_and(|z| self.field_boss_zones.contains(&z))
    }

    /// Whether `h` keeps the current fight going (the idle time counts from the last such hit). In an open-world
    /// field or on a field's boss map only the hits of our own character and its pets do, once which one is ours
    /// is known: other players fighting nearby, and monsters hitting us, do not keep a fight of ours going.
    /// Elsewhere every hit does.
    fn keeps_going(&self, h: &v1::Hit) -> bool {
        let open = self.in_field() || self.in_field_boss_zone();
        !(open && self.self_known(&self.current)) || self.roster.is_ours(h.src)
    }

    fn close_if_idle(&mut self, t: f64) -> bool {
        let f = &self.current;
        !f.is_empty() && t - f.active > self.idle && self.split()
    }

    /// The current fight is over (no hit for the idle time as of `now`, the clock of the hits' times) and not
    /// worth keeping (`passing`): drop it now, not when the next hit or zone comes. One worth keeping stays as
    /// the current fight, as shown, until then. True if it was dropped. Live only: a history made again goes by
    /// the times of its events, which give the same fights.
    pub fn close_idle(&mut self, now: f64) -> bool {
        let f = &self.current;
        if f.is_empty()
            || now - IDLE_GRACE - f.active <= self.idle
            || self.judged_idle == Some(f.id)
        {
            return false;
        }
        if self.passing(f) {
            return self.split();
        }
        self.judged_idle = Some(f.id);
        false
    }

    /// Our character's name is known now: the fights kept before, while it was not, that none of our side's
    /// players was in (all of them named, none by this name) are dropped, their records too. True if any was.
    fn rejudge(&mut self, name: &str) -> bool {
        let gone: Vec<u32> = std::mem::take(&mut self.unjudged)
            .into_iter()
            .filter(|id| {
                self.done
                    .iter()
                    .find(|f| f.id == *id)
                    .is_some_and(|f| self.not_ours(f, name))
            })
            .collect();
        if gone.is_empty() {
            return false;
        }
        self.forget(&gone);
        if let Some(r) = &mut self.rec {
            for id in gone {
                r.discard(id);
            }
        }
        true
    }

    /// Whether our side in `f` is known not to be `name`'s: it has players, each told by another name (a pet by
    /// its owner's). One not named or not known stays in doubt, as ours may be that.
    fn not_ours(&self, f: &Fight, name: &str) -> bool {
        let r = self.roster_of(f);
        let side = view::party(r, f);
        !side.is_empty()
            && side.iter().all(|(id, role, _)| {
                let who = match role {
                    view::Role::Player | view::Role::Me => Some(*id),
                    view::Role::Pet => r.pets.get(id).map(|p| p.0),
                    _ => None,
                };
                who.and_then(|w| r.names.get(&w)).is_some_and(|n| n != name)
            })
    }

    /// When the current fight is about to start, give it the skill uses just before.
    fn take_lead(&mut self, t: f64) {
        if self.current.is_empty() {
            for (lt, src, skill) in self.lead.drain(..) {
                if t - lt <= LEAD_IN {
                    self.current.cast(lt, src, skill);
                }
            }
        }
    }

    /// Our character's name, learned now, for the fights just before whose own character had none.
    fn name_earlier(&mut self, name: &str, job: Option<u32>) {
        for fight in std::mem::take(&mut self.unnamed).into_iter().rev() {
            if let Some(r) = self
                .done
                .iter_mut()
                .find(|f| f.id == fight)
                .and_then(|f| f.roster.as_mut())
            {
                let nameless: Vec<u64> = r
                    .self_ids
                    .iter()
                    .filter(|id| !r.names.contains_key(id))
                    .copied()
                    .collect();
                let r = Arc::make_mut(r);
                for id in nameless {
                    r.names.insert(id, name.to_string());
                    if let Some(j) = job {
                        r.jobs.entry(id).or_insert(j);
                    }
                }
            }
            self.named.push((fight, name.to_string(), job));
        }
    }

    /// Fights whose own character got its name only later, since last asked: (fight, name, job).
    pub fn take_named(&mut self) -> Vec<(u32, String, Option<u32>)> {
        std::mem::take(&mut self.named)
    }

    /// Who was who in `f`.
    pub fn roster_of<'a>(&'a self, f: &'a Fight) -> &'a Roster {
        f.roster.as_deref().unwrap_or(&self.roster)
    }

    /// Drop the closed fights `ids` (deleted); the current one stays.
    pub fn forget(&mut self, ids: &[u32]) {
        self.done.retain(|f| !ids.contains(&f.id));
        self.unnamed.retain(|id| !ids.contains(id));
        self.unjudged.retain(|id| !ids.contains(id));
    }

    pub fn get(&self, id: u32) -> Option<&Fight> {
        if self.current.id == id {
            return Some(&self.current);
        }
        self.done.iter().find(|f| f.id == id)
    }

    /// All fights with hits, oldest first, current last.
    pub fn all(&self) -> impl Iterator<Item = &Fight> {
        self.done
            .iter()
            .chain((!self.current.is_empty()).then_some(&self.current))
    }
}

#[cfg(test)]
mod tests;
