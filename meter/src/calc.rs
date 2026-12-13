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
    // 「推論」 fitted or guessed: the least number of hits in a pool for a median to exist.
    /// Least hits on a monster kind to tell its own factor from.
    pub const TARGET_MIN_HITS: usize = 5;
    // 「推論」 the server sends both in the same moment.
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

impl From<&v1::CalcTables> for CalcData {
    fn from(t: &v1::CalcTables) -> Self {
        CalcData {
            buffs: t
                .buffs
                .iter()
                .map(|(&k, b)| {
                    let params = b
                        .params
                        .iter()
                        .map(|p| BuffParam {
                            effect: p.effect(),
                            value: p.value,
                            largest_only: p.largest_only,
                        })
                        .collect();
                    (k, params)
                })
                .collect(),
            buff_skills: t.buff_skills.iter().map(|(&k, &v)| (k, v)).collect(),
            coefs: t
                .coefs
                .iter()
                .map(|(&k, n)| (k, n.values.clone()))
                .collect(),
            enhance: t
                .enhance
                .iter()
                .map(|(&k, g)| (k, g.by_grade.iter().map(|(&g, &m)| (g, m)).collect()))
                .collect(),
            variance: t.variance,
            defence: t.defence,
            level_cap: t.level_cap,
            armor_scale: t.armor_scale.iter().map(|(&k, &v)| (k, v)).collect(),
            rules: t.rules.as_ref().map_or_else(Rules::default, Rules::from),
        }
    }
}

impl From<&v1::CalcRules> for Rules {
    fn from(r: &v1::CalcRules) -> Self {
        let mut flag_notes: Vec<(u32, CalcNote)> = r
            .flag_note
            .iter()
            .filter_map(|(&k, &n)| CalcNote::from_v1(n).map(|n| (k, n)))
            .collect();
        flag_notes.sort();
        Rules {
            // 「推論」 the multipliers apply to every dealer: `Fitted.jobs` and `hits` are not read (as before
            // contract 1.22).
            crit: fitted(&r.crit),
            multi_hit: fitted(&r.multi_hit),
            counter: fitted(&r.counter),
            rapid: fitted(&r.rapid),
            on_broken: fitted(&r.on_broken),
            enhance_as: r.enhance_as.iter().map(|(&k, &v)| (k, v)).collect(),
            skill_bonus: r
                .skill_bonus
                .iter()
                .map(|(&k, b)| (k, (b.factor, b.extended)))
                .collect(),
            ignores_defence_on_kill: r.ignores_defence_on_kill.iter().copied().collect(),
            skill_notes: r
                .skill_note
                .iter()
                .filter_map(|(&k, &n)| CalcNote::from_v1(n).map(|n| (k, n)))
                .collect(),
            flag_notes,
            coef_by_flags: r
                .coef_by_flags
                .iter()
                .map(|(&k, c)| (k, c.cases.iter().map(|c| (c.flags, c.coef)).collect()))
                .collect(),
            measured: r
                .measured
                .iter()
                .map(|(&k, m)| {
                    let cases = m
                        .cases
                        .iter()
                        .map(|c| Measured {
                            factor: fitted(&c.fitted),
                            on_target: c.on_target,
                            without_flags: c.without_flags,
                            note: CalcNote::from_v1(c.note),
                            fresh: c.fresh,
                            ignores_defence: c.ignores_defence,
                        })
                        .collect();
                    (k, cases)
                })
                .collect(),
        }
    }
}

impl CalcNote {
    /// The note of the contract's number: none for 0, `Unknown` for one this build does not know.
    pub fn from_v1(n: i32) -> Option<Self> {
        Some(match n {
            0 => return None,
            1 => CalcNote::FactorSourceUnknown,
            2 => CalcNote::CoefFromExplosion,
            3 => CalcNote::EnhanceFromBaseSkill,
            4 => CalcNote::SeasonModuleRateUnread,
            5 => CalcNote::BasicAttackStagesShareId,
            6 => CalcNote::KillingHitCappedByHp,
            _ => CalcNote::Unknown,
        })
    }
}

/// The note numbers of the rules this build has no words for, sorted and each once.
pub fn unknown_notes(r: &v1::CalcRules) -> Vec<i32> {
    let mut all: Vec<i32> = r.skill_note.values().copied().collect();
    all.extend(r.flag_note.values().copied());
    for m in r.measured.values() {
        all.extend(m.cases.iter().map(|c| c.note));
    }
    all.retain(|&n| v1::CalcNote::try_from(n).is_err());
    all.sort_unstable();
    all.dedup();
    all
}

fn fitted(f: &Option<v1::Fitted>) -> f64 {
    f.as_ref().map_or(0.0, |f| f.value)
}

/// The words of a hit's flags, in a fixed order.
pub fn tags(flags: u64) -> Vec<String> {
    let words: [(u64, &str); 11] = [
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
    ];
    words
        .iter()
        .chain(flag::ELEMENTS.iter())
        .filter(|(mask, _)| flags & mask != 0)
        .map(|(_, w)| w.to_string())
        .collect()
}

