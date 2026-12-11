//! Fight records: what a fight is made of, as the core's own events, so a saved fight can be made again
//! (by this version's rules, or a later one's).
//!
//! A record is a snapshot taken as the fight's first hit is about to be counted (the zone, who is who,
//! skill grades, status effects on, skill uses just before), then the events of the fight that can change it or who is who in
//! it, until it closes. Both are length-delimited `v1::Event`s; feeding them to a fresh [`Fights`] gives the
//! fight again ([`replay`]).

use crate::{Fights, LEAD_IN};
use mmk_proto::Message;
use mmk_proto::v1::{self, ActorKind, event::Kind};
use std::collections::HashSet;

/// Version of the encoding of snapshots and events (1 was the core's own records; 3: contract 1.22 moved what a hit
/// came from out of `Hit.skill`, so records of 2 would read every hit as of no skill).
/// (Format counter, not a release version: CONTRIBUTING.md.)
pub const CODEC_VERSION: u16 = 3;
/// Version of how events turn into numbers: the fingerprint of the code that does it (build.rs), so what was worked
/// out from records by other code (summaries) is worked out again. Compared for equality only: it has no order.
pub const RULES_VERSION: u64 = include!(concat!(env!("OUT_DIR"), "/rules_version.rs"));

/// What recording gives, in order.
#[derive(Debug, PartialEq)]
pub enum Out {
    /// Fight `id` started at `start` (time of its first hit); `snapshot` is where its events start from.
    Open {
        id: u32,
        start: f64,
        snapshot: Vec<u8>,
    },
    /// More of fight `id`'s events, to append to those before.
    Events { id: u32, bytes: Vec<u8>, count: u32 },
    /// Fight `id` closed: no more events.
    Close { id: u32 },
    /// Fight `id` closed and is not kept (`Fights::split`): what was recorded of it is to be thrown away.
    Discard { id: u32 },
}

/// Records the fight being tracked (part of [`Fights`]).
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    /// The fight being recorded, and its events not yet taken.
    open: Option<(u32, Vec<u8>, u32)>,
    out: Vec<Out>,
}

impl Recorder {
    pub(crate) fn open(&mut self, id: u32, start: f64, snapshot: &[v1::Event]) {
        self.close(true);
        self.out.push(Out::Open {
            id,
            start,
            snapshot: encode(snapshot),
        });
        self.open = Some((id, vec![], 0));
    }

    pub(crate) fn close(&mut self, keep: bool) {
        self.flush();
        if let Some((id, ..)) = self.open.take() {
            self.out.push(if keep {
                Out::Close { id }
            } else {
                Out::Discard { id }
            });
        }
    }

    /// Fight `id`, closed and kept before, is not to be: what was saved of it is thrown away.
    pub(crate) fn discard(&mut self, id: u32) {
        self.out.push(Out::Discard { id });
    }

    pub(crate) fn is_open(&self, id: u32) -> bool {
        self.open.as_ref().is_some_and(|o| o.0 == id)
    }

    pub(crate) fn event(&mut self, e: &v1::Event) {
        if let Some((_, b, n)) = &mut self.open {
            e.encode_length_delimited(b).expect("a Vec grows");
            *n += 1;
        }
    }

    fn flush(&mut self) {
        if let Some((id, b, n)) = &mut self.open {
            if *n > 0 {
                self.out.push(Out::Events {
                    id: *id,
                    bytes: std::mem::take(b),
                    count: std::mem::take(n),
                });
            }
        }
    }

    /// What was recorded since last asked, in order.
    pub(crate) fn take(&mut self) -> Vec<Out> {
        self.flush();
        std::mem::take(&mut self.out)
    }
}

impl Fights {
    /// Record each fight from now on ([`Fights::take_records`]), or stop.
    pub fn set_recording(&mut self, on: bool) {
        match (on, self.rec.is_some()) {
            (true, false) => self.rec = Some(Recorder::default()),
            (false, true) => self.rec = None,
            _ => {}
        }
    }

