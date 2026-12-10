//! A hit's damage worked out like a receipt: the base (attack × skill coefficient × enhancement), then each
//! kind of bonus (effects on the attacker and on the target), then what the hit's flags add. Values within
//! one kind add up (factor = 1 + Σ); kinds multiply.
//!
//! The table values come from the game client, through the core ([v1::CalcTables]). The constants in [`inferred`]
//! do not: they were fitted to captured fights and are marked so wherever they are used.

use mmk_proto::v1;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What a status effect changes about a hit ([v1::BuffParam]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuffParam {
    pub effect: v1::BuffEffect,
    /// Per stack.
    pub value: f64,
    /// Of the effects of one kind on a hit that have this set, only the largest counts.
    pub largest_only: bool,
}

/// The tables, as worked out from ([v1::CalcTables], in handier shapes).
#[derive(Default, Debug, Clone, PartialEq)]
pub struct CalcData {
    /// What each status effect changes while on, by status effect key.
    pub buffs: HashMap<u32, Vec<BuffParam>>,
    /// A skill that puts each of those effects on, by status effect key.
    pub buff_skills: HashMap<u32, u32>,
    /// Attack coefficients by skill key.
    pub coefs: HashMap<u32, Vec<f64>>,
    /// Coefficient multiplier by enhancement grade, by skill key.
    pub enhance: HashMap<u32, HashMap<u32, f64>>,
    /// Damage variance, the standard defence factor and the level cap the defence scale is read at.
    pub variance: f64,
    pub defence: f64,
    pub level_cap: u32,
    /// A monster's defence by level.
    pub armor_scale: HashMap<u32, f64>,
    /// What the core knows about hits beyond the tables.
    pub rules: Rules,
}

/// What the core says about hits beyond the tables ([v1::CalcRules]); empty without it, and each rule then
/// does not apply.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Rules {
    /// Multipliers of the hit kinds (0: not known, no step).
    pub crit: f64,
    pub multi_hit: f64,
    pub counter: f64,
    pub rapid: f64,
    pub on_broken: f64,
    /// Skills enhanced as another skill: skill → that skill.
    pub enhance_as: HashMap<u32, u32>,
    /// A skill's own extra multiplier, and the one on a hit that extended a break (0: none).
    pub skill_bonus: HashMap<u32, (f64, f64)>,
    /// Skills whose killing hit ignores the target's defence.
    pub ignores_defence_on_kill: HashSet<u32>,
    /// Notes shown with a skill's hits, and with hits that have a flag (by `HitMark` number, in that order).
    pub skill_notes: HashMap<u32, CalcNote>,
    pub flag_notes: Vec<(u32, CalcNote)>,
    /// Skills whose coefficient depends on the kind of hit: (flags, coefficient), the first whose flags a hit all has.
    pub coef_by_flags: HashMap<u32, Vec<(u64, f64)>>,
    /// Measured extras by skill: the first case a hit fits.
    pub measured: HashMap<u32, Vec<Measured>>,
}

/// An extra measured on a skill's hits ([v1::MeasuredBonus]).
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Measured {
    pub factor: f64,
    /// Only while the target carries this status effect (0: always).
    pub on_target: u32,
    /// Not on a hit with all these flags (0: none).
    pub without_flags: u64,
    pub note: Option<CalcNote>,
    /// `on_target` only counts when the dealer just put it on ([`HitIn::fresh`]).
    pub fresh: bool,
    pub ignores_defence: bool,
}

impl From<&v1::CalcTables> for CalcData {
    fn from(t: &v1::CalcTables) -> Self {
        Self {
            buffs: t
                .buffs
                .iter()
                .map(|(k, v)| {
                    (
                        *k,
                        v.params
                            .iter()
                            .map(|p| BuffParam {
                                effect: p.effect(),
                                value: p.value,
                                largest_only: p.largest_only,
                            })
                            .collect(),
                    )
                })
                .collect(),
            buff_skills: t.buff_skills.iter().map(|(k, v)| (*k, *v)).collect(),
            coefs: t
                .coefs
                .iter()
                .map(|(k, v)| (*k, v.values.clone()))
                .collect(),
            enhance: t
                .enhance
                .iter()
                .map(|(k, v)| (*k, v.by_grade.iter().map(|(g, m)| (*g, *m)).collect()))
                .collect(),
            variance: t.variance,
            defence: t.defence,
            level_cap: t.level_cap,
            armor_scale: t.armor_scale.iter().map(|(k, v)| (*k, *v)).collect(),
            rules: t.rules.as_ref().map(Rules::from).unwrap_or_default(),
        }
    }
}

/// Why a calculation rule is only partly known ([v1::CalcNote]): the UI words it (`analysis.note*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum CalcNote {
    FactorSourceUnknown,
    CoefFromExplosion,
    EnhanceFromBaseSkill,
    SeasonModuleRateUnread,
    BasicAttackStagesShareId,
    KillingHitCappedByHp,
    /// One this build has no words for (from a newer core): shown as a note that cannot be read, not left out.
    Unknown,
}

impl CalcNote {
    /// The contract's value (an `i32` as prost keeps it); None for UNSPECIFIED, [`CalcNote::Unknown`] for one this
    /// build does not know ([`unknown_notes`] names those, for the log).
    pub fn from_v1(n: i32) -> Option<Self> {
        use v1::CalcNote as N;
        let Ok(known) = N::try_from(n) else {
            return Some(Self::Unknown);
        };
        Some(match known {
            N::Unspecified => return None,
            N::FactorSourceUnknown => Self::FactorSourceUnknown,
            N::CoefFromExplosion => Self::CoefFromExplosion,
            N::EnhanceFromBaseSkill => Self::EnhanceFromBaseSkill,
            N::SeasonModuleRateUnread => Self::SeasonModuleRateUnread,
            N::BasicAttackStagesShareId => Self::BasicAttackStagesShareId,
            N::KillingHitCappedByHp => Self::KillingHitCappedByHp,
        })
    }
}

