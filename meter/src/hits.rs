//! A fight's hits one by one, and the status effects on whoever took part around them: what the fight
//! analysis shows of why a hit did what it did. Made from a record ([crate::record]).

use crate::calc::{self, CalcData, HitCalc, HitIn};
use crate::{Fights, record};
use mmk_proto::v1::{self, event::Kind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Hits kept at most (a long fight of a strong player has a few thousand).
pub const MAX_HITS: usize = 20_000;
/// Effects kept at most.
pub const MAX_EFFECTS: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HitView {
    /// Seconds since the fight's first hit.
    pub t: f64,
    /// Place among the record's events: tells apart what came before it at the same time.
    pub seq: u32,
    pub src: u64,
    pub dst: u64,
    pub skill: u32,
    pub amount: u64,
    pub crit: bool,
    /// What the game marked the hit with: "crit", "break", "broken", "breakExtended", "killed", "multiHit",
    /// "doubleHit", "powerful", "rapid", "counter", "dot", and its element ("ice", "fire", …).
    pub tags: Vec<String>,
    /// Damage a shield took instead (not in `amount`).
    pub absorbed: u64,
    /// The hit worked out from table values ([crate::calc]): none when what it needs is not known.
    pub calc: Option<HitCalc>,
}

/// A status effect while it was on someone, with its stacks as they changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct EffectSpan {
    /// Who it was on, and who put it on (0: no one told).
    pub entity: u64,
    pub caster: u64,
    /// Status effect key.
    pub key: u32,
    /// Seconds since the fight's first hit: put on, and taken off (none: still on at the end).
    pub from: f64,
    pub to: Option<f64>,
    /// Places among the record's events of the same (see [`HitView::seq`]).
    pub from_seq: u32,
    pub to_seq: Option<u32>,
    /// Already on as the fight started: on for its first event too (whose place, 0, is also `from_seq`).
    pub before: bool,
    /// (seconds, stacks, place among the events) from then on, first when put on.
    pub stacks: Vec<(f64, u32, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HitLog {
    /// Hits by those asked for, in order: the first [`MAX_HITS`].
    pub hits: Vec<HitView>,
    /// Their hits past [`MAX_HITS`], not in `hits`.
    pub hits_left_out: u32,
    /// Effects on them and on whom they hit.
    pub effects: Vec<EffectSpan>,
    /// Effects put on anyone once [`MAX_EFFECTS`] were followed: not followed, so not in `effects` (whether they
    /// were on these is not known), and hits after them are worked out without them.
    pub effects_left_out: u32,
    /// Whether the record has effects at all.
    pub has_effects: bool,
    /// The multiplier of a critical hit the receipts are worked out with (the core's `CalcRules.crit`); `None`
    /// without the core's rules. Gear suggestions take it from here so that the app holds no number of its own.
    pub crit: Option<f64>,
}

struct Span {
    from: (f64, u32),
    /// Already on as the fight started (in the snapshot): on before its first event too.
    before: bool,
    to: Option<(f64, u32)>,
    stacks: Vec<(f64, u32, u32)>,
    entity: u64,
    caster: u64,
    key: u32,
}

/// The hits of `who` (with their pets, when asked for by their ids too) in the fight a record holds (its
/// `snapshot` and `events`, made with `idle`), and the effects on them and their targets. With the game's
/// tables (`game`), each hit is worked out too ([`HitView::calc`]).
pub fn hit_log(
    snapshot: &[u8],
    events: &[u8],
    idle: f64,
    who: &HashSet<u64>,
    game: Option<&v1::GameData>,
) -> Result<HitLog, String> {
    let mut f = Fights::new(idle);
    f.keep_hits();
    let snapshot = record::decode(snapshot)?;
    for e in &snapshot {
        f.event(e);
    }
    let events = record::decode(events)?;
    // For each hit counted, its dealer's attack power then and its target's defence power.
    let mut power_at: Vec<(Option<u64>, Option<u64>)> = vec![];
    // Place among the events of each hit counted.
    let mut seqs: Vec<u32> = vec![];
    let mut open: HashMap<(u64, u64), usize> = HashMap::new();
    let mut spans: Vec<Span> = vec![];
    let mut has_effects = false;
    let mut effects_left_out = 0u32;
    // Effects already on as the fight started (in the snapshot) count from its first event.
    let all = snapshot
        .iter()
        .filter(|e| matches!(e.kind, Some(Kind::Effect(_))))
        .map(|e| (0, e, false))
        .chain(events.iter().enumerate().map(|(i, e)| (i as u32, e, true)));
    for (i, e, counted) in all {
        match &e.kind {
            Some(Kind::Effect(x)) => {
                has_effects = true;
                match open.get(&(x.entity, x.instance)) {
                    Some(&k) => {
                        let s = &mut spans[k];
                        if s.stacks.last().map(|v| v.1) != Some(x.stacks) {
                            s.stacks.push((x.t, x.stacks, i));
                        }
                    }
                    None if spans.len() < MAX_EFFECTS => {
                        open.insert((x.entity, x.instance), spans.len());
                        spans.push(Span {
                            from: (x.t, i),
                            before: !counted,
                            to: None,
                            stacks: vec![(x.t, x.stacks, i)],
                            entity: x.entity,
                            caster: x.caster,
                            key: x.key,
                        });
                    }
                    None => effects_left_out += 1,
                }
            }
            Some(Kind::EffectEnd(x)) => {
                has_effects = true;
                if let Some(k) = open.remove(&(x.entity, x.instance)) {
                    spans[k].to = Some((x.t, i));
                }
            }
            _ => {}
        }
        if !counted {
            continue;
        }
        f.event(e);
        let log = f.current.hits.as_deref().unwrap_or_default();
        seqs.resize(log.len(), i);
        while power_at.len() < log.len() {
            let h = &log[power_at.len()];
            power_at.push((
                f.roster.attack.get(&h.src).copied(),
                f.roster.defence.get(&h.dst).copied(),
            ));
        }
    }
    let fight = &f.current;
    let t0 = fight.start.unwrap_or(0.0);
    let log = fight.hits.as_deref().unwrap_or_default();
    let tables = game.and_then(|g| g.calc.as_ref()).map(CalcData::from);
    let no_slots = BTreeMap::new();
    let slots = game.map_or(&no_slots, |g| &g.slots);
    let theirs = log.iter().filter(|h| who.contains(&h.src)).count();
    let hits_left_out = theirs.saturating_sub(MAX_HITS) as u32;
    let mut hits: Vec<HitView> = log
        .iter()
        .zip(&seqs)
        .zip(&power_at)
        .filter(|((h, _), _)| who.contains(&h.src))
        .take(MAX_HITS)
        .map(|((h, &seq), &(attack, defence))| {
            let mut v = HitView {
                t: round(h.t - t0),
                seq,
                src: h.src,
                dst: h.dst,
                skill: h.skill,
                amount: h.amount,
                crit: h.crit,
                tags: calc::tags(h.flags),
                absorbed: h.absorbed,
                calc: None,
            };
            // A hit of 0 damage (on an immune target) has nothing to work out, and would pull the target factor
            // (actual / predicted) to 0.
            if let Some(d) = tables.as_ref().filter(|_| h.amount + h.absorbed > 0) {
                let on = |e: u64| effects_at(&spans_of(&spans, e, d), seq);
                let (on_self, on_target) = (on(h.src), on(h.dst));
                // Effects this skill's measured cases want just put on by the dealer.
                let wanted: Vec<u32> = d
                    .rules
                    .measured
                    .get(&h.skill)
                    .into_iter()
                    .flatten()
                    .filter(|m| m.fresh && m.on_target != 0)
                    .map(|m| m.on_target)
                    .collect();
                let fresh: Vec<u32> = spans
                    .iter()
                    .filter(|s| {
                        !wanted.is_empty()
                            && s.entity == h.dst
                            && s.caster == h.src
                            && wanted.contains(&s.key)
                            && s.from.1 < seq
                            && h.t - s.from.0 <= calc::inferred::FRESH_WITHIN
                    })
                    .map(|s| s.key)
                    .collect();
                let input = HitIn {
                    skill: h.skill,
                    flags: h.flags,
                    attack,
                    defence,
                    grades: &f.roster.grades,
                    slots,
                    on_self: &on_self,
                    on_target: &on_target,
                    fresh: &fresh,
                };
                v.calc = calc::work_out(d, &input, h.amount + h.absorbed);
            }
            v
        })
        .collect();
    if tables.is_some() {
        let flags: HashMap<u32, u64> = log.iter().zip(&seqs).map(|(h, &s)| (s, h.flags)).collect();
        let kind = |dst: u64| {
            f.roster
                .npc_kinds
                .get(&dst)
                .map_or(dst, |&k| k as u64 | 1 << 63)
        };
        let mut w: Vec<(u64, u64, u64, Option<HitCalc>)> = hits
            .iter_mut()
            .map(|h| {
                (
                    kind(h.dst),
                    h.amount + h.absorbed,
                    flags.get(&h.seq).copied().unwrap_or(0),
                    h.calc.take(),
                )
            })
            .collect();
        calc::set_targets(&mut w);
        for (h, (_, _, _, c)) in hits.iter_mut().zip(w) {
            h.calc = c;
        }
    }
    let near: HashSet<u64> = who
        .iter()
        .copied()
        .chain(hits.iter().map(|h| h.dst))
        .collect();
    let effects = spans
        .into_iter()
        .filter(|s| near.contains(&s.entity))
        .map(|s| EffectSpan {
            entity: s.entity,
            caster: s.caster,
            key: s.key,
            from: round(s.from.0 - t0),
            to: s.to.map(|t| round(t.0 - t0)),
            from_seq: s.from.1,
            to_seq: s.to.map(|t| t.1),
            before: s.before,
            stacks: s
                .stacks
                .into_iter()
                .map(|(t, n, i)| (round(t - t0), n, i))
                .collect(),
        })
        .collect();
    Ok(HitLog {
        hits,
        hits_left_out,
        effects,
        effects_left_out,
        has_effects,
        crit: tables.as_ref().map(|d| d.rules.crit).filter(|&c| c > 0.0),
    })
}

/// The spans on `entity` of effects that change something ([CalcData::buffs], or a measured extra needs on
/// its target).
fn spans_of<'a>(spans: &'a [Span], entity: u64, d: &CalcData) -> Vec<&'a Span> {
    spans
        .iter()
        .filter(|s| {
            s.entity == entity
                && (d.buffs.contains_key(&s.key)
                    || d.rules
                        .measured
                        .values()
                        .flatten()
                        .any(|m| m.on_target == s.key))
        })
        .collect()
}