    /// What was recorded since last asked, in order.
    pub fn take_records(&mut self) -> Vec<Out> {
        self.rec.as_mut().map_or_else(Vec::new, |r| r.take())
    }

    /// Where the fight whose first hit comes at `t` starts from: the zone, who is who, grades, and the skill
    /// uses just before.
    pub(crate) fn snapshot(&self, t: f64) -> Vec<v1::Event> {
        let ev = |k| v1::Event { kind: Some(k) };
        let mut v = vec![];
        if let Some(z) = self.zone {
            v.push(ev(Kind::Zone(v1::Zone { t, zone: z })));
        }
        let r = &self.roster;
        let mut ids: Vec<u64> = r
            .names
            .keys()
            .chain(r.self_ids.iter())
            .chain(r.npc_kinds.keys())
            .chain(r.companions.keys())
            .chain(r.pets.keys())
            .chain(r.jobs.keys())
            .chain(r.attack.keys())
            .chain(r.defence.keys())
            .chain(r.hp_hidden.iter())
            .copied()
            .collect();
        ids.sort_unstable();
        ids.dedup();
        v.extend(ids.into_iter().map(|id| ev(Kind::Actor(r.actor(t, id)))));
        if !r.grades.is_empty() {
            v.push(ev(Kind::SkillGrades(v1::SkillGrades {
                grades: r.grades.clone(),
            })));
        }
        // Status effects already on, in the order they came.
        let mut on: Vec<&v1::Effect> = self.effects.values().collect();
        on.sort_by(|a, b| {
            a.t.total_cmp(&b.t)
                .then(a.entity.cmp(&b.entity))
                .then(a.instance.cmp(&b.instance))
        });
        v.extend(on.into_iter().map(|x| ev(Kind::Effect(x.clone()))));
        v.extend(
            self.lead
                .iter()
                .filter(|l| t - l.0 <= LEAD_IN)
                .map(|&(lt, src, skill)| ev(Kind::Cast(v1::Cast { t: lt, src, skill }))),
        );
        v
    }

    /// Add `e` (just handled) to the fight being recorded, when it can still change that fight's numbers or
    /// who is who in it. `corrected`: a HitCorrected that named one of its hits.
    pub(crate) fn record(&mut self, e: &v1::Event, corrected: bool) {
        let f = &self.current;
        if !self.rec.as_ref().is_some_and(|r| r.is_open(f.id)) {
            return;
        }
        let live = |t: f64| !f.is_empty() && t - f.active <= self.idle;
        let in_fight = |id: &u64| {
            f.actors.contains_key(id) || f.actors.values().any(|a| a.targets.contains_key(id))
        };
        // Also the owners of pets in it (who may have fought through them only).
        let ours = |id: &u64| {
            in_fight(id)
                || self
                    .roster
                    .pets
                    .iter()
                    .any(|(pet, (owner, _))| owner == id && in_fight(pet))
        };
        let keep = match e.kind.as_ref() {
            Some(Kind::Hit(_)) => true,
            Some(Kind::HitCorrected(_)) => corrected,
            Some(Kind::Cast(c)) => live(c.t),
            // For why a hit did what it did; they change no numbers. On anyone: who is hit later in the
            // fight may have had it put on before.
            Some(Kind::Effect(x)) => live(x.t),
            Some(Kind::EffectEnd(x)) => live(x.t),
            Some(Kind::Actor(a)) => live(a.t) || ours(&a.id) || a.owner.is_some_and(|o| ours(&o)),
            Some(Kind::IdChanged(x)) => live(x.t) || ours(&x.old) || ours(&x.new),
            Some(Kind::SkillGrades(_)) => true,
            // A zone change closes the fight; the rest is not about fights. Every kind is named, so one added to the
            // contract does not compile until it is decided whether fights keep it.
            Some(
                Kind::Zone(_)
                | Kind::Status(_)
                | Kind::RawPacket(_)
                | Kind::Joined(_)
                | Kind::SelfNamed(_)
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
                | Kind::PositionGone(_)
                | Kind::CoreReset(_),
            )
            | None => false,
        };
        if keep {
            self.rec.as_mut().unwrap().event(e);
        }
    }
}