/// The notes in `r` this build does not know (contract values), each once, in order.
pub fn unknown_notes(r: &v1::CalcRules) -> Vec<i32> {
    let mut v: Vec<i32> = r
        .skill_note
        .values()
        .chain(r.flag_note.values())
        .chain(
            r.measured
                .values()
                .flat_map(|m| m.cases.iter().map(|c| &c.note)),
        )
        .copied()
        .filter(|n| v1::CalcNote::try_from(*n).is_err())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// A fitted multiplier's value (0: none given, no step). Which jobs it was fitted on is not looked at yet: until it is,
/// it applies to every dealer, as before contract 1.22.
fn fitted(f: &Option<v1::Fitted>) -> f64 {
    f.as_ref().map_or(0.0, |f| f.value)
}

impl From<&v1::CalcRules> for Rules {
    fn from(r: &v1::CalcRules) -> Self {
        let mut flag_notes: Vec<(u32, CalcNote)> = r
            .flag_note
            .iter()
            .filter_map(|(k, v)| Some((*k, CalcNote::from_v1(*v)?)))
            .collect();
        flag_notes.sort();
        Self {
            crit: fitted(&r.crit),
            multi_hit: fitted(&r.multi_hit),
            counter: fitted(&r.counter),
            rapid: fitted(&r.rapid),
            on_broken: fitted(&r.on_broken),
            enhance_as: r.enhance_as.iter().map(|(k, v)| (*k, *v)).collect(),
            skill_bonus: r
                .skill_bonus
                .iter()
                .map(|(k, v)| (*k, (v.factor, v.extended)))
                .collect(),
            ignores_defence_on_kill: r.ignores_defence_on_kill.iter().copied().collect(),
            skill_notes: r
                .skill_note
                .iter()
                .filter_map(|(k, v)| Some((*k, CalcNote::from_v1(*v)?)))
                .collect(),
            flag_notes,
            coef_by_flags: r
                .coef_by_flags
                .iter()
                .map(|(k, v)| (*k, v.cases.iter().map(|c| (c.flags, c.coef)).collect()))
                .collect(),
            measured: r
                .measured
                .iter()
                .map(|(k, v)| {
                    (
                        *k,
                        v.cases
                            .iter()
                            .map(|c| Measured {
                                factor: fitted(&c.fitted),
                                on_target: c.on_target,
                                without_flags: c.without_flags,
                                note: CalcNote::from_v1(c.note),
                                fresh: c.fresh,
                                ignores_defence: c.ignores_defence,
                            })
                            .collect(),
                    )
                })
                .collect(),
        }
    }
}

/// Hit flags ([mmk_proto::v1::HitMark]) as bits of `Hit.flags`.
pub(crate) mod flag {
    use mmk_proto::v1::HitMark as F;

    const fn bit(f: F) -> u64 {
        1 << f as u64
    }
    pub const CRITICAL: u64 = bit(F::Critical);
    pub const ON_BROKEN: u64 = bit(F::OnBroken);
    pub const BREAK: u64 = bit(F::Break);
    pub const SKILL_BREAK: u64 = bit(F::BrokeBySkill);
    pub const KILLED: u64 = bit(F::Killed);
    pub const MULTI_HIT: u64 = bit(F::MultiStrike);
    pub const POWERFUL: u64 = bit(F::Powerful);
    pub const RAPID: u64 = bit(F::Rapid);
    pub const COUNTER: u64 = bit(F::Counter);
    pub const DOUBLE: u64 = bit(F::DoubleHit);
    pub const DOT: u64 = bit(F::Dot);
    pub const BREAK_EXTENDED: u64 = bit(F::BreakLengthened);
    pub const ELEMENTS: [(u64, &str); 8] = [
        (bit(F::Bleed), "bleed"),
        (bit(F::Dark), "dark"),
        (bit(F::Fire), "fire"),
        (bit(F::Holy), "holy"),
        (bit(F::Ice), "ice"),
        (bit(F::Lightning), "lightning"),
        (bit(F::Poison), "poison"),
        (bit(F::Soul), "soul"),
    ];
}

pub(crate) mod inferred {
    /// Least hits on a monster kind to tell its own factor from.
    pub const TARGET_MIN_HITS: usize = 5;
    /// How long (seconds) before a hit an effect put on by its dealer counts as put on with it ([`super::HitIn::fresh`]):
    /// the server sends both in the same moment.
    pub const FRESH_WITHIN: f64 = 0.05;
}

/// In the order steps are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum StepKind {
    /// Attack power bonuses.
    Atk,
    /// Damage dealt bonuses.
    Dmg,
    /// Damage taken by the target.
    Taken,
    /// Damage reductions on the target (each takes off its share; sources below 0).
    Reduction,
    /// Final damage multipliers (each multiplies).
    Final,
    /// A skill's own extra multiplier, from a skill effect that powers it up.
    SkillBonus,
    /// An extra measured on the skill's hits that no table gives (source: the effect on the target it needs).
    Measured,
    Crit,
    MultiStrike,
    Counter,
    Rapid,
    Break,
    Execute,
    /// The target's defence power (sources: effects that change it, by that share of it).
    Defence,
    /// Synergy damage bonuses (the largest counts), flat attack power, …
    Other,
}

/// One effect behind a step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CalcSource {
    /// Status effect key (0: none).
    pub key: u32,
    /// A skill that puts it on.
    pub skill: Option<u32>,
    pub stacks: u32,
    /// What it adds (per stack × stacks).
    pub value: f64,
    /// On the target rather than on the attacker.
    pub on_target: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CalcStep {
    pub kind: StepKind,
    pub factor: f64,
    /// From fitted constants or an assumed rule, not from the tables.
    pub inferred: bool,
    pub sources: Vec<CalcSource>,
}

/// A known gap in a hit's working out. The UI says it in its language (`analysis.gap*`, `analysis.note*`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CalcGap {
    /// The skill has more than one coefficient; the first is taken.
    ManyCoefs,
    /// The skill's enhancement grade is not in its table: ×1 taken.
    GradeNotInTable { grade: u32 },
    /// The skill's enhancement grade is not known: ×1 taken.
    GradeUnknown,
    /// A note of the core's rules (a skill's, a hit flag's or a measured case's).
    Note { note: CalcNote },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HitCalc {
    /// The attacker's attack power when they came into view.
    pub attack: f64,
    /// Skill coefficient, and its enhancement multiplier.
    pub coef: f64,
    pub enhance: f64,
    /// attack × coef × enhance.
    pub base: f64,
    pub steps: Vec<CalcStep>,
    /// base × every step's factor.
    pub predicted: f64,
    /// The target's defence power, when the defence step could be worked out from it.
    pub defence: Option<u64>,
    /// What is not known, as one factor: the median of actual / predicted over our hits in this fight on that
    /// kind of monster, kills left out (kinds can differ, and no
    /// table says why). Too few hits on the kind: over all hits whose target's defence is known, when this
    /// one's is. Without the defence it stands for the defence too. Inferred.
    pub target: Option<f64>,
    /// actual / (predicted × target): what is left, the game's ±variance included.
    pub rest: f64,
    /// The game's own roll on every hit, ± this fraction of it (the tables' `variance`): a `rest` within it is the
    /// roll, beyond it something not worked out.
    pub variance: f64,
    /// Known gaps.
    pub missing: Vec<CalcGap>,
    /// The measured case the hit fits, (skill, case, scale): it learns a target factor of its own. Its kind's
    /// factor counts it as actual / (predicted / scale), what it would come to without the case (its factor, and
    /// the defence step it skips).
    #[serde(skip)]
    pub(crate) own: Option<(u32, usize, f64)>,
}