/// The effects on at a hit at place `seq` (put on before it and not taken off before it, as the fight
/// analysis shows them): (Status effect key, stacks then), each key once with its most stacks.
fn effects_at(spans: &[&Span], seq: u32) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = vec![];
    for s in spans {
        if (s.from.1 >= seq && !s.before) || s.to.is_some_and(|t| t.1 <= seq) {
            continue;
        }
        let mut n = s.stacks.first().map_or(0, |x| x.1);
        for &(_, k, at) in &s.stacks {
            if at >= seq {
                break;
            }
            n = k;
        }
        match out.iter_mut().find(|x| x.0 == s.key) {
            Some(x) => x.1 = x.1.max(n),
            None => out.push((s.key, n)),
        }
    }
    out
}

/// To the millisecond.
fn round(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::flag;
    use mmk_proto::v1::Event;

    fn ev(k: Kind) -> Event {
        Event { kind: Some(k) }
    }

    fn hit(
        seq: u64,
        t: f64,
        src: u64,
        skill: u32,
        amount: u64,
        absorbed: u64,
        flags: u64,
    ) -> Event {
        ev(Kind::Hit(v1::Hit {
            seq,
            t,
            src,
            dst: 9,
            source: crate::source_of(skill),
            amount,
            absorbed,
            flags,
            estimated: false,
        }))
    }

    fn effect(t: f64, entity: u64, stacks: u32) -> Event {
        ev(Kind::Effect(v1::Effect {
            t,
            entity,
            instance: 100,
            key: 77,
            stacks,
            caster: 1,
        }))
    }

    fn bytes(evs: &[Event]) -> Vec<u8> {
        record::encode(evs)
    }

    #[test]
    fn hits_and_the_effects_around_them() {
        let evs = vec![
            effect(10.0, 9, 1),
            hit(1, 10.0, 1, 5, 50, 0, flag::POWERFUL),
            effect(10.5, 9, 2),
            effect(10.5, 9, 2),
            // Its skill told after.
            hit(2, 11.0, 1, 0, 70, 0, flag::POWERFUL | flag::CRITICAL),
            ev(Kind::HitCorrected(v1::HitCorrected {
                seq: 2,
                source: crate::source_of(6),
            })),
            hit(3, 11.0, 2, 5, 30, 0, 0),
            ev(Kind::EffectEnd(v1::EffectEnd {
                t: 12.0,
                entity: 9,
                instance: 100,
            })),
            // Not on anyone near.
            ev(Kind::Effect(v1::Effect {
                t: 12.0,
                entity: 50,
                instance: 101,
                key: 77,
                stacks: 1,
                caster: 1,
            })),
        ];
        let log = hit_log(&[], &bytes(&evs), 20.0, &HashSet::from([1]), None).unwrap();
        let view = |t, seq, skill, amount, crit, tags: &[&str]| HitView {
            t,
            seq,
            src: 1,
            dst: 9,
            skill,
            amount,
            crit,
            tags: tags.iter().map(|s| s.to_string()).collect(),
            absorbed: 0,
            calc: None,
        };
        assert_eq!(
            log.hits,
            vec![
                view(0.0, 1, 5, 50, false, &["powerful"]),
                view(1.0, 4, 6, 70, true, &["crit", "powerful"])
            ]
        );
        assert_eq!(
            log.effects,
            vec![EffectSpan {
                entity: 9,
                caster: 1,
                key: 77,
                from: 0.0,
                to: Some(2.0),
                from_seq: 0,
                to_seq: Some(7),
                before: false,
                stacks: vec![(0.0, 1, 0), (0.5, 2, 2)]
            }]
        );
        assert!(log.has_effects);
    }

    #[test]
    fn effects_on_before_the_fight_count() {
        let snapshot = bytes(&[effect(4.0, 9, 3)]);
        let log = hit_log(
            &snapshot,
            &bytes(&[hit(1, 10.0, 1, 5, 50, 0, 0)]),
            20.0,
            &HashSet::from([1]),
            None,
        )
        .unwrap();
        assert_eq!(
            log.effects,
            vec![EffectSpan {
                entity: 9,
                caster: 1,
                key: 77,
                from: -6.0,
                to: None,
                from_seq: 0,
                to_seq: None,
                before: true,
                stacks: vec![(-6.0, 3, 0)]
            }]
        );
    }

    #[test]
    fn hits_worked_out_with_the_effects_then() {
        let mut calc = v1::CalcTables::default();
        calc.coefs.insert(5, v1::Numbers { values: vec![2.0] });
        calc.buffs.insert(
            77,
            v1::BuffParams {
                params: vec![v1::BuffParam {
                    effect: v1::BuffEffect::Taken as i32,
                    value: 0.1,
                    ..Default::default()
                }],
            },
        );
        calc.buff_skills.insert(77, 40);
        let game = v1::GameData {
            calc: Some(calc),
            ..Default::default()
        };
        let ice = flag::ELEMENTS[4].0;
        let snapshot = bytes(&[ev(Kind::Actor(v1::Actor {
            id: 1,
            kind: v1::ActorKind::Player as i32,
            attack: Some(1000),
            ..Default::default()
        }))]);
        let evs = vec![
            effect(10.0, 9, 1),
            hit(1, 10.0, 1, 5, 2000, 200, ice),
            effect(10.5, 9, 2),
            hit(2, 11.0, 1, 5, 2400, 0, ice),
            hit(3, 11.5, 1, 6, 10, 0, ice),
            hit(4, 12.0, 1, 5, 0, 0, ice),
        ];
        let log = hit_log(
            &snapshot,
            &bytes(&evs),
            20.0,
            &HashSet::from([1]),
            Some(&game),
        )
        .unwrap();
        let calcs: Vec<_> = log
            .hits
            .iter()
            .map(|h| {
                h.calc.as_ref().map(|c| {
                    (
                        c.base,
                        c.steps[0].factor,
                        c.steps[0].sources[0].stacks,
                        c.predicted,
                    )
                })
            })
            .collect();
        // The third: a skill with no coefficient known. The last: 0 damage (an immune target), nothing to work out.
        assert_eq!(
            calcs,
            vec![
                Some((2000.0, 1.1, 1, 2200.0)),
                Some((2000.0, 1.2, 2, 2400.0)),
                None,
                None
            ]
        );
        assert_eq!(
            log.hits[0].calc.as_ref().unwrap().steps[0].sources[0].skill,
            Some(40)
        );
        assert_eq!(
            (log.hits[0].absorbed, log.hits[0].tags.clone()),
            (200, vec!["ice".to_string()])
        );
        // Too few hits on the target to tell its own factor.
        assert_eq!(
            (
                log.hits[0].calc.as_ref().unwrap().target,
                log.hits[0].calc.as_ref().unwrap().rest
            ),
            (None, 1.0)
        );
    }

    /// The crit multiplier the receipts use goes out with them, from the core's rules only.
    #[test]
    fn the_crit_multiplier_is_the_cores() {
        let evs = bytes(&[hit(1, 10.0, 1, 5, 50, 0, 0)]);
        let who = HashSet::from([1]);
        let with = |rules: Option<v1::CalcRules>| v1::GameData {
            calc: Some(v1::CalcTables {
                rules,
                ..Default::default()
            }),
            ..Default::default()
        };
        let crit = |g: Option<&v1::GameData>| hit_log(&[], &evs, 20.0, &who, g).unwrap().crit;
        let rules = v1::CalcRules {
            crit: Some(v1::Fitted {
                value: 2.33,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(crit(Some(&with(Some(rules)))), Some(2.33));
        assert_eq!(crit(Some(&with(None))), None);
        assert_eq!(crit(None), None);
    }

    /// The fight's first hit is its first event: effects from the snapshot are on for it too.
    #[test]
    fn effects_on_before_the_fight_count_for_its_first_hit() {
        let mut calc = v1::CalcTables::default();
        calc.coefs.insert(5, v1::Numbers { values: vec![2.0] });
        calc.buffs.insert(
            77,
            v1::BuffParams {
                params: vec![v1::BuffParam {
                    effect: v1::BuffEffect::Taken as i32,
                    value: 0.1,
                    ..Default::default()
                }],
            },
        );
        let game = v1::GameData {
            calc: Some(calc),
            ..Default::default()
        };
        let snapshot = bytes(&[
            ev(Kind::Actor(v1::Actor {
                id: 1,
                kind: v1::ActorKind::Player as i32,
                attack: Some(1000),
                ..Default::default()
            })),
            effect(4.0, 9, 1),
        ]);
        let log = hit_log(
            &snapshot,
            &bytes(&[
                hit(1, 10.0, 1, 5, 2200, 0, 0),
                hit(2, 11.0, 1, 5, 2200, 0, 0),
            ]),
            20.0,
            &HashSet::from([1]),
            Some(&game),
        )
        .unwrap();
        let factors: Vec<f64> = log
            .hits
            .iter()
            .map(|h| h.calc.as_ref().unwrap().steps[0].factor)
            .collect();
        assert_eq!((log.hits[0].seq, factors), (0, vec![1.1, 1.1]));
    }

    #[test]
    fn hits_and_effects_past_what_is_kept_are_counted() {
        let mut evs: Vec<Event> = (0..MAX_EFFECTS as u64 + 2)
            .map(|i| {
                ev(Kind::Effect(v1::Effect {
                    t: 1.0,
                    entity: 9,
                    instance: i,
                    key: 77,
                    stacks: 1,
                    caster: 1,
                }))
            })
            .collect();
        evs.extend((0..MAX_HITS as u64 + 3).map(|i| hit(i + 1, 1.0, 1, 5, 1, 0, 0)));
        // Hits of someone not asked for are not counted as left out.
        evs.push(hit(MAX_HITS as u64 + 9, 1.0, 2, 5, 1, 0, 0));
        let log = hit_log(&[], &bytes(&evs), 20.0, &HashSet::from([1]), None).unwrap();
        assert_eq!((log.hits.len(), log.hits_left_out), (MAX_HITS, 3));
        assert_eq!((log.effects.len(), log.effects_left_out), (MAX_EFFECTS, 2));
    }
}