/// When `e` happened (seconds, packet time); None for a kind that does not tell. Every kind is named, so one added to
/// the contract does not compile until it is placed here.
pub fn time(e: &v1::Event) -> Option<f64> {
    Some(match e.kind.as_ref()? {
        Kind::Zone(x) => x.t,
        Kind::Actor(x) => x.t,
        Kind::IdChanged(x) => x.t,
        Kind::Hit(x) => x.t,
        Kind::Cast(x) => x.t,
        Kind::Effect(x) => x.t,
        Kind::EffectEnd(x) => x.t,
        Kind::SelfNamed(x) => x.t,
        Kind::Missions(x) => x.t,
        Kind::Records(x) => x.t,
        Kind::GuildChat(x) => x.t,
        Kind::Character(x) => x.t,
        Kind::SelfIdentity(x) => x.t,
        Kind::Positions(x) => x.t,
        Kind::PartyRoster(x) => x.t,
        Kind::MapObject(x) => x.t,
        Kind::MapObjectGone(x) => x.t,
        Kind::PlaceSeen(x) => x.t,
        Kind::PositionGone(x) => x.t,
        Kind::CoreReset(x) => x.t,
        Kind::Status(_)
        | Kind::HitCorrected(_)
        | Kind::SkillGrades(_)
        | Kind::RawPacket(_)
        | Kind::Joined(_)
        | Kind::CaptureEnded(_) => return None,
    })
}

pub(crate) fn encode(events: &[v1::Event]) -> Vec<u8> {
    let mut b = vec![];
    for e in events {
        e.encode_length_delimited(&mut b).expect("a Vec grows");
    }
    b
}

/// The events in `b`. One of a kind this build does not know (no kind once decoded) is an error: the app drops those
/// as they come from the core (counted and logged), so a record never holds one, and none is read past.
pub fn decode(mut b: &[u8]) -> Result<Vec<v1::Event>, String> {
    let mut v = vec![];
    while !b.is_empty() {
        let e = v1::Event::decode_length_delimited(&mut b)
            .map_err(|e| format!("event {}: {e}", v.len()))?;
        if e.kind.is_none() {
            return Err(format!("event {}: of a kind not known", v.len()));
        }
        v.push(e);
    }
    Ok(v)
}

/// The fight a record is of, numbered `id`, made again with the `idle` time it was made with: the returned
/// `current` (empty for a record cut off before its first hit was written). Its hits are kept.
pub fn replay(snapshot: &[u8], events: &[u8], id: u32, idle: f64) -> Result<Fights, String> {
    // No field zones: a record holds only hits that were counted.
    let mut f = Fights::new(idle);
    f.keep_hits();
    f.number_from(id);
    for e in decode(snapshot)?.iter().chain(&decode(events)?) {
        f.event(e);
    }
    Ok(f)
}

/// `b`'s events with `change` applied to each Actor; None when none changed.
fn map_actors(
    b: &[u8],
    mut change: impl FnMut(&mut v1::Actor) -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let mut evs = decode(b)?;
    let mut changed = false;
    for e in &mut evs {
        if let Some(Kind::Actor(a)) = &mut e.kind {
            changed |= change(a);
        }
    }
    Ok(changed.then(|| encode(&evs)))
}