/// The hit flags as words (none for those that do not show).
pub fn tags(flags: u64) -> Vec<String> {
    let mut t: Vec<String> = [
        (flag::CRITICAL, "crit"),
        (flag::BREAK | flag::SKILL_BREAK, "break"),
        (flag::ON_BROKEN, "broken"),
        (flag::BREAK_EXTENDED, "breakExtended"),
        (flag::KILLED, "killed"),
        (flag::MULTI_HIT, "multiHit"),
        (flag::DOUBLE, "doubleHit"),
        (flag::POWERFUL, "powerful"),
        (flag::RAPID, "rapid"),
        (flag::COUNTER, "counter"),
        (flag::DOT, "dot"),
    ]
    .into_iter()
    .filter(|(f, _)| flags & f != 0)
    .map(|(_, n)| n.to_string())
    .collect();
    t.extend(
        flag::ELEMENTS
            .iter()
            .filter(|(f, _)| flags & f != 0)
            .map(|(_, n)| n.to_string()),
    );
    t
}

/// What a hit is worked out from.
pub(crate) struct HitIn<'a> {
    pub skill: u32,
    pub flags: u64,
    /// Attack power of whoever dealt it.
    pub attack: Option<u64>,
    /// Defence power of the target.
    pub defence: Option<u64>,
    /// Enhancement grades of our skills, and the skill buttons (by skill key) to find a grade by.
    pub grades: &'a BTreeMap<u32, u32>,
    pub slots: &'a BTreeMap<u32, String>,
    /// Effects on the attacker and on the target: (status effect key, stacks), each key once.
    pub on_self: &'a [(u32, u32)],
    pub on_target: &'a [(u32, u32)],
    /// Effects the dealer put on the target just before the hit ([`inferred::FRESH_WITHIN`]).
    pub fresh: &'a [u32],
}

/// The hit worked out, without the target's factor (`target` none, `rest` against `predicted`); none when
/// something it needs is not known (attack power, skill coefficient).
pub(crate) fn work_out(d: &CalcData, h: &HitIn, actual: u64) -> Option<HitCalc> {
    let attack = h.attack? as f64;
    let mut missing: Vec<CalcGap> = vec![];
    let execute = h.flags & flag::KILLED != 0 && d.rules.ignores_defence_on_kill.contains(&h.skill);
    // The coefficient as the core resolved it (it may combine rows of the tables).
    let by_flags = d
        .rules
        .coef_by_flags
        .get(&h.skill)
        .and_then(|c| c.iter().find(|(f, _)| h.flags & f == *f));
    let coef = match by_flags {
        Some(&(_, c)) => c,
        None => {
            let coefs = d.coefs.get(&h.skill)?;
            if coefs.len() > 1 {
                missing.push(CalcGap::ManyCoefs);
            }
            *coefs.first()?
        }
    };
    if coef <= 0.0 {
        return None;
    }
    let note = |note: &CalcNote| CalcGap::Note { note: *note };
    missing.extend(d.rules.skill_notes.get(&h.skill).map(note));
    missing.extend(
        d.rules
            .flag_notes
            .iter()
            .filter(|(bit, _)| {
                *bit < 64 && h.flags >> bit & 1 != 0 && !(execute && 1 << bit == flag::KILLED)
            })
            .map(|(_, n)| note(n)),
    );
    let root = d.rules.enhance_as.get(&h.skill).copied().unwrap_or(h.skill);
    let enhance = match d.enhance.get(&root) {
        // Not enhanced.
        None => 1.0,
        Some(by) => match grade(h, root) {
            Some(0) => 1.0,
            Some(g) => match by.get(&g) {
                Some(&m) => m,
                None => {
                    missing.push(CalcGap::GradeNotInTable { grade: g });
                    1.0
                }
            },
            None => {
                missing.push(CalcGap::GradeUnknown);
                1.0
            }
        },
    };
    let base = attack * coef * enhance;

    let mut kinds: Vec<(StepKind, Vec<CalcSource>)> = vec![];
    let mut add = |kind: StepKind, s: CalcSource| match kinds.iter_mut().find(|k| k.0 == kind) {
        Some(k) => k.1.push(s),
        None => kinds.push((kind, vec![s])),
    };
    let src = |key: u32, stacks: u32, value: f64, on_target: bool| CalcSource {
        key,
        skill: d.buff_skills.get(&key).copied(),
        stacks,
        value: round(value, 6),
        on_target,
    };
    use v1::BuffEffect as E;
    // (step, effect key) of the sources of which only the largest counts.
    let mut largest_only: Vec<(StepKind, u32)> = vec![];
    for &(key, stacks) in h.on_self {
        for p in d.buffs.get(&key).into_iter().flatten() {
            let v = p.value * stacks as f64;
            let kind = match p.effect {
                E::Attack => StepKind::Atk,
                E::AttackFlat => StepKind::Atk,
                E::Damage => StepKind::Dmg,
                E::Final => StepKind::Final,
                E::Bonus => StepKind::Other,
                _ => continue,
            };
            // Flat attack power, as a share of the attack power.
            add(
                kind,
                src(
                    key,
                    stacks,
                    if p.effect == E::AttackFlat {
                        v / attack
                    } else {
                        v
                    },
                    false,
                ),
            );
            if p.largest_only {
                largest_only.push((kind, key));
            }
        }
    }
    let mut defence_by = vec![];
    for &(key, stacks) in h.on_target {
        for p in d.buffs.get(&key).into_iter().flatten() {
            let v = p.value * stacks as f64;
            let kind = match p.effect {
                E::Taken => StepKind::Taken,
                E::Reduction => StepKind::Reduction,
                // Signed: below 0 lowers the target's defence.
                E::Defence => {
                    defence_by.push(src(key, stacks, v, true));
                    continue;
                }
                _ => continue,
            };
            // Taken off: shown as a negative share.
            add(
                kind,
                src(
                    key,
                    stacks,
                    if kind == StepKind::Reduction { -v } else { v },
                    true,
                ),
            );
            if p.largest_only {
                largest_only.push((kind, key));
            }
        }
    }
    kinds.sort_by_key(|k| k.0);
    let mut steps: Vec<CalcStep> = kinds
        .into_iter()
        .map(|(kind, sources)| {
            let one = |s: &CalcSource| largest_only.contains(&(kind, s.key));
            let any = sources.iter().any(one);
            // Shares add up, but of those marked so only the largest counts (assumed, hence inferred).
            let total = sources
                .iter()
                .filter(|s| !one(s))
                .map(|s| s.value)
                .sum::<f64>()
                + sources
                    .iter()
                    .filter(|s| one(s))
                    .map(|s| s.value)
                    .fold(0.0, f64::max);
            let (factor, inferred) = match kind {
                StepKind::Final => (sources.iter().map(|s| 1.0 + s.value).product(), false),
                StepKind::Reduction => ((1.0 + total).max(0.0), any),
                _ => (1.0 + total, any),
            };
            CalcStep {
                kind,
                factor: round(factor, 6),
                inferred,
                sources,
            }
        })
        .collect();
    if let Some(&(factor, extended)) = d.rules.skill_bonus.get(&h.skill).filter(|(f, _)| *f > 0.0) {
        let factor = if h.flags & flag::BREAK_EXTENDED != 0 && extended > 0.0 {
            factor * extended
        } else {
            factor
        };
        steps.push(CalcStep {
            kind: StepKind::SkillBonus,
            factor: round(factor, 6),
            inferred: true,
            sources: vec![],
        });
    }
    let mut own = None;
    let mut ignores_defence = false;
    if let Some((i, m)) = measured_case(d, h) {
        ignores_defence = m.ignores_defence;
        let sources = if m.on_target == 0 {
            vec![]
        } else {
            vec![src(m.on_target, 1, m.factor - 1.0, true)]
        };
        steps.push(CalcStep {
            kind: StepKind::Measured,
            factor: round(m.factor, 6),
            inferred: true,
            sources,
        });
        if let Some(n) = &m.note {
            missing.push(note(n));
        }
        own = Some((h.skill, i, m.factor));
    }
    let mut flagged = |on: bool, kind: StepKind, factor: f64| {
        if on && factor > 0.0 {
            steps.push(CalcStep {
                kind,
                factor,
                inferred: true,
                sources: vec![],
            });
        }
    };
    flagged(h.flags & flag::CRITICAL != 0, StepKind::Crit, d.rules.crit);
    flagged(
        h.flags & flag::MULTI_HIT != 0,
        StepKind::MultiStrike,
        d.rules.multi_hit,
    );
    flagged(
        h.flags & flag::COUNTER != 0,
        StepKind::Counter,
        d.rules.counter,
    );
    flagged(h.flags & flag::RAPID != 0, StepKind::Rapid, d.rules.rapid);
    flagged(
        h.flags & flag::ON_BROKEN != 0,
        StepKind::Break,
        d.rules.on_broken,
    );
    let by: f64 = defence_by.iter().map(|s| s.value).sum();
    let def = defence_factor(
        d,
        h.defence
            .map(|x| (x as f64 * (1.0 + by).max(0.0)).round() as u64),
    );
    match (def, execute || ignores_defence) {
        // The killing hit ignores defence: no defence step.
        (Some(_), true) => {}
        (Some(f), false) => steps.push(CalcStep {
            kind: StepKind::Defence,
            factor: round(f, 6),
            inferred: true,
            sources: defence_by,
        }),
        // Taken back out of the target's factor at the standard defence.
        (None, true) if d.defence > 0.0 => {
            flagged(true, StepKind::Execute, round(1.0 / d.defence, 6))
        }
        _ => {}
    }
    // A case that skips the defence step: its kind's factor sees the hit with that step.
    if let Some(o) = own.as_mut().filter(|_| ignores_defence && !execute) {
        match def {
            Some(f) if f > 0.0 => o.2 /= f,
            Some(_) => {}
            None => {
                o.2 *= steps
                    .iter()
                    .find(|s| s.kind == StepKind::Execute)
                    .map_or(1.0, |s| s.factor)
            }
        }
    }
    let predicted = base * steps.iter().map(|s| s.factor).product::<f64>();
    let rest = if predicted > 0.0 {
        actual as f64 / predicted
    } else {
        0.0
    };
    Some(HitCalc {
        attack,
        coef: round(coef, 6),
        enhance: round(enhance, 6),
        base: round(base, 2),
        steps,
        predicted: round(predicted, 2),
        defence: def.and(h.defence),
        target: None,
        rest: round(rest, 4),
        variance: d.variance,
        missing,
        own,
    })
}