/// A hit's calculation, from the tables: none when what it needs is not known.
pub(crate) fn work_out(d: &CalcData, h: &HitIn, actual: u64) -> Option<HitCalc> {
    let attack = h.attack? as f64;
    let execute = h.flags & flag::KILLED != 0 && d.rules.ignores_defence_on_kill.contains(&h.skill);
    let mut missing: Vec<CalcGap> = Vec::new();

    let by_flags = d.rules.coef_by_flags.get(&h.skill).and_then(|cases| {
        cases
            .iter()
            .find(|(f, _)| h.flags & f == *f)
            .map(|&(_, c)| c)
    });
    let coef = match by_flags {
        Some(c) => c,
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

    if let Some(&note) = d.rules.skill_notes.get(&h.skill) {
        missing.push(CalcGap::Note { note });
    }
    for &(bit, note) in &d.rules.flag_notes {
        if bit < 64 && (h.flags >> bit) & 1 != 0 && !(execute && bit == 5) {
            missing.push(CalcGap::Note { note });
        }
    }

    // 「推論」 enhancement and grade of the skill it is enhanced as; the coefficient stays the skill's own.
    let root = d.rules.enhance_as.get(&h.skill).copied().unwrap_or(h.skill);
    let enhance = match d.enhance.get(&root) {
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

    let source = |key: u32, stacks: u32, value: f64, on_target: bool| CalcSource {
        key,
        skill: d.buff_skills.get(&key).copied(),
        stacks,
        value: round(value, 6),
        on_target,
    };
    let mut kinds: Vec<(StepKind, Vec<CalcSource>)> = Vec::new();
    let mut largest: Vec<(StepKind, u32)> = Vec::new();
    let mut defence_by: Vec<CalcSource> = Vec::new();
    let add =
        |kinds: &mut Vec<(StepKind, Vec<CalcSource>)>, kind: StepKind, s: CalcSource| match kinds
            .iter_mut()
            .find(|(k, _)| *k == kind)
        {
            Some((_, v)) => v.push(s),
            None => kinds.push((kind, vec![s])),
        };

    for &(key, stacks) in h.on_self {
        for p in d.buffs.get(&key).into_iter().flatten() {
            let v = p.value * stacks as f64;
            let (kind, value) = match p.effect {
                v1::BuffEffect::Attack => (StepKind::Atk, v),
                v1::BuffEffect::AttackFlat => (StepKind::Atk, v / attack),
                v1::BuffEffect::Damage => (StepKind::Dmg, v),
                v1::BuffEffect::Final => (StepKind::Final, v),
                v1::BuffEffect::Bonus => (StepKind::Other, v),
                _ => continue,
            };
            add(&mut kinds, kind, source(key, stacks, value, false));
            if p.largest_only {
                largest.push((kind, key));
            }
        }
    }
    for &(key, stacks) in h.on_target {
        for p in d.buffs.get(&key).into_iter().flatten() {
            let v = p.value * stacks as f64;
            let kind = match p.effect {
                v1::BuffEffect::Taken => StepKind::Taken,
                v1::BuffEffect::Reduction => StepKind::Reduction,
                v1::BuffEffect::Defence => {
                    defence_by.push(source(key, stacks, v, true));
                    continue;
                }
                _ => continue,
            };
            let value = if kind == StepKind::Reduction { -v } else { v };
            add(&mut kinds, kind, source(key, stacks, value, true));
            if p.largest_only {
                largest.push((kind, key));
            }
        }
    }
    kinds.sort_by_key(|(k, _)| *k);

    let mut steps: Vec<CalcStep> = Vec::new();
    for (kind, sources) in kinds {
        let one = |s: &CalcSource| largest.contains(&(kind, s.key));
        let any = sources.iter().any(one);
        let (factor, inferred) = if kind == StepKind::Final {
            (sources.iter().fold(1.0, |a, s| a * (1.0 + s.value)), false)
        } else {
            let plain: f64 = sources.iter().filter(|s| !one(s)).map(|s| s.value).sum();
            let top = sources
                .iter()
                .filter(|s| one(s))
                .fold(0.0, |a, s| f64::max(a, s.value));
            let total = plain + top;
            let f = if kind == StepKind::Reduction {
                f64::max(1.0 + total, 0.0)
            } else {
                1.0 + total
            };
            (f, any)
        };
        steps.push(CalcStep {
            kind,
            factor: round(factor, 6),
            inferred,
            sources,
        });
    }

    // 「推論」 a skill's own bonus, and the longer one on a hit that extended a break.
    if let Some(&(factor, extended)) = d.rules.skill_bonus.get(&h.skill)
        && factor > 0.0
    {
        let f = if h.flags & flag::BREAK_EXTENDED != 0 && extended > 0.0 {
            factor * extended
        } else {
            factor
        };
        steps.push(CalcStep {
            kind: StepKind::SkillBonus,
            factor: round(f, 6),
            inferred: true,
            sources: Vec::new(),
        });
    }

    let mut own = None;
    let mut ignores_defence = false;
    if let Some((i, m)) = measured_case(d, h) {
        ignores_defence = m.ignores_defence;
        let sources = if m.on_target == 0 {
            Vec::new()
        } else {
            vec![source(m.on_target, 1, m.factor - 1.0, true)]
        };
        steps.push(CalcStep {
            kind: StepKind::Measured,
            factor: round(m.factor, 6),
            inferred: true,
            sources,
        });
        if let Some(note) = m.note {
            missing.push(CalcGap::Note { note });
        }
        own = Some((h.skill, i, m.factor));
    }

    // 「推論」 the fitted multipliers of the hit kinds; the factor is stored as fitted.
    let mut flagged = |on: bool, kind: StepKind, factor: f64| {
        if on && factor > 0.0 {
            steps.push(CalcStep {
                kind,
                factor,
                inferred: true,
                sources: Vec::new(),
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
    let adj = f64::max(1.0 + by, 0.0);
    let defence_in = h.defence.map(|x| ((x as f64) * adj).round() as u64);
    let def = defence_factor(d, defence_in);
    match (def, execute || ignores_defence) {
        (Some(_), true) => {}
        (Some(f), false) => steps.push(CalcStep {
            kind: StepKind::Defence,
            factor: round(f, 6),
            inferred: true,
            sources: defence_by,
        }),
        // 「推論」 the execute step takes the standard defence back out of the target's factor.
        (None, true) if d.defence > 0.0 => {
            flagged(true, StepKind::Execute, round(1.0 / d.defence, 6));
        }
        (None, _) => {}
    }

    // 「推論」 a measured hit that skips the defence step is counted by its kind as it would be with it.
    if let Some(o) = own.as_mut()
        && ignores_defence
        && !execute
    {
        match def {
            Some(f) if f > 0.0 => o.2 /= f,
            Some(_) => {}
            None => {
                let ex = steps
                    .iter()
                    .find(|s| s.kind == StepKind::Execute)
                    .map_or(1.0, |s| s.factor);
                o.2 *= ex;
            }
        }
    }

    let product = steps.iter().fold(1.0, |a, s| a * s.factor);
    let predicted = base * product;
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

/// The first measured case of the hit's skill that the hit fits: its position and the case.
pub(crate) fn measured_case<'d>(d: &'d CalcData, h: &HitIn) -> Option<(usize, &'d Measured)> {
    d.rules
        .measured
        .get(&h.skill)?
        .iter()
        .enumerate()
        .find(|(_, m)| {
            let on = m.on_target == 0
                || if m.fresh {
                    h.fresh.contains(&m.on_target)
                } else {
                    h.on_target.iter().any(|e| e.0 == m.on_target)
                };
            m.factor > 0.0
                && on
                && (m.without_flags == 0 || (h.flags & m.without_flags) != m.without_flags)
        })
}

/// The share of damage a target's defence lets through. 「推論」 the tables do not give the curve: half at
/// `K = scale × standard / (1 - standard)`, `K / (K + defence)`.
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

/// The enhancement grade of a skill: its own, else the one of the skills on its button when they share one.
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
    if on.len() == 1 { Some(on[0]) } else { None }
}

/// Whether a hit counts toward its target's factor: a killing hit is capped by the HP left, so it does not.
pub(crate) fn sets_target(flags: u64) -> bool {
    flags & flag::KILLED == 0
}

pub(crate) fn round(v: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (v * m).round() / m
}

/// The median of at least [`inferred::TARGET_MIN_HITS`] values.
fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.len() < inferred::TARGET_MIN_HITS {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

fn medians<K: std::hash::Hash + Eq>(pools: HashMap<K, Vec<f64>>) -> HashMap<K, f64> {
    pools
        .into_iter()
        .filter_map(|(k, v)| median(v).map(|m| (k, m)))
        .collect()
}

/// Gives each hit the factor for what is not known (`target`) and what is left of it (`rest`): hits are
/// (kind of target, actual damage, flags, calculation).
pub(crate) fn set_targets(hits: &mut [(u64, u64, u64, Option<HitCalc>)]) {
    let mut by_kind: HashMap<u64, Vec<f64>> = HashMap::new();
    let mut with_defence: Vec<f64> = Vec::new();
    let mut own_by_kind: HashMap<(u64, u32, usize), Vec<f64>> = HashMap::new();
    let mut own_with_defence: HashMap<(u32, usize), Vec<f64>> = HashMap::new();
    for (kind, actual, flags, calc) in hits.iter() {
        let Some(c) = calc else { continue };
        let positive = c.predicted > 0.0;
        if !positive || !sets_target(*flags) {
            continue;
        }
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
    let by_kind = medians(by_kind);
    let shared = median(with_defence);
    let own_by_kind = medians(own_by_kind);
    let own_shared = medians(own_with_defence);

    for (kind, actual, _, calc) in hits.iter_mut() {
        let Some(c) = calc else { continue };
        let has_defence = c.defence.is_some();
        let kind_factor = by_kind
            .get(kind)
            .copied()
            .or(if has_defence { shared } else { None });
        let m = match c.own {
            Some((skill, case, _)) => own_by_kind
                .get(&(*kind, skill, case))
                .copied()
                .or(if has_defence {
                    own_shared.get(&(skill, case)).copied()
                } else {
                    None
                })
                .or(kind_factor),
            None => kind_factor,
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

#[cfg(test)]
mod tests {
    use super::*;

    const NO_GRADES: BTreeMap<u32, u32> = BTreeMap::new();
    const NO_SLOTS: BTreeMap<u32, String> = BTreeMap::new();

    fn f0() -> CalcData {
        CalcData {
            coefs: HashMap::from([(1, vec![2.0])]),
            variance: 0.1,
            ..Default::default()
        }
    }

    fn fd() -> CalcData {
        CalcData {
            level_cap: 60,
            armor_scale: HashMap::from([(60, 1000.0)]),
            defence: 0.5,
            ..f0()
        }
    }

    fn buff(effect: v1::BuffEffect, value: f64, largest_only: bool) -> BuffParam {
        BuffParam {
            effect,
            value,
            largest_only,
        }
    }

    struct In {
        skill: u32,
        flags: u64,
        attack: Option<u64>,
        defence: Option<u64>,
        grades: BTreeMap<u32, u32>,
        slots: BTreeMap<u32, String>,
        on_self: Vec<(u32, u32)>,
        on_target: Vec<(u32, u32)>,
        fresh: Vec<u32>,
    }

    impl In {
        fn new() -> In {
            In {
                skill: 1,
                flags: 0,
                attack: Some(1000),
                defence: None,
                grades: NO_GRADES,
                slots: NO_SLOTS,
                on_self: vec![],
                on_target: vec![],
                fresh: vec![],
            }
        }
        fn run(&self, d: &CalcData, actual: u64) -> Option<HitCalc> {
            work_out(
                d,
                &HitIn {
                    skill: self.skill,
                    flags: self.flags,
                    attack: self.attack,
                    defence: self.defence,
                    grades: &self.grades,
                    slots: &self.slots,
                    on_self: &self.on_self,
                    on_target: &self.on_target,
                    fresh: &self.fresh,
                },
                actual,
            )
        }
    }

    fn src(key: u32, skill: Option<u32>, stacks: u32, value: f64, on_target: bool) -> CalcSource {
        CalcSource {
            key,
            skill,
            stacks,
            value,
            on_target,
        }
    }

    fn kinds(c: &HitCalc) -> Vec<(StepKind, f64, bool)> {
        c.steps
            .iter()
            .map(|s| (s.kind, s.factor, s.inferred))
            .collect()
    }

    #[test]
    fn t1_plain() {
        let c = In::new().run(&f0(), 2000).unwrap();
        assert_eq!(c.attack, 1000.0);
        assert_eq!(c.coef, 2.0);
        assert_eq!(c.enhance, 1.0);
        assert_eq!(c.base, 2000.0);
        assert!(c.steps.is_empty() && c.missing.is_empty());
        assert_eq!(c.predicted, 2000.0);
        assert_eq!(c.defence, None);
        assert_eq!(c.target, None);
        assert_eq!(c.rest, 1.0);
        assert_eq!(c.variance, 0.1);
        assert_eq!(c.own, None);
    }

    #[test]
    fn t2_none() {
        let mut i = In::new();
        i.attack = None;
        assert!(i.run(&f0(), 2000).is_none());
        let mut i = In::new();
        i.skill = 9;
        assert!(i.run(&f0(), 2000).is_none());
        for coefs in [vec![0.0], vec![]] {
            let mut d = f0();
            d.coefs.insert(1, coefs);
            assert!(In::new().run(&d, 2000).is_none());
        }
    }

    #[test]
    fn t3_many_coefs() {
        let mut d = f0();
        d.coefs.insert(1, vec![2.0, 3.0]);
        let c = In::new().run(&d, 2000).unwrap();
        assert_eq!(c.coef, 2.0);
        assert_eq!(c.missing, [CalcGap::ManyCoefs]);
        assert_eq!(c.predicted, 2000.0);
    }

    #[test]
    fn t4_t5_attack_buffs() {
        let mut d = f0();
        d.buffs
            .insert(10, vec![buff(v1::BuffEffect::Attack, 0.25, false)]);
        d.buff_skills.insert(10, 77);
        let mut i = In::new();
        i.on_self = vec![(10, 2)];
        let c = i.run(&d, 3000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Atk, 1.5, false)]);
        assert_eq!(c.steps[0].sources, [src(10, Some(77), 2, 0.5, false)]);
        assert_eq!((c.predicted, c.rest), (3000.0, 1.0));

        d.buffs
            .insert(11, vec![buff(v1::BuffEffect::AttackFlat, 300.0, false)]);
        i.on_self = vec![(10, 2), (11, 1)];
        let c = i.run(&d, 3000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Atk, 1.8, false)]);
        assert_eq!(c.steps[0].sources[1], src(11, None, 1, 0.3, false));
        assert_eq!((c.predicted, c.rest), (3600.0, 0.8333));
    }

    #[test]
    fn t6_largest_only() {
        let mut d = f0();
        d.buffs
            .insert(20, vec![buff(v1::BuffEffect::Damage, 0.1, true)]);
        d.buffs
            .insert(21, vec![buff(v1::BuffEffect::Damage, 0.3, true)]);
        d.buffs
            .insert(22, vec![buff(v1::BuffEffect::Damage, 0.2, false)]);
        let mut i = In::new();
        i.on_self = vec![(20, 1), (21, 1), (22, 1)];
        let c = i.run(&d, 3000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Dmg, 1.5, true)]);
        let v: Vec<f64> = c.steps[0].sources.iter().map(|s| s.value).collect();
        assert_eq!(v, [0.1, 0.3, 0.2]);
        assert_eq!((c.predicted, c.rest), (3000.0, 1.0));
    }

    #[test]
    fn t7_t8_target_effects() {
        let mut d = f0();
        d.buffs
            .insert(30, vec![buff(v1::BuffEffect::Reduction, 0.2, true)]);
        let mut i = In::new();
        i.on_target = vec![(30, 1)];
        let c = i.run(&d, 2000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Reduction, 1.0, true)]);
        assert_eq!(c.steps[0].sources, [src(30, None, 1, -0.2, true)]);
        assert_eq!((c.predicted, c.rest), (2000.0, 1.0));

        let mut d = f0();
        d.buffs
            .insert(31, vec![buff(v1::BuffEffect::Reduction, 0.2, false)]);
        d.buffs
            .insert(32, vec![buff(v1::BuffEffect::Reduction, 1.5, false)]);
        d.buffs
            .insert(33, vec![buff(v1::BuffEffect::Taken, 0.1, false)]);
        let mut i = In::new();
        i.on_target = vec![(31, 1)];
        let c = i.run(&d, 1600).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Reduction, 0.8, false)]);
        assert_eq!((c.predicted, c.rest), (1600.0, 1.0));
        i.on_target = vec![(32, 1)];
        let c = i.run(&d, 0).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Reduction, 0.0, false)]);
        assert_eq!(c.steps[0].sources[0].value, -1.5);
        assert_eq!((c.predicted, c.rest), (0.0, 0.0));
        i.on_target = vec![(33, 2), (31, 1)];
        let c = i.run(&d, 2000).unwrap();
        assert_eq!(
            kinds(&c),
            [
                (StepKind::Taken, 1.2, false),
                (StepKind::Reduction, 0.8, false)
            ]
        );
        assert_eq!(c.steps[0].sources[0].value, 0.2);
        assert_eq!(c.steps[0].sources[0].stacks, 2);
        assert_eq!((c.predicted, c.rest), (1920.0, 1.0417));
    }

    #[test]
    fn t9_final() {
        let mut d = f0();
        d.buffs
            .insert(40, vec![buff(v1::BuffEffect::Final, 0.1, false)]);
        d.buffs.insert(
            41,
            vec![
                buff(v1::BuffEffect::Final, 0.2, true),
                buff(v1::BuffEffect::Bonus, 0.05, false),
            ],
        );
        let mut i = In::new();
        i.on_self = vec![(40, 1), (41, 1)];
        let c = i.run(&d, 3000).unwrap();
        assert_eq!(
            kinds(&c),
            [
                (StepKind::Final, 1.32, false),
                (StepKind::Other, 1.05, false)
            ]
        );
        assert_eq!((c.predicted, c.rest), (2772.0, 1.0823));
    }

    #[test]
    fn t10_t11_defence() {
        let mut i = In::new();
        i.defence = Some(1000);
        let c = i.run(&fd(), 1000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Defence, 0.5, true)]);
        assert!(c.steps[0].sources.is_empty());
        assert_eq!((c.predicted, c.defence, c.rest), (1000.0, Some(1000), 1.0));
        let c = In::new().run(&fd(), 1000).unwrap();
        assert!(c.steps.is_empty());
        assert_eq!((c.predicted, c.defence, c.rest), (2000.0, None, 0.5));

        let mut d = fd();
        d.buffs
            .insert(50, vec![buff(v1::BuffEffect::Defence, -0.5, false)]);
        i.on_target = vec![(50, 1)];
        let c = i.run(&d, 1000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Defence, 0.666667, true)]);
        assert_eq!(c.steps[0].sources, [src(50, None, 1, -0.5, true)]);
        assert_eq!(
            (c.predicted, c.defence, c.rest),
            (1333.33, Some(1000), 0.75)
        );
    }

    #[test]
    fn t12_execute() {
        let mut d = fd();
        d.rules.ignores_defence_on_kill.insert(1);
        let mut i = In::new();
        i.flags = flag::KILLED;
        i.defence = Some(1000);
        let c = i.run(&d, 2000).unwrap();
        assert!(c.steps.is_empty());
        assert_eq!((c.defence, c.predicted, c.rest), (Some(1000), 2000.0, 1.0));
        i.defence = None;
        let c = i.run(&d, 2000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Execute, 2.0, true)]);
        assert_eq!((c.predicted, c.defence, c.rest), (4000.0, None, 0.5));
    }

    #[test]
    fn t13_enhance() {
        let mut d = f0();
        d.enhance.insert(1, HashMap::from([(1, 1.1), (2, 1.2)]));
        let go = |i: &In, d: &CalcData| i.run(d, 2000).unwrap();
        let mut i = In::new();
        i.grades = BTreeMap::from([(1, 2)]);
        let c = go(&i, &d);
        assert_eq!((c.enhance, c.base), (1.2, 2400.0));
        i.grades = BTreeMap::from([(1, 0)]);
        assert_eq!(go(&i, &d).enhance, 1.0);
        i.grades = BTreeMap::from([(1, 3)]);
        let c = go(&i, &d);
        assert_eq!(c.enhance, 1.0);
        assert_eq!(c.missing, [CalcGap::GradeNotInTable { grade: 3 }]);
        i.grades = BTreeMap::new();
        let c = go(&i, &d);
        assert_eq!(c.enhance, 1.0);
        assert_eq!(c.missing, [CalcGap::GradeUnknown]);
        i.slots = BTreeMap::from([(1, "a".to_string()), (2, "a".to_string())]);
        i.grades = BTreeMap::from([(2, 2)]);
        let c = go(&i, &d);
        assert_eq!(c.enhance, 1.2);
        assert!(c.missing.is_empty());
        i.slots = BTreeMap::from([
            (1, "a".to_string()),
            (2, "a".to_string()),
            (3, "a".to_string()),
        ]);
        i.grades = BTreeMap::from([(2, 2), (3, 1)]);
        let c = go(&i, &d);
        assert_eq!(c.enhance, 1.0);
        assert_eq!(c.missing, [CalcGap::GradeUnknown]);

        d.rules.enhance_as.insert(5, 1);
        d.coefs.insert(5, vec![2.0]);
        let mut i = In::new();
        i.skill = 5;
        i.grades = BTreeMap::from([(1, 1)]);
        let c = go(&i, &d);
        assert_eq!((c.enhance, c.base, c.rest), (1.1, 2200.0, 0.9091));
    }

    #[test]
    fn t14_fixed_multipliers() {
        let mut d = f0();
        d.rules.crit = 1.2345678;
        d.rules.multi_hit = 1.3;
        d.rules.counter = 1.1;
        d.rules.rapid = 0.0;
        d.rules.on_broken = 1.5;
        let mut i = In::new();
        i.flags = flag::CRITICAL | flag::MULTI_HIT | flag::COUNTER | flag::RAPID | flag::ON_BROKEN;
        let c = i.run(&d, 5000).unwrap();
        assert_eq!(
            kinds(&c),
            [
                (StepKind::Crit, 1.2345678, true),
                (StepKind::MultiStrike, 1.3, true),
                (StepKind::Counter, 1.1, true),
                (StepKind::Break, 1.5, true),
            ]
        );
        assert_eq!((c.predicted, c.rest), (5296.3, 0.9441));
    }

    #[test]
    fn t15_skill_bonus() {
        let mut d = f0();
        d.rules.skill_bonus.insert(1, (1.5, 2.0));
        let c = In::new().run(&d, 3000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::SkillBonus, 1.5, true)]);
        assert_eq!((c.predicted, c.rest), (3000.0, 1.0));
        let mut i = In::new();
        i.flags = flag::BREAK_EXTENDED;
        let c = i.run(&d, 6000).unwrap();
        assert_eq!(kinds(&c), [(StepKind::SkillBonus, 3.0, true)]);
        assert_eq!(c.predicted, 6000.0);
        d.rules.skill_bonus.insert(1, (0.0, 2.0));
        let c = i.run(&d, 6000).unwrap();
        assert!(c.steps.is_empty());
        assert_eq!((c.predicted, c.rest), (2000.0, 3.0));
    }

    #[test]
    fn t16_coef_by_flags() {
        let mut d = f0();
        d.rules.coef_by_flags.insert(
            1,
            vec![
                (flag::CRITICAL | flag::POWERFUL, 4.0),
                (flag::CRITICAL, 3.0),
            ],
        );
        for (flags, coef, base) in [
            (flag::CRITICAL | flag::POWERFUL, 4.0, 4000.0),
            (flag::CRITICAL, 3.0, 3000.0),
            (0, 2.0, 2000.0),
        ] {
            let mut i = In::new();
            i.flags = flags;
            let c = i.run(&d, 0).unwrap();
            assert_eq!(
                (c.coef, c.base, c.predicted, c.rest),
                (coef, base, base, 0.0)
            );
        }
    }

    #[test]
    fn t17_notes() {
        let mut d = f0();
        d.rules.skill_notes.insert(1, CalcNote::CoefFromExplosion);
        d.rules.flag_notes = vec![
            (1, CalcNote::SeasonModuleRateUnread),
            (5, CalcNote::KillingHitCappedByHp),
            (70, CalcNote::Unknown),
        ];
        let mut i = In::new();
        i.flags = flag::KILLED | flag::ON_BROKEN;
        let note = |note| CalcGap::Note { note };
        d.rules.ignores_defence_on_kill.insert(1);
        let c = i.run(&d, 2000).unwrap();
        assert_eq!(
            c.missing,
            [
                note(CalcNote::CoefFromExplosion),
                note(CalcNote::SeasonModuleRateUnread)
            ]
        );
        assert!(c.steps.is_empty());
        d.rules.ignores_defence_on_kill.clear();
        let c = i.run(&d, 2000).unwrap();
        assert_eq!(
            c.missing,
            [
                note(CalcNote::CoefFromExplosion),
                note(CalcNote::SeasonModuleRateUnread),
                note(CalcNote::KillingHitCappedByHp)
            ]
        );
    }

    fn t18_data() -> CalcData {
        let mut d = fd();
        d.rules.measured.insert(
            1,
            vec![
                Measured {
                    factor: 1.5,
                    on_target: 50,
                    without_flags: flag::CRITICAL,
                    ..Default::default()
                },
                Measured {
                    factor: 2.0,
                    on_target: 51,
                    fresh: true,
                    ignores_defence: true,
                    note: Some(CalcNote::FactorSourceUnknown),
                    ..Default::default()
                },
                Measured {
                    factor: 1.25,
                    ..Default::default()
                },
            ],
        );
        d
    }

    #[test]
    fn t18_measured() {
        let d = t18_data();
        let mut i = In::new();
        i.defence = Some(1000);
        i.on_target = vec![(50, 1)];
        let c = i.run(&d, 1500).unwrap();
        assert_eq!(
            kinds(&c),
            [
                (StepKind::Measured, 1.5, true),
                (StepKind::Defence, 0.5, true)
            ]
        );
        assert_eq!(c.steps[0].sources, [src(50, None, 1, 0.5, true)]);
        assert_eq!((c.predicted, c.rest), (1500.0, 1.0));
        assert_eq!(c.own, Some((1, 0, 1.5)));

        i.flags = flag::CRITICAL;
        let c = i.run(&d, 1500).unwrap();
        assert_eq!(
            kinds(&c),
            [
                (StepKind::Measured, 1.25, true),
                (StepKind::Defence, 0.5, true)
            ]
        );
        assert!(c.steps[0].sources.is_empty());
        assert_eq!(
            (c.predicted, c.rest, c.own),
            (1250.0, 1.2, Some((1, 2, 1.25)))
        );

        i.flags = 0;
        i.on_target = vec![(51, 1)];
        let c = i.run(&d, 1500).unwrap();
        assert_eq!(c.own, Some((1, 2, 1.25)));

        i.fresh = vec![51];
        let c = i.run(&d, 1500).unwrap();
        assert_eq!(kinds(&c), [(StepKind::Measured, 2.0, true)]);
        assert_eq!(c.steps[0].sources, [src(51, None, 1, 1.0, true)]);
        assert_eq!(
            c.missing,
            [CalcGap::Note {
                note: CalcNote::FactorSourceUnknown
            }]
        );
        assert_eq!(
            (c.predicted, c.defence, c.rest, c.own),
            (4000.0, Some(1000), 0.375, Some((1, 1, 4.0)))
        );

        i.defence = None;
        let c = i.run(&d, 1500).unwrap();
        assert_eq!(
            kinds(&c),
            [
                (StepKind::Measured, 2.0, true),
                (StepKind::Execute, 2.0, true)
            ]
        );
        assert_eq!(
            (c.predicted, c.defence, c.rest, c.own),
            (8000.0, None, 0.1875, Some((1, 1, 4.0)))
        );
    }

    #[test]
    fn t19_round_and_tags() {
        assert_eq!(round(0.125, 2), 0.13);
        assert_eq!(round(-0.125, 2), -0.13);
        assert_eq!(round(2.5e-7, 6), 0.0);
        assert_eq!(round(-1e-9, 6).to_bits(), 0x8000_0000_0000_0000);
        assert_eq!(round(1e308, 6), f64::INFINITY);
        assert!(round(f64::NAN, 2).is_nan());
        assert_eq!(round(2.5, 0), 3.0);
        assert_eq!(round(1234.5, -2), 1200.0);
        assert_eq!(round(1250.0, -2), 1300.0);
        let ice = flag::ELEMENTS[4].0;
        let bleed = flag::ELEMENTS[0].0;
        assert_eq!(
            tags(
                flag::CRITICAL
                    | flag::SKILL_BREAK
                    | flag::KILLED
                    | ice
                    | bleed
                    | 1 << 6
                    | 1 << 12
                    | 1 << 13
            ),
            ["crit", "break", "killed", "bleed", "ice"]
        );
        assert!(tags(0).is_empty());
    }

    fn calc(predicted: f64, defence: Option<u64>, own: Option<(u32, usize, f64)>) -> HitCalc {
        HitCalc {
            attack: 0.0,
            coef: 0.0,
            enhance: 0.0,
            base: 0.0,
            steps: vec![],
            predicted,
            defence,
            target: None,
            rest: 0.0,
            variance: 0.0,
            missing: vec![],
            own,
        }
    }

    #[test]
    fn t20_set_targets() {
        let mut w: Vec<(u64, u64, u64, Option<HitCalc>)> = [90, 110, 100, 120, 80]
            .into_iter()
            .map(|a| (1, a, 0, Some(calc(100.0, None, None))))
            .collect();
        w.push((1, 1000, flag::KILLED, Some(calc(100.0, None, None))));
        w.push((2, 100, 0, Some(calc(100.0, Some(5), None))));
        w.push((2, 100, 0, Some(calc(0.0, None, None))));
        w.push((1, 100, 0, None));
        set_targets(&mut w);
        let got: Vec<(Option<f64>, f64)> = w[..6]
            .iter()
            .map(|h| (h.3.as_ref().unwrap().target, h.3.as_ref().unwrap().rest))
            .collect();
        assert_eq!(
            got,
            [
                (Some(1.0), 0.9),
                (Some(1.0), 1.1),
                (Some(1.0), 1.0),
                (Some(1.0), 1.2),
                (Some(1.0), 0.8),
                (Some(1.0), 10.0)
            ]
        );
        let k2 = w[6].3.as_ref().unwrap();
        assert_eq!((k2.target, k2.rest), (None, 1.0));
        let z = w[7].3.as_ref().unwrap();
        assert_eq!((z.target, z.rest), (None, 0.0));
        assert!(w[8].3.is_none());
    }

    #[test]
    fn t21_shared_defence_median() {
        let mut w: Vec<(u64, u64, u64, Option<HitCalc>)> = [100, 120, 110, 90, 100, 300]
            .into_iter()
            .enumerate()
            .map(|(n, a)| (10 + n as u64, a, 0, Some(calc(100.0, Some(1), None))))
            .collect();
        w.push((98, 200, 0, Some(calc(100.0, Some(1), None))));
        w.push((99, 200, 0, Some(calc(100.0, None, None))));
        set_targets(&mut w);
        let rests: Vec<f64> = w.iter().map(|h| h.3.as_ref().unwrap().rest).collect();
        assert_eq!(
            rests,
            [0.9091, 1.0909, 1.0, 0.8182, 0.9091, 2.7273, 1.8182, 2.0]
        );
        for h in &w[..7] {
            assert_eq!(h.3.as_ref().unwrap().target, Some(1.1));
        }
        assert_eq!(w[7].3.as_ref().unwrap().target, None);
    }

    #[test]
    fn t22_even_median() {
        let mut w: Vec<(u64, u64, u64, Option<HitCalc>)> = (100..106)
            .map(|a| (1, a, 0, Some(calc(100.0, None, None))))
            .collect();
        set_targets(&mut w);
        assert_eq!(w[0].3.as_ref().unwrap().target, Some(1.025));
    }

    #[test]
    fn t23_own() {
        let mut w: Vec<(u64, u64, u64, Option<HitCalc>)> = Vec::new();
        w.extend((0..5).map(|_| (1, 100, 0, Some(calc(100.0, None, None)))));
        w.extend((0..5).map(|_| (1, 200, 0, Some(calc(100.0, None, Some((7, 0, 2.0)))))));
        w.extend((0..2).map(|_| (1, 300, 0, Some(calc(100.0, None, Some((7, 1, 3.0)))))));
        set_targets(&mut w);
        let at = |n: usize| {
            let c = w[n].3.as_ref().unwrap();
            (c.target, c.rest)
        };
        assert_eq!(at(0), (Some(4.0), 0.25));
        assert_eq!(at(5), (Some(2.0), 1.0));
        assert_eq!(at(10), (Some(4.0), 0.75));
    }

    #[test]
    fn t24_notes() {
        assert_eq!(CalcNote::from_v1(0), None);
        assert_eq!(CalcNote::from_v1(1), Some(CalcNote::FactorSourceUnknown));
        assert_eq!(CalcNote::from_v1(6), Some(CalcNote::KillingHitCappedByHp));
        for n in [7, -1, 100] {
            assert_eq!(CalcNote::from_v1(n), Some(CalcNote::Unknown));
        }
        let mut r = v1::CalcRules::default();
        r.skill_note.extend([(1, 9), (2, 3), (3, 9)]);
        r.flag_note.extend([(4, 12), (5, 0), (6, -3)]);
        r.measured.insert(
            1,
            v1::MeasuredBonuses {
                cases: vec![
                    v1::MeasuredBonus {
                        note: 99,
                        ..Default::default()
                    },
                    v1::MeasuredBonus {
                        note: 8,
                        ..Default::default()
                    },
                ],
            },
        );
        assert_eq!(unknown_notes(&r), [-3, 8, 9, 12, 99]);
        let rules = Rules::from(&r);
        assert_eq!(
            rules.skill_notes,
            HashMap::from([
                (1, CalcNote::Unknown),
                (2, CalcNote::EnhanceFromBaseSkill),
                (3, CalcNote::Unknown)
            ])
        );
        assert_eq!(
            rules.flag_notes,
            [(4, CalcNote::Unknown), (6, CalcNote::Unknown)]
        );
        let cases = &rules.measured[&1];
        assert_eq!(cases.len(), 2);
        assert!(
            cases
                .iter()
                .all(|c| c.note == Some(CalcNote::Unknown) && c.factor == 0.0)
        );
    }
}