/// Our character's name, learned after the fight was saved: given to our own ids that have none.
/// None when nothing changed.
pub fn name_self(
    snapshot: &[u8],
    events: &[u8],
    name: &str,
    job: Option<u32>,
) -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
    let mut f = |a: &mut v1::Actor| {
        if a.kind != ActorKind::Self_ as i32 || a.name.is_some() {
            return false;
        }
        a.name = Some(name.to_string());
        a.job = a.job.or(job);
        true
    };
    let s = map_actors(snapshot, &mut f)?;
    let e = map_actors(events, &mut f)?;
    if s.is_none() && e.is_none() {
        return Ok(None);
    }
    Ok(Some((
        s.unwrap_or_else(|| snapshot.to_vec()),
        e.unwrap_or_else(|| events.to_vec()),
    )))
}

/// The snapshot with only who takes part in the fight: those hitting or hit, using skills, our own, and the
/// pets and owners of those.
pub fn trim(snapshot: &[u8], events: &[u8]) -> Result<Vec<u8>, String> {
    let snap = decode(snapshot)?;
    let mut used: HashSet<u64> = HashSet::new();
    for e in snap.iter().chain(&decode(events)?) {
        match e.kind.as_ref() {
            Some(Kind::Hit(h)) => used.extend([h.src, h.dst]),
            Some(Kind::Cast(c)) => {
                used.insert(c.src);
            }
            Some(Kind::Actor(a)) if a.kind == ActorKind::Self_ as i32 => {
                used.insert(a.id);
            }
            Some(Kind::IdChanged(x)) => used.extend([x.old, x.new]),
            // Who takes part is told by the above alone: each kind listed, so a kind added to the contract is
            // decided here (it does not compile until it is).
            Some(
                Kind::Actor(_)
                | Kind::Status(_)
                | Kind::Zone(_)
                | Kind::HitCorrected(_)
                | Kind::Effect(_)
                | Kind::EffectEnd(_)
                | Kind::SkillGrades(_)
                | Kind::RawPacket(_)
                | Kind::Joined(_)
                | Kind::SelfNamed(_)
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
                | Kind::PositionGone(_)
                | Kind::CoreReset(_),
            ) => {}
            None => unreachable!("decode refuses an event with no kind"),
        }
    }
    // Pets of those taking part, and the owners of pets that do.
    for e in &snap {
        if let Some(Kind::Actor(a)) = &e.kind {
            if let Some(o) = a.owner.filter(|o| used.contains(&a.id) || used.contains(o)) {
                used.extend([a.id, o]);
            }
        }
    }
    let kept: Vec<v1::Event> = snap
        .into_iter()
        .filter(|e| match &e.kind {
            Some(Kind::Actor(a)) => used.contains(&a.id),
            Some(Kind::Effect(x)) => used.contains(&x.entity),
            // Kept whoever they are about: each kind listed, as above.
            Some(
                Kind::Status(_)
                | Kind::Zone(_)
                | Kind::IdChanged(_)
                | Kind::Hit(_)
                | Kind::HitCorrected(_)
                | Kind::Cast(_)
                | Kind::EffectEnd(_)
                | Kind::SkillGrades(_)
                | Kind::RawPacket(_)
                | Kind::Joined(_)
                | Kind::SelfNamed(_)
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
                | Kind::PositionGone(_)
                | Kind::CoreReset(_),
            ) => true,
            None => unreachable!("decode refuses an event with no kind"),
        })
        .collect();
    Ok(encode(&kept))
}

#[cfg(test)]
mod time_tests {
    use super::*;

    #[test]
    fn an_event_tells_its_time_or_none() {
        let ev = |k| v1::Event { kind: Some(k) };
        assert_eq!(
            time(&ev(Kind::Cast(v1::Cast {
                t: 2.5,
                ..Default::default()
            }))),
            Some(2.5)
        );
        assert_eq!(
            time(&ev(Kind::Missions(v1::Missions {
                t: 7.0,
                ..Default::default()
            }))),
            Some(7.0)
        );
        assert_eq!(
            time(&ev(Kind::HitCorrected(v1::HitCorrected::default()))),
            None
        );
        assert_eq!(time(&v1::Event { kind: None }), None);
    }