/// The measured case a hit fits, if any: the first.
pub(crate) fn measured_case<'d>(d: &'d CalcData, h: &HitIn) -> Option<(usize, &'d Measured)> {
    let on = |m: &Measured| {
        m.on_target == 0
            || if m.fresh {
                h.fresh.contains(&m.on_target)
            } else {
                h.on_target.iter().any(|e| e.0 == m.on_target)
            }
    };
    let fits = |m: &Measured| {
        m.factor > 0.0
            && on(m)
            && (m.without_flags == 0 || h.flags & m.without_flags != m.without_flags)
    };
    d.rules
        .measured
        .get(&h.skill)?
        .iter()
        .enumerate()
        .find(|(_, m)| fits(m))
}

/// What is left of a hit after the target's defence `def`: K / (K + def), where K is the defence that takes off
/// the standard defence factor (a half at K = S·f / (1 − f) with the scale S at the level cap). The tables do not
/// give the curve; it is inferred.
fn defence_factor(d: &CalcData, def: Option<u64>) -> Option<f64> {
    let def = def? as f64;
    let s = *d.armor_scale.get(&d.level_cap)?;
    let f = d.defence;
    if s <= 0.0 || !(0.0..1.0).contains(&f) || f == 0.0 {
        return None;
    }
    let k = s * f / (1.0 - f);
    Some(k / (k + def))
}

/// Grade of a skill (the hit's, or the one it is enhanced as): its own, or else the one of the skills on its button when they share one.
fn grade(h: &HitIn, skill: u32) -> Option<u32> {
    if let Some(&g) = h.grades.get(&skill) {
        return Some(g);
    }
    let slot = h.slots.get(&skill)?;
    let mut on: Vec<u32> = h
        .grades
        .iter()
        .filter(|(k, _)| h.slots.get(k) == Some(slot))
        .map(|(_, &g)| g)
        .collect();
    on.sort_unstable();
    on.dedup();
    (on.len() == 1).then(|| on[0])
}

/// Whether the hit counts toward its target's factor.
pub(crate) fn sets_target(flags: u64) -> bool {
    flags & flag::KILLED == 0
}

pub(crate) fn round(v: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (v * m).round() / m
}

/// Each hit's target factor and what is left after it: the median of actual / predicted over the hits on its
/// kind of monster that count toward it ([`sets_target`]), with enough of them. Too few on the kind, a hit
/// whose target's defence was worked out takes the median over all such hits.
///
/// A hit with a measured extra (`own`) counts toward its kind's factor as it would without it (so other hits'
/// factors stay as they were), but takes a factor of its own: over the hits of its skill and case on the kind,
/// else over those on any kind whose defence is known, else the kind's.
pub(crate) fn set_targets(hits: &mut [(u64, u64, u64, Option<HitCalc>)]) {
    let mut by_kind: HashMap<u64, Vec<f64>> = HashMap::new();
    let mut with_defence = vec![];
    let mut own_by_kind: HashMap<(u64, u32, usize), Vec<f64>> = HashMap::new();
    let mut own_with_defence: HashMap<(u32, usize), Vec<f64>> = HashMap::new();
    for (kind, actual, flags, c) in hits.iter() {
        if let Some(c) = c
            .as_ref()
            .filter(|c| c.predicted > 0.0 && sets_target(*flags))
        {
            let r = *actual as f64 / c.predicted;
            let plain = r * c.own.map_or(1.0, |o| o.2);
            by_kind.entry(*kind).or_default().push(plain);
            if c.defence.is_some() {
                with_defence.push(plain);
            }
            if let Some((skill, case, _)) = c.own {
                own_by_kind.entry((*kind, skill, case)).or_default().push(r);
                if c.defence.is_some() {
                    own_with_defence.entry((skill, case)).or_default().push(r);
                }
            }
        }
    }
    let median = |mut v: Vec<f64>| {
        (v.len() >= inferred::TARGET_MIN_HITS).then(|| {
            v.sort_by(f64::total_cmp);
            let n = v.len();
            if n % 2 == 1 {
                v[n / 2]
            } else {
                (v[n / 2 - 1] + v[n / 2]) / 2.0
            }
        })
    };
    let by_kind: HashMap<u64, f64> = by_kind
        .into_iter()
        .filter_map(|(k, v)| Some((k, median(v)?)))
        .collect();
    let shared = median(with_defence);
    let own_by_kind: HashMap<(u64, u32, usize), f64> = own_by_kind
        .into_iter()
        .filter_map(|(k, v)| Some((k, median(v)?)))
        .collect();
    let own_shared: HashMap<(u32, usize), f64> = own_with_defence
        .into_iter()
        .filter_map(|(k, v)| Some((k, median(v)?)))
        .collect();
    for (kind, actual, _, c) in hits.iter_mut() {
        if let Some(c) = c {
            let kind_factor = || {
                by_kind
                    .get(kind)
                    .copied()
                    .or(if c.defence.is_some() { shared } else { None })
            };
            let m = match c.own {
                Some((skill, case, _)) => own_by_kind
                    .get(&(*kind, skill, case))
                    .copied()
                    .or(if c.defence.is_some() {
                        own_shared.get(&(skill, case)).copied()
                    } else {
                        None
                    })
                    .or_else(kind_factor),
                None => kind_factor(),
            };
            c.target = m.map(|m| round(m, 4));
            let p = c.predicted * c.target.unwrap_or(1.0);
            c.rest = if p > 0.0 {
                round(*actual as f64 / p, 4)
            } else {
                0.0
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_contract_note_is_its_own_and_one_not_known_is_kept_as_unknown() {
        use v1::CalcNote as N;
        for (v, n) in [
            (N::FactorSourceUnknown, CalcNote::FactorSourceUnknown),
            (N::CoefFromExplosion, CalcNote::CoefFromExplosion),
            (N::EnhanceFromBaseSkill, CalcNote::EnhanceFromBaseSkill),
            (N::SeasonModuleRateUnread, CalcNote::SeasonModuleRateUnread),
            (
                N::BasicAttackStagesShareId,
                CalcNote::BasicAttackStagesShareId,
            ),
            (N::KillingHitCappedByHp, CalcNote::KillingHitCappedByHp),
        ] {
            assert_eq!(CalcNote::from_v1(v as i32), Some(n), "{v:?}");
        }
        assert_eq!(CalcNote::from_v1(N::Unspecified as i32), None);
        assert_eq!(CalcNote::from_v1(99), Some(CalcNote::Unknown));
    }

    #[test]
    fn the_contracts_rules_are_read_each_into_its_own_place() {
        use v1::CalcNote as N;
        let f = |value| {
            Some(v1::Fitted {
                value,
                ..Default::default()
            })
        };
        let case = |value, note: i32| v1::MeasuredBonus {
            fitted: f(value),
            note,
            on_target: 4,
            without_flags: 8,
            fresh: true,
            ignores_defence: true,
        };
        let r = v1::CalcRules {
            crit: f(1.1),
            multi_hit: f(1.2),
            counter: f(1.3),
            rapid: f(1.4),
            on_broken: f(1.5),
            skill_note: [(7, N::CoefFromExplosion as i32), (8, 98), (9, 0)].into(),
            flag_note: [
                (3, N::KillingHitCappedByHp as i32),
                (2, N::FactorSourceUnknown as i32),
            ]
            .into(),
            measured: [(
                7,
                v1::MeasuredBonuses {
                    cases: vec![case(2.5, N::SeasonModuleRateUnread as i32), case(3.0, 97)],
                },
            )]
            .into(),
            ..Default::default()
        };
        let rules = Rules::from(&r);
        assert_eq!(
            [
                rules.crit,
                rules.multi_hit,
                rules.counter,
                rules.rapid,
                rules.on_broken
            ],
            [1.1, 1.2, 1.3, 1.4, 1.5]
        );
        assert_eq!(
            rules.skill_notes,
            [(7, CalcNote::CoefFromExplosion), (8, CalcNote::Unknown)].into()
        );
        assert_eq!(
            rules.flag_notes,
            [
                (2, CalcNote::FactorSourceUnknown),
                (3, CalcNote::KillingHitCappedByHp)
            ]
        );
        assert_eq!(
            rules.measured[&7],
            [
                Measured {
                    factor: 2.5,
                    on_target: 4,
                    without_flags: 8,
                    note: Some(CalcNote::SeasonModuleRateUnread),
                    fresh: true,
                    ignores_defence: true,
                },
                Measured {
                    factor: 3.0,
                    on_target: 4,
                    without_flags: 8,
                    note: Some(CalcNote::Unknown),
                    fresh: true,
                    ignores_defence: true,
                },
            ]
        );
        assert_eq!(unknown_notes(&r), [97, 98]);
    }

    fn data() -> CalcData {
        let mut d = CalcData {
            defence: 0.5,
            // Not a value any game table is known to have, so a fixed number in its place would show.
            variance: 0.07,
            ..Default::default()
        };
        d.coefs.insert(7, vec![2.0]);
        d.enhance.insert(7, HashMap::from([(20, 1.5)]));
        d.buffs.insert(
            100,
            vec![BuffParam {
                effect: v1::BuffEffect::Damage,
                value: 0.04,
                largest_only: false,
            }],
        );
        d.buffs.insert(
            101,
            vec![BuffParam {
                effect: v1::BuffEffect::Damage,
                value: 0.014,
                largest_only: false,
            }],
        );
        d.buffs.insert(
            102,
            vec![BuffParam {
                effect: v1::BuffEffect::Taken,
                value: 0.1,
                largest_only: false,
            }],
        );
        d.buffs.insert(
            103,
            vec![BuffParam {
                effect: v1::BuffEffect::Bonus,
                value: 0.15,
                largest_only: true,
            }],
        );
        d.buff_skills.insert(100, 55);
        d.rules = Rules {
            crit: 2.4,
            multi_hit: 1.1,
            counter: 1.05,
            rapid: 1.2,
            on_broken: 1.9,
            ..Default::default()
        };
        d
    }

    #[test]
    fn a_hit_as_a_receipt() {
        let d = data();
        let grades = BTreeMap::from([(9, 20)]);
        let slots = BTreeMap::from([(7, "4".to_string()), (9, "4".to_string())]);
        let h = HitIn {
            skill: 7,
            flags: flag::CRITICAL,
            attack: Some(1000),
            defence: None,
            grades: &grades,
            slots: &slots,
            on_self: &[(100, 5), (101, 10), (103, 1)],
            on_target: &[(102, 1)],
            fresh: &[],
        };
        let c = work_out(&d, &h, 20_000).unwrap();
        // The roll is the tables' own, carried for the receipt.
        assert_eq!(c.variance, d.variance);
        assert_eq!((c.coef, c.enhance, c.base), (2.0, 1.5, 3000.0));
        let kinds: Vec<(StepKind, f64, bool)> = c
            .steps
            .iter()
            .map(|s| (s.kind, s.factor, s.inferred))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (StepKind::Dmg, 1.34, false),
                (StepKind::Taken, 1.1, false),
                (StepKind::Other, 1.15, true),
                (StepKind::Crit, 2.4, true)
            ]
        );
        assert_eq!(
            c.steps[0].sources[0],
            CalcSource {
                key: 100,
                skill: Some(55),
                stacks: 5,
                value: 0.2,
                on_target: false
            }
        );
        assert_eq!(c.predicted, round(3000.0 * 1.34 * 1.15 * 1.1 * 2.4, 2));
        assert!(c.missing.is_empty());
        // No attack power known: nothing to work out.
        assert!(work_out(&d, &HitIn { attack: None, ..h }, 1).is_none());
    }

    const KILLER: u32 = 21;

    #[test]
    fn the_cores_rules_apply_to_the_skills_they_name() {
        let mut d = data();
        d.coefs.insert(KILLER, vec![0.75]);
        d.coefs.insert(8, vec![1.0]);
        d.rules.ignores_defence_on_kill.insert(KILLER);
        d.rules
            .skill_notes
            .insert(KILLER, CalcNote::FactorSourceUnknown);
        d.rules.flag_notes = vec![(
            flag::KILLED.trailing_zeros(),
            CalcNote::KillingHitCappedByHp,
        )];
        let (none, no_slots) = (BTreeMap::new(), BTreeMap::new());
        let hit = |skill, flags| HitIn {
            skill,
            flags,
            attack: Some(1000),
            defence: None,
            grades: &none,
            slots: &no_slots,
            on_self: &[],
            on_target: &[],
            fresh: &[],
        };
        // The coefficient is the one the core resolved, as it is.
        let plain = work_out(&d, &hit(KILLER, 0), 9000).unwrap();
        assert_eq!(
            (plain.coef, plain.missing.as_slice()),
            (
                0.75,
                &[CalcGap::Note {
                    note: CalcNote::FactorSourceUnknown
                }][..]
            )
        );
        // A killing hit of a listed skill: the standard defence factor is taken back out; the killing flag's note
        // is not for it.
        let kill = work_out(&d, &hit(KILLER, flag::KILLED), 9000).unwrap();
        assert_eq!(
            kill.steps.last().map(|s| (s.kind, s.factor)),
            Some((StepKind::Execute, 2.0))
        );
        assert_eq!(
            kill.missing,
            vec![CalcGap::Note {
                note: CalcNote::FactorSourceUnknown
            }]
        );
        let (a, n) = (flag::RAPID, flag::COUNTER);
        // A coefficient by kind of hit: the first case whose flags the hit all has, else the skill's own.
        d.rules
            .coef_by_flags
            .insert(KILLER, vec![(a | n, 0.5), (a, 0.6)]);
        let coef = |flags| work_out(&d, &hit(KILLER, flags), 9000).unwrap().coef;
        assert_eq!(
            (coef(a | n | flag::CRITICAL), coef(a), coef(n)),
            (0.5, 0.6, 0.75)
        );
        // Another skill's killing hit is an ordinary hit (with the flag's note).
        let other = work_out(&d, &hit(8, flag::KILLED), 9000).unwrap();
        assert!(other.steps.iter().all(|s| s.kind != StepKind::Execute));
        assert_eq!(
            other.missing,
            vec![CalcGap::Note {
                note: CalcNote::KillingHitCappedByHp
            }]
        );
        // With the target's defence known: no execute step and no defence step for the killing hit.
        let d = with_armor(d);
        let def = |skill, flags| HitIn {
            defence: Some(10000),
            ..hit(skill, flags)
        };
        let kill = work_out(&d, &def(KILLER, flag::KILLED), 9000).unwrap();
        assert!(kill.steps.is_empty() && kill.defence == Some(10000));
        let plain = work_out(&d, &def(KILLER, 0), 9000).unwrap();
        assert_eq!(
            plain.steps.last().map(|s| (s.kind, s.factor)),
            Some((StepKind::Defence, 0.5))
        );
        assert_eq!(plain.defence, Some(10000));
    }

    #[test]
    fn without_the_cores_rules_no_rule_applies() {
        let mut d = data();
        d.rules = Rules::default();
        let (none, no_slots) = (BTreeMap::new(), BTreeMap::new());
        let h = HitIn {
            skill: 7,
            flags: flag::CRITICAL | flag::RAPID | flag::KILLED,
            attack: Some(1000),
            defence: None,
            grades: &none,
            slots: &no_slots,
            on_self: &[],
            on_target: &[],
            fresh: &[],
        };
        let c = work_out(&d, &h, 1).unwrap();
        assert!(c.steps.is_empty() && c.missing.len() == 1);
    }

    fn with_armor(mut d: CalcData) -> CalcData {
        d.level_cap = 100;
        d.armor_scale.insert(100, 10000.0);
        d
    }

    #[test]
    fn defence_curve() {
        let d = with_armor(data());
        assert_eq!(defence_factor(&d, Some(0)), Some(1.0));
        assert_eq!(defence_factor(&d, Some(10000)), Some(0.5));
        assert!((defence_factor(&d, Some(15000)).unwrap() - 10000.0 / 25000.0).abs() < 1e-12);
        assert_eq!(defence_factor(&d, None), None);
        // No scale for the level cap: not worked out.
        assert_eq!(
            defence_factor(&CalcData { level_cap: 90, ..d }, Some(1)),
            None
        );
    }

    #[test]
    fn reductions_and_defence_changes_on_the_target() {
        let mut d = with_armor(data());
        d.buffs.insert(
            200,
            vec![BuffParam {
                effect: v1::BuffEffect::Reduction,
                value: 0.1,
                largest_only: false,
            }],
        );
        d.buffs.insert(
            201,
            vec![BuffParam {
                effect: v1::BuffEffect::Reduction,
                value: 0.15,
                largest_only: false,
            }],
        );
        d.buffs.insert(
            202,
            vec![BuffParam {
                effect: v1::BuffEffect::Defence,
                value: -0.25,
                largest_only: false,
            }],
        );
        let (g, sl) = (BTreeMap::new(), BTreeMap::new());
        let h = HitIn {
            skill: 7,
            flags: flag::RAPID,
            attack: Some(1000),
            defence: Some(20000),
            grades: &g,
            slots: &sl,
            on_self: &[],
            on_target: &[(200, 2), (201, 1), (202, 2)],
            fresh: &[],
        };
        let c = work_out(&d, &h, 1).unwrap();
        let step = |k| c.steps.iter().find(|s| s.kind == k).unwrap();
        // 1 − (0.1 × 2 + 0.15)
        assert_eq!(step(StepKind::Reduction).factor, 0.65);
        assert_eq!(step(StepKind::Rapid).factor, 1.2);
        // Defence 20000 × (1 − 0.5) = 10000: a half.
        let def = step(StepKind::Defence);
        assert_eq!(def.factor, 0.5);
        assert_eq!(def.sources[0].value, -0.5);
        let order: Vec<_> = c.steps.iter().map(|s| s.kind).collect();
        assert_eq!(
            order,
            vec![StepKind::Reduction, StepKind::Rapid, StepKind::Defence]
        );
        // Reductions past all of it leave nothing.
        let h = HitIn {
            on_target: &[(201, 9)],
            flags: 0,
            ..h
        };
        assert_eq!(work_out(&d, &h, 1).unwrap().steps[0].factor, 0.0);
    }

    #[test]
    fn a_skill_takes_the_enhancement_of_the_one_the_core_names() {
        let (field, parent) = (30, 31);
        let mut d = data();
        d.coefs.insert(field, vec![1.0]);
        d.enhance.insert(parent, HashMap::from([(20, 1.5)]));
        d.rules.enhance_as.insert(field, parent);
        let grades = BTreeMap::from([(parent, 20)]);
        let sl = BTreeMap::new();
        let h = HitIn {
            skill: field,
            flags: 0,
            attack: Some(1000),
            defence: None,
            grades: &grades,
            slots: &sl,
            on_self: &[],
            on_target: &[],
            fresh: &[],
        };
        assert_eq!(work_out(&d, &h, 1).unwrap().enhance, 1.5);
    }

    #[test]
    fn a_skills_own_bonus() {
        let mut d = data();
        d.coefs.insert(40, vec![6.0]);
        let (none, no_slots) = (BTreeMap::new(), BTreeMap::new());
        let hit = |flags| HitIn {
            skill: 40,
            flags,
            attack: Some(1000),
            defence: None,
            grades: &none,
            slots: &no_slots,
            on_self: &[],
            on_target: &[],
            fresh: &[],
        };
        let step = |d: &CalcData, flags| {
            work_out(d, &hit(flags), 1)
                .unwrap()
                .steps
                .into_iter()
                .find(|s| s.kind == StepKind::SkillBonus)
                .map(|s| (s.factor, s.inferred))
        };
        assert_eq!(step(&d, 0), None);
        d.rules.skill_bonus.insert(40, (1.8, 0.85));
        assert_eq!(step(&d, 0), Some((1.8, true)));
        assert_eq!(step(&d, flag::BREAK_EXTENDED), Some((1.53, true)));
    }

    #[test]
    fn grade_by_button_and_unknown() {
        let d = data();
        let grades = BTreeMap::from([(9, 20)]);
        let slots = BTreeMap::from([(7, "4".to_string()), (9, "4".to_string())]);
        let h = HitIn {
            skill: 7,
            flags: 0,
            attack: Some(1000),
            defence: None,
            grades: &grades,
            slots: &slots,
            on_self: &[],
            on_target: &[],
            fresh: &[],
        };
        assert_eq!(work_out(&d, &h, 1).unwrap().enhance, 1.5);
        let none = BTreeMap::new();
        let c = work_out(&d, &HitIn { grades: &none, ..h }, 1).unwrap();
        assert_eq!(c.enhance, 1.0);
        assert_eq!(c.missing, vec![CalcGap::GradeUnknown]);
        // A grade its table does not have; a skill with two coefficients.
        let g5 = BTreeMap::from([(9, 5)]);
        let c = work_out(&d, &HitIn { grades: &g5, ..h }, 1).unwrap();
        assert_eq!(
            (c.enhance, c.missing),
            (1.0, vec![CalcGap::GradeNotInTable { grade: 5 }])
        );
        let mut two = data();
        two.coefs.insert(7, vec![2.0, 3.0]);
        let c = work_out(&two, &h, 1).unwrap();
        assert_eq!((c.coef, c.missing), (2.0, vec![CalcGap::ManyCoefs]));
        // As the UI gets them.
        assert_eq!(
            serde_json::to_string(&[CalcGap::GradeNotInTable { grade: 5 }, CalcGap::ManyCoefs])
                .unwrap(),
            r#"[{"kind":"gradeNotInTable","grade":5},{"kind":"manyCoefs"}]"#
        );
    }

    #[test]
    fn target_factor_is_the_median() {
        let c = |p: f64| {
            Some(HitCalc {
                attack: 1.0,
                coef: 1.0,
                enhance: 1.0,
                base: p,
                steps: vec![],
                predicted: p,
                defence: None,
                target: None,
                rest: 0.0,
                variance: 0.05,
                missing: vec![],
                own: None,
            })
        };
        let mut hits: Vec<(u64, u64, u64, Option<HitCalc>)> =
            (1..=5).map(|i| (1, 100 * i, 0, c(200.0))).collect();
        hits.push((1, 1000, flag::KILLED, c(200.0)));
        hits.push((2, 50, 0, c(100.0)));
        set_targets(&mut hits);
        assert_eq!(hits[0].3.as_ref().unwrap().target, Some(1.5));
        assert_eq!(hits[0].3.as_ref().unwrap().rest, round(100.0 / 300.0, 4));
        assert_eq!(hits[5].3.as_ref().unwrap().target, Some(1.5));
        assert_eq!(hits[6].3.as_ref().unwrap().target, None);
        assert_eq!(hits[6].3.as_ref().unwrap().rest, 0.5);
        // Too few hits on a kind: with the defence worked out, the median over all such hits (kind 3's single
        // hit takes the one over kinds 2 and 3).
        let with_def = |p: f64| {
            c(p).map(|c| HitCalc {
                defence: Some(1),
                ..c
            })
        };
        let mut hits: Vec<(u64, u64, u64, Option<HitCalc>)> =
            (1..=4).map(|i| (2, 100 * i, 0, with_def(100.0))).collect();
        hits.push((3, 500, 0, with_def(100.0)));
        hits.push((1, 50, 0, c(100.0)));
        set_targets(&mut hits);
        assert_eq!(hits[4].3.as_ref().unwrap().target, Some(3.0));
        assert_eq!(hits[0].3.as_ref().unwrap().target, Some(3.0));
        assert_eq!(hits[5].3.as_ref().unwrap().target, None);
    }

    #[test]
    fn each_kind_has_its_own_factor_after_defence() {
        let c = |p: f64| {
            Some(HitCalc {
                attack: 1.0,
                coef: 1.0,
                enhance: 1.0,
                base: p,
                steps: vec![],
                predicted: p,
                defence: Some(1),
                target: None,
                rest: 0.0,
                variance: 0.05,
                missing: vec![],
                own: None,
            })
        };
        let mut hits: Vec<(u64, u64, u64, Option<HitCalc>)> = (0..5)
            .map(|_| (1, 90, 0, c(100.0)))
            .chain((0..5).map(|_| (2, 100, 0, c(100.0))))
            .collect();
        set_targets(&mut hits);
        assert_eq!(hits[0].3.as_ref().unwrap().target, Some(0.9));
        assert_eq!(hits[5].3.as_ref().unwrap().target, Some(1.0));
    }

    #[test]
    fn a_measured_extra_and_its_own_target_factor() {
        let mut d = data();
        let marked = Measured {
            factor: 2.5,
            on_target: 300,
            without_flags: flag::MULTI_HIT,
            note: Some(CalcNote::CoefFromExplosion),
            ..Default::default()
        };
        let plain = Measured {
            factor: 1.2,
            note: Some(CalcNote::FactorSourceUnknown),
            ..Default::default()
        };
        d.rules.measured.insert(7, vec![marked, plain]);
        let (none, no_slots) = (BTreeMap::new(), BTreeMap::new());
        let hit = |flags, on_target| HitIn {
            skill: 7,
            flags,
            attack: Some(1000),
            defence: Some(1),
            grades: &none,
            slots: &no_slots,
            on_self: &[],
            on_target,
            fresh: &[],
        };
        let case = |c: &HitCalc| {
            (
                c.steps
                    .iter()
                    .find(|s| s.kind == StepKind::Measured)
                    .map(|s| (s.factor, s.inferred, s.sources.len())),
                c.own,
            )
        };
        let under = [(300, 1)];
        assert_eq!(
            case(&work_out(&d, &hit(0, &under), 1).unwrap()),
            (Some((2.5, true, 1)), Some((7, 0, 2.5)))
        );
        let c = work_out(&d, &hit(flag::MULTI_HIT, &under), 1).unwrap();
        assert_eq!(case(&c), (Some((1.2, true, 0)), Some((7, 1, 1.2))));
        assert!(c.missing.contains(&CalcGap::Note {
            note: CalcNote::FactorSourceUnknown
        }));
        assert_eq!(
            case(&work_out(&data(), &hit(0, &under), 1).unwrap()),
            (None, None)
        );
        // Only when just put on by the dealer: then also no defence step.
        let mut d = with_armor(data());
        d.rules.measured.insert(
            7,
            vec![Measured {
                factor: 1.2,
                on_target: 300,
                fresh: true,
                ignores_defence: true,
                ..Default::default()
            }],
        );
        let steps = |h: &HitIn| {
            work_out(&d, h, 1)
                .unwrap()
                .steps
                .iter()
                .map(|s| s.kind)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            steps(&hit(0, &under)),
            [StepKind::Defence],
            "on, but not just put on by the dealer"
        );
        assert_eq!(
            steps(&HitIn {
                fresh: &[300],
                ..hit(0, &under)
            }),
            [StepKind::Measured]
        );
        // Its kind's factor sees it with the defence step it skipped.
        let f = defence_factor(&d, Some(1)).unwrap();
        let own = work_out(
            &d,
            &HitIn {
                fresh: &[300],
                ..hit(0, &under)
            },
            1,
        )
        .unwrap()
        .own
        .unwrap();
        assert!((own.2 - 1.2 / f).abs() < 1e-12);

        // The kind's factor is as without the extra; the hits with one learn their own.
        let calc = |p: f64, own| {
            Some(HitCalc {
                attack: 1.0,
                coef: 1.0,
                enhance: 1.0,
                base: p,
                steps: vec![],
                predicted: p,
                defence: Some(1),
                target: None,
                rest: 0.0,
                variance: 0.05,
                missing: vec![],
                own,
            })
        };
        let others = (0..5).map(|_| (1, 90, 0, calc(100.0, None)));
        // Without the extra they'd be 120 / 100: the kind's 0.9 doesn't hold for them.
        let measured = (0..5).map(|_| (1, 120, 0, calc(120.0, Some((7, 1, 1.2)))));
        let mut hits: Vec<(u64, u64, u64, Option<HitCalc>)> = others.chain(measured).collect();
        set_targets(&mut hits);
        let t = |i: usize| hits[i].3.as_ref().unwrap().target;
        assert_eq!(
            (t(0), t(5)),
            (Some(1.05), Some(1.0)),
            "kind: over 0.9 ×5 and 1.2 ×5, the extra taken out; theirs: 1"
        );
        let mut few: Vec<(u64, u64, u64, Option<HitCalc>)> =
            (0..5).map(|_| (2, 90, 0, calc(100.0, None))).collect();
        few.push((2, 120, 0, calc(100.0, Some((7, 1, 1.2)))));
        few.extend((0..5).map(|_| (3, 110, 0, calc(100.0, Some((7, 1, 1.2))))));
        set_targets(&mut few);
        let t = |i: usize| few[i].3.as_ref().unwrap().target;
        assert_eq!(
            (t(0), t(5), t(6)),
            (Some(0.9), Some(1.1), Some(1.1)),
            "too few on kind 2: over all kinds"
        );
    }

    #[test]
    fn flag_words() {
        assert_eq!(
            tags(flag::CRITICAL | flag::MULTI_HIT | flag::ELEMENTS[4].0 | flag::ON_BROKEN),
            vec!["crit", "broken", "multiHit", "ice"]
        );
    }
}