    /// An event of a kind not known (here one with no kind at all, as one of a newer contract decodes) is not read
    /// past: the record is an error, saying which event.
    #[test]
    fn an_event_of_a_kind_not_known_is_an_error() {
        let zone = v1::Event {
            kind: Some(Kind::Zone(v1::Zone { t: 1.0, zone: 3 })),
        };
        assert_eq!(
            decode(&encode(std::slice::from_ref(&zone))),
            Ok(vec![zone.clone()])
        );
        let b = encode(&[zone, v1::Event { kind: None }]);
        assert_eq!(decode(&b), Err("event 1: of a kind not known".to_string()));
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    include!("../fingerprint.rs");

    #[test]
    fn the_rules_version_is_the_fingerprint_of_the_code_that_makes_numbers() {
        let files = rules_files(std::path::Path::new(env!("CARGO_MANIFEST_DIR")));
        assert!(files.iter().any(|(n, _)| n == "src/calc.rs"));
        assert!(files.iter().any(|(n, _)| n == "../proto/proto/mmk.proto"));
        // What build.rs compiled in is what the files say now (it ran again when they changed).
        assert_eq!(RULES_VERSION, fingerprint_of(&files));
    }

    #[test]
    fn line_ends_do_not_count_and_any_other_byte_does() {
        let one =
            |name: &str, text: &str| fingerprint_of(&[(name.into(), text.as_bytes().to_vec())]);
        assert_eq!(one("a", "x\r\ny\r\n"), one("a", "x\ny\n"));
        assert_eq!(lf(b"\r\r\n\r"), b"\r\n\r");
        assert_ne!(one("a", "x\ny"), one("a", "x\nz"));
        assert_ne!(one("a", "x"), one("b", "x"));
        // Text moved from one file to the next.
        let two = |a: &str, b: &str| {
            fingerprint_of(&[
                ("a".into(), a.as_bytes().to_vec()),
                ("b".into(), b.as_bytes().to_vec()),
            ])
        };
        assert_ne!(two("xy", ""), two("x", "y"));
    }

    /// The bytes records are made of: a change of them (how events are framed, or how the contract encodes an event)
    /// makes records of the old codec read wrongly, so it needs a new `CODEC_VERSION`.
    #[test]
    fn a_change_of_the_encoding_needs_a_new_codec_version() {
        let e = v1::Event {
            kind: Some(Kind::SkillGrades(v1::SkillGrades {
                grades: [(7, 3)].into(),
            })),
        };
        assert_eq!(
            (
                CODEC_VERSION,
                mmk_proto::CONTRACT_MAJOR,
                encode(&[e.clone(), e])
            ),
            (3, 1, ENCODED.to_vec()),
            "the encoding or the contract's major version changed: raise CODEC_VERSION, then set this test's \
             expected values to the new ones"
        );
    }
    /// Two events, each its length then the event (`SkillGrades`: field 11, one map entry 7 → 3).
    const ENCODED: &[u8] = &[8, 90, 6, 10, 4, 8, 7, 16, 3, 8, 90, 6, 10, 4, 8, 7, 16, 3];

    /// Enums a recorded field holds by number rather than as its type (so no field names them), with the field:
    /// their values are part of what is recorded.
    const BY_NUMBER: [(&str, &str); 1] = [("Hit.flags", "HitMark")];
    /// Enums the recorded messages' comments name that no recorded field holds, by number or otherwise (an
    /// `IconKind` names which icons a name is of; the name is recorded, not the kind).
    const NAMED_ONLY: [&str; 1] = ["IconKind"];

    /// What a record's bytes mean is the contract's `Event` and every message it holds: for each, its fields by
    /// number with their wire kind (a scalar's type, `enum <name>`, `message <name>`, or a map's), read from
    /// mmk.proto, and each enum those fields use, its values by number with their names. Names of fields do not
    /// count (renaming one keeps the bytes); a field moved, removed, retyped or added does, and so does an enum value
    /// renumbered (its number in old records now means another), added, removed or renamed (whether a renamed value
    /// still means the same, this cannot tell).
    fn record_schema(proto: &str) -> String {
        schema_and_named(proto).0
    }

    /// [`record_schema`], and the enums the recorded messages' comments name that no recorded field has as its type.
    fn schema_and_named(proto: &str) -> (String, std::collections::BTreeSet<String>) {
        // Each top-level message's and enum's lines (none of them nests another).
        let mut bodies = std::collections::BTreeMap::<&str, Vec<&str>>::new();
        let mut enums = std::collections::BTreeMap::<&str, Vec<&str>>::new();
        let mut cur: Option<(bool, &str)> = None;
        for l in proto.lines() {
            let head = |kw: &str| l.strip_prefix(kw).and_then(|r| r.split_whitespace().next());
            if let Some(name) = head("message ") {
                cur = Some((false, name));
                bodies.insert(name, vec![]);
            } else if let Some(name) = head("enum ") {
                cur = Some((true, name));
                enums.insert(name, vec![]);
            } else if l == "}" {
                cur = None;
            } else if let Some((is_enum, m)) = cur {
                let to = if is_enum { &mut enums } else { &mut bodies };
                to.get_mut(m).unwrap().push(l.trim());
            }
        }
        let mut used_enums = std::collections::BTreeSet::new();
        let mut named = std::collections::BTreeSet::new();
        let mut kind = |t: &str| -> String {
            if enums.contains_key(t) {
                used_enums.insert(t.to_string());
                format!("enum {t}")
            } else if bodies.contains_key(t) {
                format!("message {t}")
            } else {
                t.into()
            }
        };
        let mut out = String::new();
        let (mut todo, mut seen) = (vec!["Event".to_string()], HashSet::new());
        while let Some(m) = todo.pop() {
            if !seen.insert(m.clone()) {
                continue;
            }
            let body = bodies
                .get(m.as_str())
                .unwrap_or_else(|| panic!("mmk.proto: no message {m}"));
            // An enum a field holds by number rather than as its type (`Hit.flags`: bit n for HitMark n) is named
            // in the message's comments ([`BY_NUMBER`] says which are recorded).
            for l in body {
                if let Some((_, said)) = l.split_once("//") {
                    named.extend(
                        said.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                            .filter(|w| enums.contains_key(w))
                            .map(str::to_string),
                    );
                }
            }
            let mut fields: Vec<(u32, String)> = vec![];
            for (ty, num) in body.iter().filter_map(|l| field_of(l)) {
                let (label, inner, close) =
                    match ty.strip_prefix("map<").and_then(|r| r.strip_suffix('>')) {
                        Some(kv) => {
                            let (k, v) = kv.split_once(',').unwrap();
                            (format!("map<{},", k.trim()), v.trim(), ">")
                        }
                        None => match ty.rsplit_once(' ') {
                            Some((l, t)) => (l.to_string(), t, ""),
                            None => (String::new(), ty, ""),
                        },
                    };
                if bodies.contains_key(inner) {
                    todo.push(inner.to_string());
                }
                fields.push((
                    num,
                    format!("{label} {}{close}", kind(inner)).trim().to_string(),
                ));
            }
            fields.sort();
            out += &format!("{m}: {fields:?}\n");
        }
        let named: std::collections::BTreeSet<String> =
            named.difference(&used_enums).cloned().collect();
        used_enums.extend(BY_NUMBER.iter().map(|(_, e)| e.to_string()));
        for e in &used_enums {
            let mut values: Vec<(i32, &str)> = enums[e.as_str()]
                .iter()
                .filter_map(|l| {
                    let l = l.split("//").next()?.trim();
                    let (name, num) = l.strip_suffix(';')?.split_once('=')?;
                    let name = name.trim();
                    (!name.starts_with("reserved") && !name.starts_with("option "))
                        .then_some((num.trim().parse().ok()?, name))
                })
                .collect();
            values.sort();
            out += &format!("enum {e}: {values:?}\n");
        }
        (out, named)
    }

    /// `<type> <name> = <number>;` (with `repeated`/`optional`, or a map): the type and the number.
    fn field_of(l: &str) -> Option<(&str, u32)> {
        let l = l.split("//").next()?.trim();
        let (lhs, num) = l.strip_suffix(';')?.rsplit_once('=')?;
        let num: u32 = num.trim().parse().ok()?;
        let lhs = lhs.trim();
        if lhs.starts_with("reserved ") || lhs.starts_with("option ") {
            return None;
        }
        let (ty, _name) = lhs.rsplit_once(' ')?;
        Some((ty.trim(), num))
    }

    /// The contract's messages a record holds are as they were when `CODEC_VERSION` was last raised: a change to
    /// them (contract 1.22 moved `Hit.skill` to `Hit.source`) reads old records wrongly, silently. Raise
    /// `CODEC_VERSION` (records of the old one are then not read), then set `RECORD_SCHEMA_FNV` to the new value.
    #[test]
    fn a_change_of_the_events_records_hold_needs_a_new_codec_version() {
        let proto = include_str!("../../proto/proto/mmk.proto");
        let schema = record_schema(proto);
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in schema.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        assert!(schema.contains("Hit: ["), "{schema}");
        assert_eq!(
            (CODEC_VERSION, format!("{h:016x}")),
            (3, RECORD_SCHEMA_FNV.to_string()),
            "the messages records hold changed: raise CODEC_VERSION, then set RECORD_SCHEMA_FNV to the new value.\n{schema}"
        );
    }
    const RECORD_SCHEMA_FNV: &str = "5551ebc6a28884ed";

    /// The guard above notices what moved C2: `Hit.skill` (5) as 1.21 had it.
    #[test]
    fn the_record_schema_guard_sees_a_hit_field_moved() {
        let proto = include_str!("../../proto/proto/mmk.proto");
        let now = record_schema(proto);
        let old = record_schema(&proto.replacen("HitSource source = 10;", "uint32 skill = 5;", 1));
        assert_ne!(now, old);
        // A field renamed only: the same bytes, the same schema.
        let renamed =
            record_schema(&proto.replacen("HitSource source = 10;", "HitSource from = 10;", 1));
        assert_eq!(now, renamed);
        // An enum's values renumbered (two swapped): old records' numbers now mean the other.
        let swapped = record_schema(
            &proto
                .replacen("ACTOR_KIND_PLAYER = 2;", "ACTOR_KIND_PLAYER = 3;", 1)
                .replacen("ACTOR_KIND_NPC = 3;", "ACTOR_KIND_NPC = 2;", 1),
        );
        assert_ne!(now, swapped);
        // Every enum the recorded messages' comments name, with no recorded field of its type, is either recorded
        // by number (its values in the guard) or said not to be recorded: a new one is decided here.
        let (_, named) = schema_and_named(proto);
        let decided: std::collections::BTreeSet<String> = BY_NUMBER
            .iter()
            .map(|(_, e)| e.to_string())
            .chain(NAMED_ONLY.iter().map(|e| e.to_string()))
            .collect();
        assert_eq!(
            named, decided,
            "enums named in the recorded messages: add each to BY_NUMBER or NAMED_ONLY"
        );
        // An enum recorded by number, not as a field's type: Hit.flags holds bit n for HitMark n.
        let marks_swapped = record_schema(
            &proto
                .replacen("HIT_MARK_ON_BROKEN = 1;", "HIT_MARK_ON_BROKEN = 2;", 1)
                .replacen("HIT_MARK_BREAK = 2;", "HIT_MARK_BREAK = 1;", 1),
        );
        assert_ne!(now, marks_swapped);
    }
}
