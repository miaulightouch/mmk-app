//! Diff tests of `meter/src/calc.rs` against its frozen oracle (`calc.rs` next to this file, the code at the
//! baseline commit, never edited). Same input to both; outputs must be identical: `f64` by bits, `Vec` order,
//! `Option`-ness, and the JSON the UI gets. Specs: `spec/README.md`, `spec/meter-calc.md`.
//!
//! This file is compiled inside the crate (`#[cfg(test)] #[path] mod diff_calc;` in `src/lib.rs`), because
//! `work_out`, `HitIn`, `set_targets`, `round` ... are `pub(crate)`. That one line in `src/lib.rs` is the only
//! thing here that `meter/build.rs` hashes into `RULES_VERSION`: expected, and it changes nothing at run time.
//!
//! Inputs are made-up numbers only. Both sides are fed from one neutral description (`DataSpec`, `HitSpec`,
//! `CalcSpec`), so a difference is in the code under test, not in how a side was set up. `f64` fields of the
//! neutral types compare by bits (`F`), so the sign of zero and NaN are told apart.
//!
//! Proptest: default 256 cases; `PROPTEST_CASES` and `PROPTEST_RNG_SEED` control it as in `spec/README.md`.

#[allow(dead_code, unused_imports, clippy::all)]
#[path = "calc.rs"]
mod oracle_v0;

use mmk_proto::v1;
use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::sample::select;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

// ---------------------------------------------------------------------------------------------------------
// Neutral descriptions (shared by both sides).

/// An `f64` that compares by its bits.
#[derive(Clone, Copy, Default)]
struct F(f64);
impl PartialEq for F {
    fn eq(&self, o: &F) -> bool {
        self.0.to_bits() == o.0.to_bits()
    }
}
impl Debug for F {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}[{:016x}]", self.0, self.0.to_bits())
    }
}

const KIND_NAMES: [&str; 15] = [
    "Atk",
    "Dmg",
    "Taken",
    "Reduction",
    "Final",
    "SkillBonus",
    "Measured",
    "Crit",
    "MultiStrike",
    "Counter",
    "Rapid",
    "Break",
    "Execute",
    "Defence",
    "Other",
];
const NOTE_NAMES: [&str; 7] = [
    "FactorSourceUnknown",
    "CoefFromExplosion",
    "EnhanceFromBaseSkill",
    "SeasonModuleRateUnread",
    "BasicAttackStagesShareId",
    "KillingHitCappedByHp",
    "Unknown",
];

#[derive(Clone, Debug, PartialEq)]
struct ParamSpec {
    effect: v1::BuffEffect,
    value: F,
    largest_only: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct MeasuredSpec {
    factor: F,
    on_target: u32,
    without_flags: u64,
    note: Option<&'static str>,
    fresh: bool,
    ignores_defence: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct RulesSpec {
    crit: F,
    multi_hit: F,
    counter: F,
    rapid: F,
    on_broken: F,
    enhance_as: BTreeMap<u32, u32>,
    skill_bonus: BTreeMap<u32, (F, F)>,
    ignores_defence_on_kill: BTreeSet<u32>,
    skill_notes: BTreeMap<u32, &'static str>,
    flag_notes: Vec<(u32, &'static str)>,
    coef_by_flags: BTreeMap<u32, Vec<(u64, F)>>,
    measured: BTreeMap<u32, Vec<MeasuredSpec>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct DataSpec {
    buffs: BTreeMap<u32, Vec<ParamSpec>>,
    buff_skills: BTreeMap<u32, u32>,
    coefs: BTreeMap<u32, Vec<F>>,
    enhance: BTreeMap<u32, BTreeMap<u32, F>>,
    variance: F,
    defence: F,
    level_cap: u32,
    armor_scale: BTreeMap<u32, F>,
    rules: RulesSpec,
}

#[derive(Clone, Debug, Default)]
struct HitSpec {
    skill: u32,
    flags: u64,
    attack: Option<u64>,
    defence: Option<u64>,
    grades: BTreeMap<u32, u32>,
    slots: BTreeMap<u32, String>,
    on_self: Vec<(u32, u32)>,
    on_target: Vec<(u32, u32)>,
    fresh: Vec<u32>,
    actual: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct SourceSpec {
    key: u32,
    skill: Option<u32>,
    stacks: u32,
    value: F,
    on_target: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct StepSpec {
    kind: &'static str,
    factor: F,
    inferred: bool,
    sources: Vec<SourceSpec>,
}

#[derive(Clone, Debug, PartialEq)]
enum GapSpec {
    ManyCoefs,
    GradeNotInTable(u32),
    GradeUnknown,
    Note(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
struct CalcSpec {
    attack: F,
    coef: F,
    enhance: F,
    base: F,
    steps: Vec<StepSpec>,
    predicted: F,
    defence: Option<u64>,
    target: Option<F>,
    rest: F,
    variance: F,
    missing: Vec<GapSpec>,
    own: Option<(u32, usize, F)>,
}

type Hits = Vec<(u64, u64, u64, Option<CalcSpec>)>;

// ---------------------------------------------------------------------------------------------------------
// The two sides: the same code over `crate::calc` (new) and `oracle_v0` (old).

macro_rules! side {
    ($side:ident, $m:path) => {
        #[allow(dead_code)]
        mod $side {
            use super::*;
            use $m as m;

            const KINDS: [m::StepKind; 15] = [
                m::StepKind::Atk,
                m::StepKind::Dmg,
                m::StepKind::Taken,
                m::StepKind::Reduction,
                m::StepKind::Final,
                m::StepKind::SkillBonus,
                m::StepKind::Measured,
                m::StepKind::Crit,
                m::StepKind::MultiStrike,
                m::StepKind::Counter,
                m::StepKind::Rapid,
                m::StepKind::Break,
                m::StepKind::Execute,
                m::StepKind::Defence,
                m::StepKind::Other,
            ];
            const NOTES: [m::CalcNote; 7] = [
                m::CalcNote::FactorSourceUnknown,
                m::CalcNote::CoefFromExplosion,
                m::CalcNote::EnhanceFromBaseSkill,
                m::CalcNote::SeasonModuleRateUnread,
                m::CalcNote::BasicAttackStagesShareId,
                m::CalcNote::KillingHitCappedByHp,
                m::CalcNote::Unknown,
            ];
            fn kind_name(k: m::StepKind) -> &'static str {
                KIND_NAMES[KINDS.iter().position(|x| *x == k).unwrap()]
            }
            fn kind_of(n: &str) -> m::StepKind {
                KINDS[KIND_NAMES.iter().position(|x| *x == n).unwrap()]
            }
            fn note_name(n: m::CalcNote) -> &'static str {
                NOTE_NAMES[NOTES.iter().position(|x| *x == n).unwrap()]
            }
            fn note_of(n: &str) -> m::CalcNote {
                NOTES[NOTE_NAMES.iter().position(|x| *x == n).unwrap()]
            }

            pub fn data(s: &DataSpec) -> m::CalcData {
                let r = &s.rules;
                m::CalcData {
                    buffs: s
                        .buffs
                        .iter()
                        .map(|(k, v)| {
                            let ps = v.iter().map(|p| m::BuffParam {
                                effect: p.effect,
                                value: p.value.0,
                                largest_only: p.largest_only,
                            });
                            (*k, ps.collect())
                        })
                        .collect(),
                    buff_skills: s.buff_skills.iter().map(|(k, v)| (*k, *v)).collect(),
                    coefs: s
                        .coefs
                        .iter()
                        .map(|(k, v)| (*k, v.iter().map(|f| f.0).collect()))
                        .collect(),
                    enhance: s
                        .enhance
                        .iter()
                        .map(|(k, v)| (*k, v.iter().map(|(g, f)| (*g, f.0)).collect()))
                        .collect(),
                    variance: s.variance.0,
                    defence: s.defence.0,
                    level_cap: s.level_cap,
                    armor_scale: s.armor_scale.iter().map(|(k, v)| (*k, v.0)).collect(),
                    rules: m::Rules {
                        crit: r.crit.0,
                        multi_hit: r.multi_hit.0,
                        counter: r.counter.0,
                        rapid: r.rapid.0,
                        on_broken: r.on_broken.0,
                        enhance_as: r.enhance_as.iter().map(|(k, v)| (*k, *v)).collect(),
                        skill_bonus: r
                            .skill_bonus
                            .iter()
                            .map(|(k, v)| (*k, (v.0.0, v.1.0)))
                            .collect(),
                        ignores_defence_on_kill: r
                            .ignores_defence_on_kill
                            .iter()
                            .copied()
                            .collect(),
                        skill_notes: r
                            .skill_notes
                            .iter()
                            .map(|(k, v)| (*k, note_of(v)))
                            .collect(),
                        flag_notes: r.flag_notes.iter().map(|(k, v)| (*k, note_of(v))).collect(),
                        coef_by_flags: r
                            .coef_by_flags
                            .iter()
                            .map(|(k, v)| (*k, v.iter().map(|(f, c)| (*f, c.0)).collect()))
                            .collect(),
                        measured: r
                            .measured
                            .iter()
                            .map(|(k, v)| {
                                let cs = v.iter().map(|c| m::Measured {
                                    factor: c.factor.0,
                                    on_target: c.on_target,
                                    without_flags: c.without_flags,
                                    note: c.note.map(note_of),
                                    fresh: c.fresh,
                                    ignores_defence: c.ignores_defence,
                                });
                                (*k, cs.collect())
                            })
                            .collect(),
                    },
                }
            }

            fn spec_of_measured(c: &m::Measured) -> MeasuredSpec {
                MeasuredSpec {
                    factor: F(c.factor),
                    on_target: c.on_target,
                    without_flags: c.without_flags,
                    note: c.note.map(note_name),
                    fresh: c.fresh,
                    ignores_defence: c.ignores_defence,
                }
            }

            fn spec_of_rules(r: &m::Rules) -> RulesSpec {
                RulesSpec {
                    crit: F(r.crit),
                    multi_hit: F(r.multi_hit),
                    counter: F(r.counter),
                    rapid: F(r.rapid),
                    on_broken: F(r.on_broken),
                    enhance_as: r.enhance_as.iter().map(|(k, v)| (*k, *v)).collect(),
                    skill_bonus: r
                        .skill_bonus
                        .iter()
                        .map(|(k, v)| (*k, (F(v.0), F(v.1))))
                        .collect(),
                    ignores_defence_on_kill: r.ignores_defence_on_kill.iter().copied().collect(),
                    skill_notes: r
                        .skill_notes
                        .iter()
                        .map(|(k, v)| (*k, note_name(*v)))
                        .collect(),
                    flag_notes: r
                        .flag_notes
                        .iter()
                        .map(|(k, v)| (*k, note_name(*v)))
                        .collect(),
                    coef_by_flags: r
                        .coef_by_flags
                        .iter()
                        .map(|(k, v)| (*k, v.iter().map(|(f, c)| (*f, F(*c))).collect()))
                        .collect(),
                    measured: r
                        .measured
                        .iter()
                        .map(|(k, v)| (*k, v.iter().map(spec_of_measured).collect()))
                        .collect(),
                }
            }

            pub fn spec_of_data(d: &m::CalcData) -> DataSpec {
                DataSpec {
                    buffs: d
                        .buffs
                        .iter()
                        .map(|(k, v)| {
                            let ps = v.iter().map(|p| ParamSpec {
                                effect: p.effect,
                                value: F(p.value),
                                largest_only: p.largest_only,
                            });
                            (*k, ps.collect())
                        })
                        .collect(),
                    buff_skills: d.buff_skills.iter().map(|(k, v)| (*k, *v)).collect(),
                    coefs: d
                        .coefs
                        .iter()
                        .map(|(k, v)| (*k, v.iter().map(|f| F(*f)).collect()))
                        .collect(),
                    enhance: d
                        .enhance
                        .iter()
                        .map(|(k, v)| (*k, v.iter().map(|(g, f)| (*g, F(*f))).collect()))
                        .collect(),
                    variance: F(d.variance),
                    defence: F(d.defence),
                    level_cap: d.level_cap,
                    armor_scale: d.armor_scale.iter().map(|(k, v)| (*k, F(*v))).collect(),
                    rules: spec_of_rules(&d.rules),
                }
            }

            pub fn data_from_tables(t: &v1::CalcTables) -> m::CalcData {
                m::CalcData::from(t)
            }
            /// `From<&v1::CalcTables>`.
            pub fn from_tables(t: &v1::CalcTables) -> DataSpec {
                spec_of_data(&m::CalcData::from(t))
            }
            /// `From<&v1::CalcRules>`.
            pub fn from_rules(r: &v1::CalcRules) -> RulesSpec {
                spec_of_rules(&m::Rules::from(r))
            }

            pub fn spec_of(c: &m::HitCalc) -> CalcSpec {
                CalcSpec {
                    attack: F(c.attack),
                    coef: F(c.coef),
                    enhance: F(c.enhance),
                    base: F(c.base),
                    steps: c
                        .steps
                        .iter()
                        .map(|s| StepSpec {
                            kind: kind_name(s.kind),
                            factor: F(s.factor),
                            inferred: s.inferred,
                            sources: s
                                .sources
                                .iter()
                                .map(|x| SourceSpec {
                                    key: x.key,
                                    skill: x.skill,
                                    stacks: x.stacks,
                                    value: F(x.value),
                                    on_target: x.on_target,
                                })
                                .collect(),
                        })
                        .collect(),
                    predicted: F(c.predicted),
                    defence: c.defence,
                    target: c.target.map(F),
                    rest: F(c.rest),
                    variance: F(c.variance),
                    missing: c
                        .missing
                        .iter()
                        .map(|g| match g {
                            m::CalcGap::ManyCoefs => GapSpec::ManyCoefs,
                            m::CalcGap::GradeNotInTable { grade } => {
                                GapSpec::GradeNotInTable(*grade)
                            }
                            m::CalcGap::GradeUnknown => GapSpec::GradeUnknown,
                            m::CalcGap::Note { note } => GapSpec::Note(note_name(*note)),
                        })
                        .collect(),
                    own: c.own.map(|(s, i, f)| (s, i, F(f))),
                }
            }

            pub fn calc_from(c: &CalcSpec) -> m::HitCalc {
                m::HitCalc {
                    attack: c.attack.0,
                    coef: c.coef.0,
                    enhance: c.enhance.0,
                    base: c.base.0,
                    steps: c
                        .steps
                        .iter()
                        .map(|s| m::CalcStep {
                            kind: kind_of(s.kind),
                            factor: s.factor.0,
                            inferred: s.inferred,
                            sources: s
                                .sources
                                .iter()
                                .map(|x| m::CalcSource {
                                    key: x.key,
                                    skill: x.skill,
                                    stacks: x.stacks,
                                    value: x.value.0,
                                    on_target: x.on_target,
                                })
                                .collect(),
                        })
                        .collect(),
                    predicted: c.predicted.0,
                    defence: c.defence,
                    target: c.target.map(|f| f.0),
                    rest: c.rest.0,
                    variance: c.variance.0,
                    missing: c
                        .missing
                        .iter()
                        .map(|g| match g {
                            GapSpec::ManyCoefs => m::CalcGap::ManyCoefs,
                            GapSpec::GradeNotInTable(grade) => {
                                m::CalcGap::GradeNotInTable { grade: *grade }
                            }
                            GapSpec::GradeUnknown => m::CalcGap::GradeUnknown,
                            GapSpec::Note(n) => m::CalcGap::Note { note: note_of(n) },
                        })
                        .collect(),
                    own: c.own.map(|(s, i, f)| (s, i, f.0)),
                }
            }

            fn hit_in<R>(h: &HitSpec, f: impl FnOnce(&m::HitIn) -> R) -> R {
                f(&m::HitIn {
                    skill: h.skill,
                    flags: h.flags,
                    attack: h.attack,
                    defence: h.defence,
                    grades: &h.grades,
                    slots: &h.slots,
                    on_self: &h.on_self,
                    on_target: &h.on_target,
                    fresh: &h.fresh,
                })
            }

            /// The calculation as a neutral value, and as the JSON the UI gets.
            pub fn work_out(d: &m::CalcData, h: &HitSpec) -> (Option<CalcSpec>, String) {
                let c = hit_in(h, |i| m::work_out(d, i, h.actual));
                let json = serde_json::to_string(&c).unwrap();
                (c.as_ref().map(spec_of), json)
            }

            pub fn measured_case(d: &m::CalcData, h: &HitSpec) -> Option<(usize, MeasuredSpec)> {
                hit_in(h, |i| {
                    m::measured_case(d, i).map(|(n, c)| (n, spec_of_measured(c)))
                })
            }

            pub fn set_targets(input: &Hits) -> (Hits, String) {
                let mut v: Vec<(u64, u64, u64, Option<m::HitCalc>)> = input
                    .iter()
                    .map(|(k, a, f, c)| (*k, *a, *f, c.as_ref().map(calc_from)))
                    .collect();
                m::set_targets(&mut v);
                let json =
                    serde_json::to_string(&v.iter().map(|t| &t.3).collect::<Vec<_>>()).unwrap();
                let out = v
                    .iter()
                    .map(|(k, a, f, c)| (*k, *a, *f, c.as_ref().map(spec_of)))
                    .collect();
                (out, json)
            }

            pub fn tags(flags: u64) -> Vec<String> {
                m::tags(flags)
            }
            pub fn unknown_notes(r: &v1::CalcRules) -> Vec<i32> {
                m::unknown_notes(r)
            }
            pub fn from_v1(n: i32) -> Option<&'static str> {
                m::CalcNote::from_v1(n).map(note_name)
            }
            pub fn round(v: f64, places: i32) -> F {
                F(m::round(v, places))
            }
            pub fn sets_target(flags: u64) -> bool {
                m::sets_target(flags)
            }

            /// The module's constants and tables.
            pub fn consts() -> String {
                use m::flag::*;
                format!(
                    "{:?}",
                    (
                        [
                            CRITICAL,
                            ON_BROKEN,
                            BREAK,
                            SKILL_BREAK,
                            KILLED,
                            MULTI_HIT,
                            POWERFUL,
                            RAPID,
                            COUNTER,
                            DOUBLE,
                            DOT,
                            BREAK_EXTENDED
                        ],
                        ELEMENTS,
                        m::inferred::TARGET_MIN_HITS,
                        m::inferred::FRESH_WITHIN.to_bits(),
                    )
                )
            }

            /// Serde output of every public type, and how each reads back (also what it refuses).
            pub fn serde_probe() -> Vec<String> {
                let mut out = vec![];
                for k in KINDS {
                    out.push(serde_json::to_string(&k).unwrap());
                }
                for n in NOTES {
                    out.push(serde_json::to_string(&n).unwrap());
                }
                let gaps = [
                    m::CalcGap::ManyCoefs,
                    m::CalcGap::GradeNotInTable { grade: 7 },
                    m::CalcGap::GradeUnknown,
                    m::CalcGap::Note {
                        note: m::CalcNote::SeasonModuleRateUnread,
                    },
                ];
                out.push(serde_json::to_string(&gaps).unwrap());
                let src = m::CalcSource {
                    key: 3,
                    skill: Some(9),
                    stacks: 2,
                    value: 0.25,
                    on_target: true,
                };
                out.push(serde_json::to_string(&src).unwrap());
                let step = m::CalcStep {
                    kind: m::StepKind::MultiStrike,
                    factor: 1.5,
                    inferred: true,
                    sources: vec![src.clone()],
                };
                out.push(serde_json::to_string(&step).unwrap());
                let hit = calc_from(&CalcSpec {
                    attack: F(1000.0),
                    coef: F(2.0),
                    enhance: F(1.0),
                    base: F(2000.0),
                    steps: vec![],
                    predicted: F(2000.0),
                    defence: Some(5),
                    target: Some(F(1.25)),
                    rest: F(0.5),
                    variance: F(0.1),
                    missing: vec![GapSpec::GradeUnknown],
                    own: Some((1, 2, F(3.0))),
                });
                let json = serde_json::to_string(&hit).unwrap();
                out.push(json.clone());
                out.push(format!("{:?}", serde_json::from_str::<m::HitCalc>(&json)));
                out.push(format!("{:?}", serde_json::from_str::<m::HitCalc>("{}")));
                out.push(format!(
                    "{:?}",
                    serde_json::from_str::<m::HitCalc>(&json.replace("\"rest\":0.5,", ""))
                ));
                for s in [
                    r#""atk""#,
                    r#""skillBonus""#,
                    r#""other""#,
                    r#""Atk""#,
                    r#""bogus""#,
                    r#"1"#,
                ] {
                    out.push(format!("{:?}", serde_json::from_str::<m::StepKind>(s)));
                }
                for s in [
                    r#""unknown""#,
                    r#""killingHitCappedByHp""#,
                    r#""basicAttackStagesShareId""#,
                    r#""KillingHitCappedByHp""#,
                    r#""bogus""#,
                ] {
                    out.push(format!("{:?}", serde_json::from_str::<m::CalcNote>(s)));
                }
                for s in [
                    r#"{"kind":"manyCoefs"}"#,
                    r#"{"kind":"gradeNotInTable","grade":4}"#,
                    r#"{"kind":"gradeNotInTable"}"#,
                    r#"{"kind":"gradeUnknown"}"#,
                    r#"{"kind":"note","note":"coefFromExplosion"}"#,
                    r#"{"kind":"note","note":"zzz"}"#,
                    r#"{"kind":"note"}"#,
                    r#"{"kind":"other"}"#,
                    r#""manyCoefs""#,
                ] {
                    out.push(format!("{:?}", serde_json::from_str::<m::CalcGap>(s)));
                }
                for s in [
                    r#"{"key":1,"skill":null,"stacks":2,"value":0.5,"onTarget":false}"#,
                    r#"{"key":1,"stacks":2,"value":0.5,"onTarget":false}"#,
                    r#"{"key":1,"skill":4,"stacks":2,"value":0.5,"on_target":false}"#,
                ] {
                    out.push(format!("{:?}", serde_json::from_str::<m::CalcSource>(s)));
                }
                out.push(format!(
                    "{:?}",
                    serde_json::from_str::<m::CalcStep>(
                        r#"{"kind":"final","factor":1.1,"inferred":false,"sources":[]}"#
                    )
                ));
                out
            }
        }
    };
}
side!(new, crate::calc);
side!(old, crate::diff_calc::oracle_v0);

// ---------------------------------------------------------------------------------------------------------
// Comparison with a readable failure.

/// `Err` with the input and both outputs, and the first line that differs, when `old != new`.
fn diff<T: PartialEq + Debug>(
    what: &str,
    input: &dyn Debug,
    old: &T,
    new: &T,
) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    let (o, n) = (format!("{old:#?}"), format!("{new:#?}"));
    let first = o
        .lines()
        .zip(n.lines())
        .enumerate()
        .find(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| format!("line {i}\n  old: {}\n  new: {}", a.trim(), b.trim()))
        .unwrap_or_else(|| "one is a prefix of the other".into());
    Err(format!(
        "{what}: the new code differs from the oracle\n=== input\n{input:#?}\n=== old (oracle_v0)\n{o}\n=== new (calc)\n{n}\n=== first difference: {first}\n"
    ))
}

fn pass(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("{e}");
    }
}
fn prop(r: Result<(), String>) -> Result<(), TestCaseError> {
    r.map_err(TestCaseError::fail)
}

/// `work_out` and `measured_case` of every hit, new against old; the neutral data must also survive the
/// round trip into each side (a check of this file's own plumbing).
fn check_hits(d: &DataSpec, hits: &[HitSpec]) -> Result<(), String> {
    let (od, nd) = (old::data(d), new::data(d));
    diff("data round trip (old side)", d, d, &old::spec_of_data(&od))?;
    diff("data round trip (new side)", d, d, &new::spec_of_data(&nd))?;
    for h in hits {
        let ctx = (d, h);
        diff(
            "work_out",
            &ctx,
            &old::work_out(&od, h),
            &new::work_out(&nd, h),
        )?;
        diff(
            "measured_case",
            &ctx,
            &old::measured_case(&od, h),
            &new::measured_case(&nd, h),
        )?;
    }
    Ok(())
}

/// As `check_hits`, with the data each side's own `From<&v1::CalcTables>` made.
fn check_hits_tables(t: &v1::CalcTables, hits: &[HitSpec]) -> Result<(), String> {
    let (od, nd) = (old::data_from_tables(t), new::data_from_tables(t));
    diff(
        "CalcData::from",
        t,
        &old::spec_of_data(&od),
        &new::spec_of_data(&nd),
    )?;
    for h in hits {
        let ctx = (t, h);
        diff(
            "work_out (data from tables)",
            &ctx,
            &old::work_out(&od, h),
            &new::work_out(&nd, h),
        )?;
        diff(
            "measured_case (data from tables)",
            &ctx,
            &old::measured_case(&od, h),
            &new::measured_case(&nd, h),
        )?;
    }
    Ok(())
}

fn check_targets(input: &Hits) -> Result<(), String> {
    diff(
        "set_targets",
        input,
        &old::set_targets(input),
        &new::set_targets(input),
    )
}

// ---------------------------------------------------------------------------------------------------------
// Fixed inputs: the spec's test vectors (`spec/meter-calc.md`, 9) and what the old tests use.

use v1::BuffEffect as E;

fn p(effect: E, value: f64, largest_only: bool) -> ParamSpec {
    ParamSpec {
        effect,
        value: F(value),
        largest_only,
    }
}

/// F0 of the spec: skill 1 has coefficient 2.0, variance 0.1.
fn f0() -> DataSpec {
    DataSpec {
        coefs: [(1, vec![F(2.0)])].into(),
        variance: F(0.1),
        ..Default::default()
    }
}

/// FD of the spec: F0 with a defence scale.
fn fd() -> DataSpec {
    DataSpec {
        level_cap: 60,
        armor_scale: [(60, F(1000.0))].into(),
        defence: F(0.5),
        ..f0()
    }
}

fn hit0() -> HitSpec {
    HitSpec {
        skill: 1,
        attack: Some(1000),
        ..Default::default()
    }
}

fn with_buffs(mut d: DataSpec, b: &[(u32, Vec<ParamSpec>)]) -> DataSpec {
    d.buffs.extend(b.iter().cloned());
    d
}

fn flag(bit: u32) -> u64 {
    1 << bit
}
const CRITICAL: u64 = 1 << 0;
const ON_BROKEN: u64 = 1 << 1;
const SKILL_BREAK: u64 = 1 << 3;
const BREAK_EXTENDED: u64 = 1 << 4;
const KILLED: u64 = 1 << 5;
const MULTI_HIT: u64 = 1 << 7;
const POWERFUL: u64 = 1 << 9;
const RAPID: u64 = 1 << 10;
const COUNTER: u64 = 1 << 11;

/// The data of the old tests (`oracle_v0/calc.rs`, `data()`).
fn old_tests_data() -> DataSpec {
    let mut d = DataSpec {
        defence: F(0.5),
        variance: F(0.07),
        ..Default::default()
    };
    d.coefs.insert(7, vec![F(2.0)]);
    d.enhance.insert(7, [(20, F(1.5))].into());
    d.buffs.insert(100, vec![p(E::Damage, 0.04, false)]);
    d.buffs.insert(101, vec![p(E::Damage, 0.014, false)]);
    d.buffs.insert(102, vec![p(E::Taken, 0.1, false)]);
    d.buffs.insert(103, vec![p(E::Bonus, 0.15, true)]);
    d.buff_skills.insert(100, 55);
    d.rules = RulesSpec {
        crit: F(2.4),
        multi_hit: F(1.1),
        counter: F(1.05),
        rapid: F(1.2),
        on_broken: F(1.9),
        ..Default::default()
    };
    d
}

fn with_armor(mut d: DataSpec) -> DataSpec {
    d.level_cap = 100;
    d.armor_scale.insert(100, F(10000.0));
    d
}

/// (name, data, hit, a result is expected). Spec T1..T18, then the old tests'.
fn fixed_cases() -> Vec<(String, DataSpec, HitSpec, bool)> {
    let mut v: Vec<(String, DataSpec, HitSpec, bool)> = vec![];
    let mut add = |n: &str, d: &DataSpec, h: &HitSpec, some: bool| {
        v.push((n.to_string(), d.clone(), h.clone(), some));
    };
    let h = || HitSpec {
        actual: 2000,
        ..hit0()
    };
    // T1, T2
    add("T1", &f0(), &h(), true);
    add(
        "T2 no attack",
        &f0(),
        &HitSpec {
            attack: None,
            ..h()
        },
        false,
    );
    add("T2 no coefs", &f0(), &HitSpec { skill: 9, ..h() }, false);
    for c in [vec![F(0.0)], vec![], vec![F(-1.0)]] {
        let d = DataSpec {
            coefs: [(1, c)].into(),
            ..f0()
        };
        add("T2 coef", &d, &h(), false);
    }
    add(
        "T2 NaN coef",
        &DataSpec {
            coefs: [(1, vec![F(f64::NAN)])].into(),
            ..f0()
        },
        &h(),
        true,
    );
    // T3
    let d = DataSpec {
        coefs: [(1, vec![F(2.0), F(3.0)])].into(),
        ..f0()
    };
    add("T3", &d, &h(), true);
    // T4, T5
    let mut d4 = with_buffs(f0(), &[(10, vec![p(E::Attack, 0.25, false)])]);
    d4.buff_skills.insert(10, 77);
    let h4 = HitSpec {
        on_self: vec![(10, 2)],
        actual: 3000,
        ..hit0()
    };
    add("T4", &d4, &h4, true);
    let d5 = with_buffs(d4.clone(), &[(11, vec![p(E::AttackFlat, 300.0, false)])]);
    add(
        "T5",
        &d5,
        &HitSpec {
            on_self: vec![(10, 2), (11, 1)],
            ..h4.clone()
        },
        true,
    );
    add(
        "T5 attack 0",
        &d5,
        &HitSpec {
            on_self: vec![(10, 2), (11, 1)],
            attack: Some(0),
            ..h4.clone()
        },
        true,
    );
    // T6
    let d6 = with_buffs(
        f0(),
        &[
            (20, vec![p(E::Damage, 0.1, true)]),
            (21, vec![p(E::Damage, 0.3, true)]),
            (22, vec![p(E::Damage, 0.2, false)]),
        ],
    );
    add(
        "T6",
        &d6,
        &HitSpec {
            on_self: vec![(20, 1), (21, 1), (22, 1)],
            actual: 3000,
            ..hit0()
        },
        true,
    );
    // T7
    let d7 = with_buffs(f0(), &[(30, vec![p(E::Reduction, 0.2, true)])]);
    add(
        "T7",
        &d7,
        &HitSpec {
            on_target: vec![(30, 1)],
            ..h()
        },
        true,
    );
    // T8
    let d8 = with_buffs(
        f0(),
        &[
            (31, vec![p(E::Reduction, 0.2, false)]),
            (32, vec![p(E::Reduction, 1.5, false)]),
            (33, vec![p(E::Taken, 0.1, false)]),
        ],
    );
    add(
        "T8a",
        &d8,
        &HitSpec {
            on_target: vec![(31, 1)],
            actual: 1600,
            ..hit0()
        },
        true,
    );
    add(
        "T8b",
        &d8,
        &HitSpec {
            on_target: vec![(32, 1)],
            actual: 0,
            ..hit0()
        },
        true,
    );
    add(
        "T8c",
        &d8,
        &HitSpec {
            on_target: vec![(33, 2), (31, 1)],
            ..h()
        },
        true,
    );
    // T9
    let d9 = with_buffs(
        f0(),
        &[
            (40, vec![p(E::Final, 0.1, false)]),
            (41, vec![p(E::Final, 0.2, true), p(E::Bonus, 0.05, false)]),
        ],
    );
    add(
        "T9",
        &d9,
        &HitSpec {
            on_self: vec![(40, 1), (41, 1)],
            actual: 3000,
            ..hit0()
        },
        true,
    );
    // T10, T11
    let h10 = HitSpec {
        defence: Some(1000),
        actual: 1000,
        ..hit0()
    };
    add("T10", &fd(), &h10, true);
    add(
        "T10 no defence",
        &fd(),
        &HitSpec {
            defence: None,
            ..h10.clone()
        },
        true,
    );
    let d11 = with_buffs(fd(), &[(50, vec![p(E::Defence, -0.5, false)])]);
    add(
        "T11",
        &d11,
        &HitSpec {
            on_target: vec![(50, 1)],
            ..h10.clone()
        },
        true,
    );
    // T12
    let mut d12 = fd();
    d12.rules.ignores_defence_on_kill.insert(1);
    let h12 = HitSpec {
        flags: KILLED,
        defence: Some(1000),
        ..h()
    };
    add("T12a", &d12, &h12, true);
    add(
        "T12b",
        &d12,
        &HitSpec {
            defence: None,
            ..h12.clone()
        },
        true,
    );
    // The execute step at other standard defences (1 / d: inf, huge, rounding at 6 places), and with a defence
    // that is not worked out (no scale) or is, under a measured case that ignores it.
    for std in [0.0, -0.5, f64::NAN, 1e-300, 1e-7, 0.999999, 2.0, 0.3, 1.0] {
        let d = DataSpec {
            defence: F(std),
            ..d12.clone()
        };
        add(
            "execute standard defence",
            &d,
            &HitSpec {
                defence: None,
                ..h12.clone()
            },
            true,
        );
        add("execute standard defence (known)", &d, &h12, true);
        let no_scale = DataSpec {
            armor_scale: BTreeMap::new(),
            ..d.clone()
        };
        add("execute no scale", &no_scale, &h12, true);
    }
    // A defence scale of zero, negative or NaN: the curve is not worked out.
    for scale in [0.0, -5.0, f64::NAN, f64::INFINITY, 5e-324] {
        let d = DataSpec {
            armor_scale: [(60, F(scale))].into(),
            ..fd()
        };
        for def in [0, 1000] {
            let h = HitSpec {
                defence: Some(def),
                ..h()
            };
            add("armor scale", &d, &h, true);
        }
    }
    // T13
    let mut d13 = f0();
    d13.enhance.insert(1, [(1, F(1.1)), (2, F(1.2))].into());
    let h13 = h();
    let g = |g: &[(u32, u32)]| g.iter().copied().collect::<BTreeMap<u32, u32>>();
    let sl = |s: &[u32]| {
        s.iter()
            .map(|k| (*k, "a".to_string()))
            .collect::<BTreeMap<u32, String>>()
    };
    add(
        "T13 g2",
        &d13,
        &HitSpec {
            grades: g(&[(1, 2)]),
            ..h13.clone()
        },
        true,
    );
    add(
        "T13 g0",
        &d13,
        &HitSpec {
            grades: g(&[(1, 0)]),
            ..h13.clone()
        },
        true,
    );
    add(
        "T13 g3",
        &d13,
        &HitSpec {
            grades: g(&[(1, 3)]),
            ..h13.clone()
        },
        true,
    );
    add("T13 none", &d13, &h13, true);
    add(
        "T13 button",
        &d13,
        &HitSpec {
            slots: sl(&[1, 2]),
            grades: g(&[(2, 2)]),
            ..h13.clone()
        },
        true,
    );
    add(
        "T13 two",
        &d13,
        &HitSpec {
            slots: sl(&[1, 2, 3]),
            grades: g(&[(2, 2), (3, 1)]),
            ..h13.clone()
        },
        true,
    );
    add(
        "T13 same",
        &d13,
        &HitSpec {
            slots: sl(&[1, 2, 3]),
            grades: g(&[(2, 2), (3, 2)]),
            ..h13.clone()
        },
        true,
    );
    add(
        "T13 other button",
        &d13,
        &HitSpec {
            slots: [(1, "a".to_string()), (2, "b".to_string())].into(),
            grades: g(&[(2, 2)]),
            ..h13.clone()
        },
        true,
    );
    let mut d13b = d13.clone();
    d13b.coefs.insert(5, vec![F(2.0)]);
    d13b.rules.enhance_as.insert(5, 1);
    add(
        "T13 enhance_as",
        &d13b,
        &HitSpec {
            skill: 5,
            grades: g(&[(1, 1)]),
            ..h13.clone()
        },
        true,
    );
    // T14
    let mut d14 = f0();
    d14.rules.crit = F(1.2345678);
    d14.rules.multi_hit = F(1.3);
    d14.rules.counter = F(1.1);
    d14.rules.on_broken = F(1.5);
    let h14 = HitSpec {
        flags: CRITICAL | MULTI_HIT | COUNTER | RAPID | ON_BROKEN,
        actual: 5000,
        ..hit0()
    };
    add("T14", &d14, &h14, true);
    // T15
    let mut d15 = f0();
    d15.rules.skill_bonus.insert(1, (F(1.5), F(2.0)));
    add(
        "T15a",
        &d15,
        &HitSpec {
            actual: 3000,
            ..hit0()
        },
        true,
    );
    add(
        "T15b",
        &d15,
        &HitSpec {
            flags: BREAK_EXTENDED,
            actual: 6000,
            ..hit0()
        },
        true,
    );
    d15.rules.skill_bonus.insert(1, (F(0.0), F(2.0)));
    add(
        "T15c",
        &d15,
        &HitSpec {
            flags: BREAK_EXTENDED,
            actual: 6000,
            ..hit0()
        },
        true,
    );
    // T16
    let mut d16 = f0();
    d16.rules
        .coef_by_flags
        .insert(1, vec![(CRITICAL | POWERFUL, F(4.0)), (CRITICAL, F(3.0))]);
    for fl in [CRITICAL | POWERFUL, CRITICAL, 0] {
        add(
            "T16",
            &d16,
            &HitSpec {
                flags: fl,
                actual: 0,
                ..hit0()
            },
            true,
        );
    }
    // by-flags coefficient needs no table entry; a zero mask matches always; <= 0 gives none
    let mut d16b = DataSpec {
        variance: F(0.1),
        ..Default::default()
    };
    d16b.rules.coef_by_flags.insert(1, vec![(0, F(2.5))]);
    add("T16 no table", &d16b, &h(), true);
    d16b.rules.coef_by_flags.insert(1, vec![(0, F(0.0))]);
    add("T16 zero", &d16b, &h(), false);
    // T17
    let mut d17 = f0();
    d17.rules.skill_notes.insert(1, "CoefFromExplosion");
    d17.rules.flag_notes = vec![
        (1, "SeasonModuleRateUnread"),
        (5, "KillingHitCappedByHp"),
        (70, "Unknown"),
    ];
    let h17 = HitSpec {
        flags: KILLED | ON_BROKEN,
        ..h()
    };
    let mut d17a = d17.clone();
    d17a.rules.ignores_defence_on_kill.insert(1);
    add("T17a", &d17a, &h17, true);
    add("T17b", &d17, &h17, true);
    // T18
    let mut d18 = fd();
    let case = |factor, on_target, without_flags, fresh, ignores_defence, note| MeasuredSpec {
        factor: F(factor),
        on_target,
        without_flags,
        note,
        fresh,
        ignores_defence,
    };
    d18.rules.measured.insert(
        1,
        vec![
            case(1.5, 50, CRITICAL, false, false, None),
            case(2.0, 51, 0, true, true, Some("FactorSourceUnknown")),
            case(1.25, 0, 0, false, false, None),
        ],
    );
    let h18 = HitSpec {
        defence: Some(1000),
        actual: 1500,
        ..hit0()
    };
    add(
        "T18a",
        &d18,
        &HitSpec {
            on_target: vec![(50, 1)],
            ..h18.clone()
        },
        true,
    );
    add(
        "T18b",
        &d18,
        &HitSpec {
            on_target: vec![(50, 1)],
            flags: CRITICAL,
            ..h18.clone()
        },
        true,
    );
    add(
        "T18c",
        &d18,
        &HitSpec {
            on_target: vec![(51, 1)],
            ..h18.clone()
        },
        true,
    );
    let h18d = HitSpec {
        on_target: vec![(51, 1)],
        fresh: vec![51],
        ..h18.clone()
    };
    add("T18d", &d18, &h18d, true);
    add(
        "T18e",
        &d18,
        &HitSpec {
            defence: None,
            ..h18d.clone()
        },
        true,
    );
    add(
        "T18d killed",
        &d18,
        &HitSpec {
            flags: KILLED,
            ..h18d.clone()
        },
        true,
    );
    // the old tests
    let od = old_tests_data();
    add(
        "old receipt",
        &od,
        &HitSpec {
            skill: 7,
            flags: CRITICAL,
            attack: Some(1000),
            grades: [(9, 20)].into(),
            slots: [(7, "4".to_string()), (9, "4".to_string())].into(),
            on_self: vec![(100, 5), (101, 10), (103, 1)],
            on_target: vec![(102, 1)],
            actual: 20_000,
            ..Default::default()
        },
        true,
    );
    let mut dk = od.clone();
    dk.coefs.insert(21, vec![F(0.75)]);
    dk.coefs.insert(8, vec![F(1.0)]);
    dk.rules.ignores_defence_on_kill.insert(21);
    dk.rules.skill_notes.insert(21, "FactorSourceUnknown");
    dk.rules.flag_notes = vec![(5, "KillingHitCappedByHp")];
    let hk = |skill, flags| HitSpec {
        skill,
        flags,
        attack: Some(1000),
        actual: 9000,
        ..Default::default()
    };
    add("old killer plain", &dk, &hk(21, 0), true);
    add("old killer kill", &dk, &hk(21, KILLED), true);
    add("old other kill", &dk, &hk(8, KILLED), true);
    let (a, n) = (RAPID, COUNTER);
    dk.rules
        .coef_by_flags
        .insert(21, vec![(a | n, F(0.5)), (a, F(0.6))]);
    for fl in [a | n | CRITICAL, a, n] {
        add("old coef by flags", &dk, &hk(21, fl), true);
    }
    let dka = with_armor(dk.clone());
    for fl in [KILLED, 0] {
        add(
            "old armor kill",
            &dka,
            &HitSpec {
                defence: Some(10000),
                ..hk(21, fl)
            },
            true,
        );
    }
    let mut dn = od.clone();
    dn.rules = RulesSpec::default();
    add(
        "old no rules",
        &dn,
        &HitSpec {
            skill: 7,
            flags: CRITICAL | RAPID | KILLED,
            attack: Some(1000),
            actual: 1,
            ..Default::default()
        },
        true,
    );
    let mut dr = with_armor(od.clone());
    dr.buffs.insert(200, vec![p(E::Reduction, 0.1, false)]);
    dr.buffs.insert(201, vec![p(E::Reduction, 0.15, false)]);
    dr.buffs.insert(202, vec![p(E::Defence, -0.25, false)]);
    let hr = HitSpec {
        skill: 7,
        flags: RAPID,
        attack: Some(1000),
        defence: Some(20000),
        on_target: vec![(200, 2), (201, 1), (202, 2)],
        actual: 1,
        ..Default::default()
    };
    add("old reductions", &dr, &hr, true);
    add(
        "old reductions past all",
        &dr,
        &HitSpec {
            on_target: vec![(201, 9)],
            flags: 0,
            ..hr.clone()
        },
        true,
    );
    let mut de = od.clone();
    de.coefs.insert(30, vec![F(1.0)]);
    de.enhance.insert(31, [(20, F(1.5))].into());
    de.rules.enhance_as.insert(30, 31);
    add(
        "old enhance_as",
        &de,
        &HitSpec {
            skill: 30,
            attack: Some(1000),
            grades: [(31, 20)].into(),
            actual: 1,
            ..Default::default()
        },
        true,
    );
    let mut db = od.clone();
    db.coefs.insert(40, vec![F(6.0)]);
    add(
        "old bonus 0",
        &db,
        &HitSpec {
            skill: 40,
            attack: Some(1000),
            actual: 1,
            ..Default::default()
        },
        true,
    );
    db.rules.skill_bonus.insert(40, (F(1.8), F(0.85)));
    for fl in [0, BREAK_EXTENDED] {
        add(
            "old bonus",
            &db,
            &HitSpec {
                skill: 40,
                flags: fl,
                attack: Some(1000),
                actual: 1,
                ..Default::default()
            },
            true,
        );
    }
    let hg = HitSpec {
        skill: 7,
        attack: Some(1000),
        grades: [(9, 20)].into(),
        slots: [(7, "4".to_string()), (9, "4".to_string())].into(),
        actual: 1,
        ..Default::default()
    };
    add("old grade by button", &od, &hg, true);
    add(
        "old grade unknown",
        &od,
        &HitSpec {
            grades: BTreeMap::new(),
            ..hg.clone()
        },
        true,
    );
    add(
        "old grade 5",
        &od,
        &HitSpec {
            grades: [(9, 5)].into(),
            ..hg.clone()
        },
        true,
    );
    let mut dtwo = od.clone();
    dtwo.coefs.insert(7, vec![F(2.0), F(3.0)]);
    add("old two coefs", &dtwo, &hg, true);
    let mut dm = od.clone();
    dm.rules.measured.insert(
        7,
        vec![
            MeasuredSpec {
                factor: F(2.5),
                on_target: 300,
                without_flags: MULTI_HIT,
                note: Some("CoefFromExplosion"),
                fresh: false,
                ignores_defence: false,
            },
            MeasuredSpec {
                factor: F(1.2),
                on_target: 0,
                without_flags: 0,
                note: Some("FactorSourceUnknown"),
                fresh: false,
                ignores_defence: false,
            },
        ],
    );
    let hm = |flags, on_target: Vec<(u32, u32)>| HitSpec {
        skill: 7,
        flags,
        attack: Some(1000),
        defence: Some(1),
        on_target,
        actual: 1,
        ..Default::default()
    };
    add("old measured", &dm, &hm(0, vec![(300, 1)]), true);
    add(
        "old measured flag",
        &dm,
        &hm(MULTI_HIT, vec![(300, 1)]),
        true,
    );
    add("old measured none", &od, &hm(0, vec![(300, 1)]), true);
    let mut dmf = with_armor(od.clone());
    dmf.rules.measured.insert(
        7,
        vec![MeasuredSpec {
            factor: F(1.2),
            on_target: 300,
            without_flags: 0,
            note: None,
            fresh: true,
            ignores_defence: true,
        }],
    );
    add("old fresh", &dmf, &hm(0, vec![(300, 1)]), true);
    add(
        "old fresh on",
        &dmf,
        &HitSpec {
            fresh: vec![300],
            ..hm(0, vec![(300, 1)])
        },
        true,
    );
    v
}

#[test]
fn fixed_work_out() {
    for (name, d, h, some) in fixed_cases() {
        let (o, n) = (old::data(&d), new::data(&d));
        let (os, ns) = (old::work_out(&o, &h), new::work_out(&n, &h));
        assert_eq!(
            os.0.is_some(),
            some,
            "fixture {name} no longer gives what it was made for"
        );
        pass(diff(
            &format!("work_out fixture {name}"),
            &(&d, &h),
            &os,
            &ns,
        ));
        pass(check_hits(&d, std::slice::from_ref(&h)));
    }
}

/// Every flag bit, alone and in pairs, through the fixed data that has a rule for flags.
#[test]
fn fixed_flag_sweep() {
    let mut d = old_tests_data();
    d.coefs.insert(1, vec![F(2.0)]);
    d.rules.skill_bonus.insert(1, (F(1.5), F(2.0)));
    d.rules.ignores_defence_on_kill.insert(1);
    d.rules.flag_notes = (0..24).map(|b| (b, NOTE_NAMES[(b % 7) as usize])).collect();
    d.rules.flag_notes.push((63, "Unknown"));
    d.rules.flag_notes.push((64, "Unknown"));
    d.rules
        .coef_by_flags
        .insert(1, vec![(POWERFUL | CRITICAL, F(4.0)), (RAPID, F(1.5))]);
    d.rules.measured.insert(
        1,
        vec![MeasuredSpec {
            factor: F(1.3),
            on_target: 0,
            without_flags: CRITICAL | KILLED,
            note: Some("Unknown"),
            fresh: false,
            ignores_defence: true,
        }],
    );
    let d = with_armor(d);
    let mut hits = vec![];
    let mut push = |flags: u64| {
        for defence in [None, Some(5000)] {
            hits.push(HitSpec {
                skill: 1,
                flags,
                attack: Some(1000),
                defence,
                actual: 5000,
                ..Default::default()
            });
        }
    };
    push(0);
    push(u64::MAX);
    for a in 0..64 {
        push(1 << a);
        for b in (a + 1)..24 {
            push((1 << a) | (1 << b));
        }
    }
    pass(check_hits(&d, &hits));
}

#[test]
fn fixed_tags() {
    let mut all = vec![
        0,
        u64::MAX,
        CRITICAL | SKILL_BREAK | KILLED | flag(19) | flag(15) | flag(6) | flag(12) | flag(13),
    ];
    for a in 0..64 {
        all.push(1 << a);
        all.push(!(1u64 << a));
        for b in 0..64 {
            all.push((1 << a) | (1 << b));
        }
    }
    for f in all {
        pass(diff("tags", &f, &old::tags(f), &new::tags(f)));
        pass(diff(
            "sets_target",
            &f,
            &old::sets_target(f),
            &new::sets_target(f),
        ));
    }
    assert_eq!(new::tags(0), Vec::<String>::new());
}

#[test]
fn fixed_round() {
    let vs = [
        0.125,
        -0.125,
        2.5e-7,
        -1e-9,
        1e308,
        f64::NAN,
        2.5,
        1234.5,
        1250.0,
        0.0,
        -0.0,
        1.5,
        -2.5,
        0.005,
        0.015,
        0.045,
        1.005,
        2.675,
        f64::INFINITY,
        f64::NEG_INFINITY,
        5e-324,
        1e-300,
        4503599627370495.5,
        0.5e-6,
        1.4999995e-6,
    ];
    for v in vs {
        for places in [-3, -2, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 20, 400, -400] {
            pass(diff(
                "round",
                &(v, places),
                &old::round(v, places),
                &new::round(v, places),
            ));
        }
    }
}

#[test]
fn fixed_notes() {
    let mut ns: Vec<i32> = (-10..=20).collect();
    ns.extend([99, 100, i32::MIN, i32::MAX, 255, 256]);
    for n in ns {
        pass(diff("from_v1", &n, &old::from_v1(n), &new::from_v1(n)));
    }
    // T24
    let note = |n: i32| n;
    let r = v1::CalcRules {
        skill_note: [(1, note(9)), (2, 3), (3, 9)].into(),
        flag_note: [(4, 12), (5, 0), (6, -3)].into(),
        measured: [(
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
        )]
        .into(),
        ..Default::default()
    };
    pass(diff(
        "unknown_notes",
        &r,
        &old::unknown_notes(&r),
        &new::unknown_notes(&r),
    ));
    assert_eq!(new::unknown_notes(&r), [-3, 8, 9, 12, 99]);
    pass(diff(
        "Rules::from",
        &r,
        &old::from_rules(&r),
        &new::from_rules(&r),
    ));
}

#[test]
fn fixed_consts_and_serde() {
    assert_eq!(old::consts(), new::consts());
    pass(diff(
        "serde",
        &"probe",
        &old::serde_probe(),
        &new::serde_probe(),
    ));
}

/// `CalcData::from` of a hand-made contract table (every field, including an effect and notes this build does
/// not know, an empty list, and no rules).
#[test]
fn fixed_from_tables() {
    let fit = |value: f64| {
        Some(v1::Fitted {
            value,
            jobs: vec![3, 4],
            hits: Some(9),
        })
    };
    let rules = v1::CalcRules {
        crit: fit(1.2),
        multi_hit: fit(f64::NAN),
        counter: Some(v1::Fitted::default()),
        rapid: None,
        on_broken: fit(-0.0),
        enhance_as: [(5, 1), (6, 6)].into(),
        skill_bonus: [(
            1,
            v1::SkillBonus {
                factor: 1.5,
                extended: 2.0,
            },
        )]
        .into(),
        ignores_defence_on_kill: vec![3, 1, 3],
        coef_by_flags: [
            (
                1,
                v1::FlagCoefs {
                    cases: vec![
                        v1::FlagCoef {
                            flags: 5,
                            coef: 2.0,
                        },
                        v1::FlagCoef {
                            flags: 0,
                            coef: 1.0,
                        },
                    ],
                },
            ),
            (2, v1::FlagCoefs { cases: vec![] }),
        ]
        .into(),
        measured: [(
            1,
            v1::MeasuredBonuses {
                cases: vec![
                    v1::MeasuredBonus {
                        fitted: fit(1.5),
                        note: 2,
                        on_target: 7,
                        without_flags: 3,
                        fresh: true,
                        ignores_defence: true,
                    },
                    v1::MeasuredBonus {
                        fitted: None,
                        note: -4,
                        ..Default::default()
                    },
                ],
            },
        )]
        .into(),
        skill_note: [(1, 4), (2, 0), (3, 55)].into(),
        flag_note: [(70, 1), (5, 6), (0, 3), (9, 0), (2, -1)].into(),
    };
    let t = v1::CalcTables {
        buffs: [
            (
                10,
                v1::BuffParams {
                    params: vec![
                        v1::BuffParam {
                            value: 0.5,
                            effect: 1,
                            largest_only: true,
                        },
                        v1::BuffParam {
                            value: 0.25,
                            effect: 99,
                            largest_only: false,
                        },
                        v1::BuffParam {
                            value: 0.25,
                            effect: -1,
                            largest_only: false,
                        },
                    ],
                },
            ),
            (11, v1::BuffParams { params: vec![] }),
        ]
        .into(),
        buff_skills: [(10, 3)].into(),
        coefs: [
            (
                1,
                v1::Numbers {
                    values: vec![2.0, 1.0],
                },
            ),
            (2, v1::Numbers { values: vec![] }),
        ]
        .into(),
        enhance: [
            (
                1,
                v1::GradeTable {
                    by_grade: [(1, 1.1), (3, 1.3)].into(),
                },
            ),
            (2, v1::GradeTable::default()),
        ]
        .into(),
        variance: 0.07,
        defence: 0.5,
        extend_break: 9.0,
        level_cap: 60,
        armor_scale: [(60, 1000.0), (70, 2000.0)].into(),
        rules: Some(rules),
    };
    pass(diff(
        "CalcData::from",
        &t,
        &old::from_tables(&t),
        &new::from_tables(&t),
    ));
    let bare = v1::CalcTables {
        rules: None,
        ..t.clone()
    };
    pass(diff(
        "CalcData::from (no rules)",
        &bare,
        &old::from_tables(&bare),
        &new::from_tables(&bare),
    ));
    let empty = v1::CalcTables::default();
    pass(diff(
        "CalcData::from (empty)",
        &empty,
        &old::from_tables(&empty),
        &new::from_tables(&empty),
    ));
}

fn hit_calc(predicted: f64, defence: Option<u64>, own: Option<(u32, usize, f64)>) -> CalcSpec {
    CalcSpec {
        attack: F(1.0),
        coef: F(1.0),
        enhance: F(1.0),
        base: F(predicted),
        steps: vec![],
        predicted: F(predicted),
        defence,
        target: None,
        rest: F(0.0),
        variance: F(0.05),
        missing: vec![],
        own: own.map(|(s, c, f)| (s, c, F(f))),
    }
}

/// Spec T20..T23 and the old tests' `set_targets` inputs.
fn fixed_targets() -> Vec<(String, Hits)> {
    let c = |p: f64| Some(hit_calc(p, None, None));
    let cd = |p: f64| Some(hit_calc(p, Some(1), None));
    let mut v = vec![];
    // T20
    let mut t20: Hits = [90, 110, 100, 120, 80]
        .iter()
        .map(|a| (1, *a, 0, c(100.0)))
        .collect();
    t20.push((1, 1000, KILLED, c(100.0)));
    t20.push((2, 100, 0, Some(hit_calc(100.0, Some(5), None))));
    t20.push((2, 100, 0, c(0.0)));
    t20.push((1, 100, 0, None));
    v.push(("T20".to_string(), t20));
    // T21
    let mut t21: Hits = [100, 120, 110, 90, 100, 300]
        .iter()
        .enumerate()
        .map(|(i, a)| (10 + i as u64, *a, 0, cd(100.0)))
        .collect();
    t21.push((98, 200, 0, cd(100.0)));
    t21.push((99, 200, 0, c(100.0)));
    v.push(("T21".to_string(), t21));
    // T22
    v.push((
        "T22".to_string(),
        (100..106).map(|a| (1, a, 0, c(100.0))).collect(),
    ));
    // T23
    let mut t23: Hits = (0..5).map(|_| (1, 100, 0, c(100.0))).collect();
    t23.extend((0..5).map(|_| (1, 200, 0, Some(hit_calc(100.0, None, Some((7, 0, 2.0)))))));
    t23.extend((0..2).map(|_| (1, 300, 0, Some(hit_calc(100.0, None, Some((7, 1, 3.0)))))));
    v.push(("T23".to_string(), t23));
    // old: median
    let mut a: Hits = (1..=5).map(|i| (1, 100 * i, 0, c(200.0))).collect();
    a.push((1, 1000, KILLED, c(200.0)));
    a.push((2, 50, 0, c(100.0)));
    v.push(("old median".into(), a));
    let mut b: Hits = (1..=4).map(|i| (2, 100 * i, 0, cd(100.0))).collect();
    b.push((3, 500, 0, cd(100.0)));
    b.push((1, 50, 0, c(100.0)));
    v.push(("old shared".into(), b));
    v.push((
        "old per kind".into(),
        (0..5)
            .map(|_| (1, 90, 0, cd(100.0)))
            .chain((0..5).map(|_| (2, 100, 0, cd(100.0))))
            .collect(),
    ));
    // old: own factors
    let calc = |p: f64, own| Some(hit_calc(p, Some(1), own));
    let mut o1: Hits = (0..5).map(|_| (1, 90, 0, calc(100.0, None))).collect();
    o1.extend((0..5).map(|_| (1, 120, 0, calc(120.0, Some((7, 1, 1.2))))));
    v.push(("old own".into(), o1));
    let mut o2: Hits = (0..5).map(|_| (2, 90, 0, calc(100.0, None))).collect();
    o2.push((2, 120, 0, calc(100.0, Some((7, 1, 1.2)))));
    o2.extend((0..5).map(|_| (3, 110, 0, calc(100.0, Some((7, 1, 1.2))))));
    v.push(("old own few".into(), o2));
    v.push(("empty".into(), vec![]));
    // own over several kinds without defence, with and without
    let mut o3: Hits = vec![];
    for kind in 1..=3 {
        for i in 0..6 {
            let own = (i % 2 == 0).then_some((4, (kind % 2) as usize, 1.0 + i as f64 / 10.0));
            o3.push((
                kind,
                90 + 7 * i,
                if i == 5 { KILLED } else { 0 },
                Some(hit_calc(100.0, (kind != 2).then_some(3), own)),
            ));
        }
    }
    v.push(("own mix".into(), o3));
    v
}

#[test]
fn fixed_set_targets() {
    for (name, hits) in fixed_targets() {
        pass(diff(
            &format!("set_targets fixture {name}"),
            &hits,
            &old::set_targets(&hits),
            &new::set_targets(&hits),
        ));
    }
    // the spec's numbers, as a check that the fixtures reach what they were made for
    let (t20, _) = new::set_targets(&fixed_targets()[0].1);
    assert_eq!(t20[0].3.as_ref().unwrap().target, Some(F(1.0)));
    assert_eq!(t20[8].3, None);
}

// ---------------------------------------------------------------------------------------------------------
// Generators.

fn grid(scale: f64, lo: i64, hi: i64) -> BoxedStrategy<f64> {
    (lo..hi).prop_map(move |i| i as f64 / scale).boxed()
}

const EDGE: [f64; 24] = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    1e-9,
    -1e-9,
    2.5e-7,
    5e-7,
    1e300,
    1e308,
    -1e308,
    f64::MIN_POSITIVE,
    5e-324,
    0.125,
    2.5,
    1234.5,
    0.005,
    0.0049999999,
    9.007199254740993e15,
    1e15,
];
fn edge() -> BoxedStrategy<f64> {
    select(EDGE.to_vec()).boxed()
}
fn fv(s: BoxedStrategy<f64>) -> BoxedStrategy<F> {
    s.prop_map(F).boxed()
}

/// A status effect's value per stack: many digits (the 6-place rounding bites), signs, flat attack sizes.
fn buff_value() -> BoxedStrategy<f64> {
    prop_oneof![
        6 => select(vec![0.01, 0.02, 0.04, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.5, 1.0]),
        3 => grid(1e7, -5_000_000, 15_000_000),
        2 => 0.0..5000.0f64,
        1 => edge(),
    ]
    .boxed()
}
/// A fitted multiplier (0 is "not known").
fn mult_value() -> BoxedStrategy<f64> {
    prop_oneof![
        3 => Just(0.0),
        5 => select(vec![1.0, 1.1, 1.2, 1.3, 1.5, 1.9, 2.4, 1.2345678]),
        3 => grid(1e7, 5_000_000, 35_000_000),
        1 => edge(),
    ]
    .boxed()
}
fn coef_value() -> BoxedStrategy<f64> {
    prop_oneof![
        8 => select(vec![0.5, 1.0, 2.0, 2.5, 3.0, 6.0]),
        3 => grid(1e7, 1_000_000, 100_000_000),
        1 => edge(),
    ]
    .boxed()
}
fn enhance_value() -> BoxedStrategy<f64> {
    prop_oneof![
        5 => select(vec![1.0, 1.1, 1.2, 1.5]),
        3 => grid(1e7, 0, 30_000_000),
        1 => edge(),
    ]
    .boxed()
}
fn armor_value() -> BoxedStrategy<f64> {
    prop_oneof![
        5 => select(vec![1000.0, 10000.0]),
        2 => 1.0..1e6f64,
        1 => edge(),
        1 => select(vec![0.0, -5.0]),
    ]
    .boxed()
}
fn defence_standard() -> BoxedStrategy<f64> {
    prop_oneof![
        6 => select(vec![0.5, 0.3, 0.7, 0.9]),
        2 => 0.0..1.0f64,
        2 => select(vec![1.0, -0.1, f64::NAN, 1e-9, 0.999999, 1.5]),
        1 => Just(0.0),
    ]
    .boxed()
}
fn variance_value() -> BoxedStrategy<f64> {
    prop_oneof![3 => select(vec![0.0, 0.05, 0.07, 0.1]), 1 => edge()].boxed()
}
fn bonus_pair() -> BoxedStrategy<(f64, f64)> {
    let factor = prop_oneof![3 => Just(0.0), 6 => select(vec![1.5, 1.8, 2.0, 0.5]), 1 => edge()];
    let ext = prop_oneof![2 => Just(0.0), 5 => select(vec![0.85, 2.0, 1.2]), 1 => edge()];
    (factor, ext).boxed()
}
fn measured_factor() -> BoxedStrategy<f64> {
    prop_oneof![
        1 => Just(0.0),
        6 => select(vec![1.2, 1.25, 1.5, 2.0, 2.5]),
        2 => grid(1e7, 1, 30_000_000),
        1 => edge(),
    ]
    .boxed()
}

fn skill() -> BoxedStrategy<u32> {
    prop_oneof![9 => 1..=6u32, 1 => 7..=9u32].boxed()
}
fn buff_key() -> BoxedStrategy<u32> {
    prop_oneof![9 => 10..=17u32, 1 => 18..=19u32].boxed()
}
fn raw_note() -> BoxedStrategy<i32> {
    prop_oneof![
        1 => Just(0),
        8 => 1..=6i32,
        3 => select(vec![7, 8, 99, -1, i32::MIN, i32::MAX]),
    ]
    .boxed()
}

/// The flag bits that have a meaning (HitMark 0..=5, 7..=11, 14..=22), the ones a rule is likely to name.
const MEANING: [u32; 9] = [0, 1, 2, 3, 4, 5, 7, 9, 10];
fn flag_mask() -> BoxedStrategy<u64> {
    prop_oneof![
        1 => Just(0u64),
        5 => select(vec![0u32, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 14, 17, 19, 22]).prop_map(|b| 1u64 << b),
        4 => (0u16..512).prop_map(|m| {
            MEANING.iter().enumerate().filter(|(i, _)| m >> i & 1 == 1).fold(0u64, |a, (_, b)| a | (1 << b))
        }),
    ]
    .boxed()
}
fn flag_bit() -> BoxedStrategy<u32> {
    prop_oneof![
        8 => select(vec![0u32, 1, 2, 3, 4, 5, 5, 5, 7, 9, 10, 11, 14, 15, 19, 22]),
        1 => select(vec![23u32, 40, 63]),
        1 => select(vec![64u32, 65, 70, 1000, u32::MAX]),
    ]
    .boxed()
}

fn fitted_v1(value: BoxedStrategy<f64>) -> BoxedStrategy<Option<v1::Fitted>> {
    prop_oneof![
        1 => Just(None),
        9 => (value, vec(1..5u32, 0..3), proptest::option::of(any::<u64>()))
            .prop_map(|(value, jobs, hits)| Some(v1::Fitted { value, jobs, hits })),
    ]
    .boxed()
}

fn measured_v1() -> BoxedStrategy<v1::MeasuredBonus> {
    (
        fitted_v1(measured_factor()),
        raw_note(),
        prop_oneof![5 => Just(0u32), 6 => buff_key(), 1 => Just(50u32)],
        prop_oneof![3 => Just(0u64), 4 => flag_mask()],
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(fitted, note, on_target, without_flags, fresh, ignores_defence)| v1::MeasuredBonus {
                fitted,
                note,
                on_target,
                without_flags,
                fresh,
                ignores_defence,
            },
        )
        .boxed()
}

fn rules_v1() -> BoxedStrategy<v1::CalcRules> {
    let fit = || fitted_v1(mult_value());
    (
        (fit(), fit(), fit(), fit(), fit()),
        (
            btree_map(skill(), skill(), 0..3),
            btree_map(
                skill(),
                bonus_pair().prop_map(|(factor, extended)| v1::SkillBonus { factor, extended }),
                0..3,
            ),
            vec(skill(), 0..3),
        ),
        (
            btree_map(
                skill(),
                vec((flag_mask(), coef_value()), 0..4).prop_map(|c| v1::FlagCoefs {
                    cases: c
                        .into_iter()
                        .map(|(flags, coef)| v1::FlagCoef { flags, coef })
                        .collect(),
                }),
                0..3,
            ),
            btree_map(
                skill(),
                vec(measured_v1(), 1..4).prop_map(|cases| v1::MeasuredBonuses { cases }),
                1..4,
            ),
        ),
        (
            btree_map(skill(), raw_note(), 0..3),
            btree_map(flag_bit(), raw_note(), 0..5),
        ),
    )
        .prop_map(
            |(
                (crit, multi_hit, counter, rapid, on_broken),
                (enhance_as, skill_bonus, ign),
                (cbf, measured),
                (skill_note, flag_note),
            )| {
                v1::CalcRules {
                    crit,
                    multi_hit,
                    counter,
                    rapid,
                    on_broken,
                    enhance_as,
                    skill_bonus,
                    ignores_defence_on_kill: ign,
                    coef_by_flags: cbf,
                    measured,
                    skill_note,
                    flag_note,
                }
            },
        )
        .boxed()
}

fn tables() -> BoxedStrategy<v1::CalcTables> {
    let param = (
        buff_value(),
        prop_oneof![8 => 0..=8i32, 1 => select(vec![9, -1, 100, i32::MAX])],
        prop_oneof![3 => Just(false), 1 => Just(true)],
    )
        .prop_map(|(value, effect, largest_only)| v1::BuffParam {
            value,
            effect,
            largest_only,
        });
    let coefs = prop_oneof![
        8 => coef_value().prop_map(|c| vec![c]),
        1 => vec(coef_value(), 2..=3),
        1 => Just(vec![]),
    ];
    (
        btree_map(
            buff_key(),
            vec(param, 0..=3).prop_map(|params| v1::BuffParams { params }),
            0..6,
        ),
        btree_map(buff_key(), skill(), 0..4),
        btree_map(
            1..=6u32,
            coefs.prop_map(|values| v1::Numbers { values }),
            2..=6,
        ),
        btree_map(
            skill(),
            btree_map(
                prop_oneof![9 => 1..=4u32, 1 => 5..=25u32],
                enhance_value(),
                0..4,
            )
            .prop_map(|by_grade| v1::GradeTable { by_grade }),
            0..4,
        ),
        (
            variance_value(),
            defence_standard(),
            prop_oneof![5 => Just(60u32), 2 => Just(100u32), 1 => Just(0u32)],
            btree_map(select(vec![0u32, 60, 100]), armor_value(), 0..3),
        ),
        proptest::option::weighted(0.85, rules_v1()),
    )
        .prop_map(
            |(
                buffs,
                buff_skills,
                coefs,
                enhance,
                (variance, defence, level_cap, armor_scale),
                rules,
            )| {
                // The armor scale at the level cap is there most of the time, so the defence step can happen.
                let mut armor_scale = armor_scale;
                if level_cap % 3 != 2 {
                    armor_scale.entry(level_cap).or_insert(1000.0);
                }
                v1::CalcTables {
                    buffs,
                    buff_skills,
                    coefs,
                    enhance,
                    variance,
                    defence,
                    extend_break: 0.0,
                    level_cap,
                    armor_scale,
                    rules,
                }
            },
        )
        .boxed()
}

/// A `DataSpec` as the contract path makes it (the oracle's `From`), with the lists the contract cannot
/// have now and then: notes out of order, a key twice.
fn data_spec() -> BoxedStrategy<DataSpec> {
    (tables(), 0..8u8)
        .prop_map(|(t, twist)| {
            let mut d = old::from_tables(&t);
            match twist {
                0 => d.rules.flag_notes.reverse(),
                1 => {
                    if let Some(first) = d.rules.flag_notes.first().copied() {
                        d.rules.flag_notes.push(first);
                    }
                }
                _ => {}
            }
            d
        })
        .boxed()
}

/// The ids a hit can draw from (so lookups usually hit).
struct Pools {
    /// Skills with a coefficient (a hit of them can be worked out).
    main: Vec<u32>,
    skills: Vec<u32>,
    keys: Vec<u32>,
    on_target_keys: Vec<u32>,
    masks: Vec<u64>,
}

impl Pools {
    fn of(d: &DataSpec) -> Self {
        let mut skills: BTreeSet<u32> = [1, 2].into();
        skills.extend(d.coefs.keys());
        skills.extend(d.enhance.keys());
        skills.extend(d.buff_skills.values());
        skills.extend(d.rules.enhance_as.keys().chain(d.rules.enhance_as.values()));
        skills.extend(d.rules.skill_bonus.keys());
        skills.extend(&d.rules.ignores_defence_on_kill);
        skills.extend(d.rules.skill_notes.keys());
        skills.extend(d.rules.coef_by_flags.keys());
        skills.extend(d.rules.measured.keys());
        let mut keys: BTreeSet<u32> = d
            .buffs
            .keys()
            .chain(d.buff_skills.keys())
            .copied()
            .collect();
        let on_target_keys: BTreeSet<u32> = d
            .rules
            .measured
            .values()
            .flatten()
            .map(|m| m.on_target)
            .filter(|k| *k != 0)
            .collect();
        keys.extend(&on_target_keys);
        let mut masks: BTreeSet<u64> = BTreeSet::new();
        masks.extend(d.rules.coef_by_flags.values().flatten().map(|(f, _)| *f));
        masks.extend(d.rules.measured.values().flatten().map(|m| m.without_flags));
        let main: BTreeSet<u32> = d
            .coefs
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, _)| *k)
            .chain(d.rules.coef_by_flags.keys().copied())
            .collect();
        Pools {
            main: main.into_iter().collect(),
            skills: skills.into_iter().collect(),
            keys: keys.into_iter().collect(),
            on_target_keys: on_target_keys.into_iter().collect(),
            masks: masks.into_iter().collect(),
        }
    }
}

fn pick(pool: &[u32], miss: u32) -> BoxedStrategy<u32> {
    if pool.is_empty() {
        return Just(miss).boxed();
    }
    prop_oneof![9 => select(pool.to_vec()), 1 => Just(miss)].boxed()
}

fn flags_for(masks: Vec<u64>) -> BoxedStrategy<u64> {
    let near = if masks.is_empty() {
        Just(0u64).boxed()
    } else {
        (select(masks), flag_mask())
            .prop_map(|(a, b)| a | b)
            .boxed()
    };
    prop_oneof![
        3 => (0u32..(1 << 23)).prop_map(u64::from),
        3 => flag_mask(),
        2 => near,
        1 => any::<u64>(),
        1 => Just(0u64),
        1 => (0..64u32).prop_map(|b| 1u64 << b),
    ]
    .boxed()
}

fn effect_list(pool: Vec<u32>, ensure_unique: bool) -> BoxedStrategy<Vec<(u32, u32)>> {
    let stacks = prop_oneof![1 => Just(0u32), 6 => 1..=3u32, 1 => Just(1000u32)];
    (vec((pick(&pool, 98), stacks), 0..=4), 0..10u8)
        .prop_map(move |(mut v, dup)| {
            if ensure_unique && dup != 0 {
                let mut seen = BTreeSet::new();
                v.retain(|(k, _)| seen.insert(*k));
            }
            v
        })
        .boxed()
}

fn hit_for(p: &Pools) -> BoxedStrategy<HitSpec> {
    let attack = prop_oneof![
        12 => 100..5000u64,
        1 => Just(0u64),
        1 => Just(1u64),
        1 => Just(u64::MAX),
        1 => Just((1u64 << 53) + 1),
        1 => any::<u64>(),
    ]
    .prop_map(Some);
    let attack = prop_oneof![9 => attack, 1 => Just(None)];
    let defence = prop_oneof![
        3 => Just(None),
        8 => prop_oneof![
            2 => Just(0u64),
            6 => select(vec![1u64, 500, 1000, 5000, 10000, 20000, 100_000]),
            2 => 0..1_000_000u64,
            1 => Just(u64::MAX),
            1 => Just(1u64 << 63),
        ].prop_map(Some),
    ];
    let grade = prop_oneof![1 => Just(0u32), 6 => 1..=4u32, 1 => Just(25u32), 1 => Just(u32::MAX)];
    let grades = btree_map(pick(&p.skills, 99), grade, 0..=3);
    let slots = btree_map(
        pick(&p.skills, 99),
        select(vec!["a", "b"]).prop_map(String::from),
        0..=6,
    );
    let fresh = if p.on_target_keys.is_empty() {
        p.keys.clone()
    } else {
        p.on_target_keys.clone()
    };
    let actual = prop_oneof![
        1 => Just(0u64),
        6 => 1..100_000u64,
        2 => 1..10_000_000u64,
        1 => select(vec![1u64, u64::MAX, 1 << 53, (1 << 53) + 1]),
    ];
    let skill = if p.main.is_empty() {
        pick(&p.skills, 99)
    } else {
        prop_oneof![8 => select(p.main.clone()), 2 => pick(&p.skills, 99)].boxed()
    };
    (
        skill,
        flags_for(p.masks.clone()),
        attack,
        defence,
        grades,
        slots,
        effect_list(p.keys.clone(), true),
        effect_list(p.keys.clone(), true),
        vec(pick(&fresh, 97), 0..=3),
        actual,
        // Now and then skills that share a button, the hit's own without a grade of its own.
        prop_oneof![
            4 => Just(None),
            1 => (vec(pick(&p.skills, 99), 2..=4), vec(1..=3u32, 3)).prop_map(Some),
        ],
    )
        .prop_map(
            |(
                skill,
                flags,
                attack,
                defence,
                mut grades,
                mut slots,
                on_self,
                on_target,
                fresh,
                actual,
                button,
            )| {
                let mut skill = skill;
                if let Some((skills, gs)) = button {
                    skill = skills[0];
                    grades.remove(&skill);
                    for (i, k) in skills.iter().enumerate() {
                        slots.insert(*k, "a".to_string());
                        if i > 0 && *k != skill {
                            grades.insert(*k, gs[i - 1]);
                        }
                    }
                }
                HitSpec {
                    skill,
                    flags,
                    attack,
                    defence,
                    grades,
                    slots,
                    on_self,
                    on_target,
                    fresh,
                    actual,
                }
            },
        )
        .boxed()
}

/// Data and hits that mostly look it up.
fn case() -> BoxedStrategy<(DataSpec, Vec<HitSpec>)> {
    data_spec()
        .prop_flat_map(|d| {
            let hits = vec(hit_for(&Pools::of(&d)), 1..=4);
            (Just(d), hits)
        })
        .boxed()
}

/// The same, with the data made by the contract path on the new side only (`From`), hits from the neutral one.
fn case_from_tables() -> BoxedStrategy<(v1::CalcTables, Vec<HitSpec>)> {
    tables()
        .prop_flat_map(|t| {
            let hits = vec(hit_for(&Pools::of(&old::from_tables(&t))), 1..=4);
            (Just(t), hits)
        })
        .boxed()
}

/// A fight's hits: (kind of target, hit), and the data. The hits come from a few templates (as a fight's do: the
/// same skills again and again), so pools of five happen; some are killing hits.
fn sequence() -> BoxedStrategy<(DataSpec, Vec<(u64, HitSpec)>)> {
    let kind = prop_oneof![8 => 1..=2u64, 1 => Just(99u64)];
    let actual = prop_oneof![
        6 => 100..6000u64,
        2 => 1..1_000_000u64,
        1 => Just(0u64),
    ];
    data_spec()
        .prop_flat_map(move |d| {
            let templates = vec(hit_for(&Pools::of(&d)), 1..=3);
            let picks = vec((kind.clone(), 0..3usize, actual.clone(), 0..8u8), 10..=30);
            (Just(d), templates, picks)
        })
        .prop_map(|(d, templates, picks)| {
            let hits = picks
                .into_iter()
                .map(|(kind, t, actual, kill)| {
                    let mut h = templates[t % templates.len()].clone();
                    h.actual = actual;
                    if kill == 0 {
                        h.flags |= KILLED;
                    }
                    (kind, h)
                })
                .collect();
            (d, hits)
        })
        .boxed()
}

/// A sequence of hits as `set_targets` gets them, the calculations from the oracle's `work_out`.
fn worked_hits(d: &DataSpec, hs: &[(u64, HitSpec)]) -> Hits {
    let od = old::data(d);
    hs.iter()
        .map(|(k, h)| (*k, h.actual, h.flags, old::work_out(&od, h).0))
        .collect()
}

/// Calculations made up directly: small id domains and values, so pools of five and own factors happen.
fn calc_spec() -> BoxedStrategy<CalcSpec> {
    let predicted = prop_oneof![
        1 => Just(0.0),
        8 => select(vec![50.0, 100.0, 100.0, 120.0, 200.0]),
        2 => 0.01..500.0f64,
        1 => select(vec![f64::NAN, -5.0, 1e-9, f64::INFINITY, 0.004]),
    ];
    let own = prop_oneof![
        5 => Just(None),
        5 => (1..=2u32, 0..2usize, prop_oneof![5 => select(vec![0.5, 1.0, 1.2, 2.0, 3.0]), 1 => edge()]).prop_map(|(s, c, f)| Some((s, c, F(f)))),
    ];
    (
        predicted,
        proptest::option::of(select(vec![1u64, 1000])),
        own,
        proptest::option::of(fv(select(vec![0.5, 1.0, 9.0]).boxed())),
        fv(select(vec![0.0, 0.3, 1.0]).boxed()),
    )
        .prop_map(|(predicted, defence, own, target, rest)| CalcSpec {
            predicted: F(predicted),
            defence,
            own,
            target,
            rest,
            ..hit_calc(predicted, defence, None)
        })
        .boxed()
}

fn direct_hits() -> BoxedStrategy<Hits> {
    let entry = (
        prop_oneof![8 => 1..=3u64, 1 => Just(u64::MAX)],
        prop_oneof![1 => Just(0u64), 8 => 0..300u64, 1 => Just(u64::MAX)],
        prop_oneof![5 => Just(0u64), 1 => Just(KILLED), 1 => Just(KILLED | CRITICAL), 1 => Just(CRITICAL)],
        prop_oneof![9 => calc_spec().prop_map(Some), 1 => Just(None)],
    );
    vec(entry, 0..=24).boxed()
}

fn cfg() -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

// ---------------------------------------------------------------------------------------------------------
// Properties.

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn work_out_and_measured_case((d, hits) in case()) {
        prop(check_hits(&d, &hits))?;
    }

    /// The data made by the contract conversion on each side, then `work_out` on it.
    #[test]
    fn work_out_from_contract_tables((t, hits) in case_from_tables()) {
        prop(check_hits_tables(&t, &hits))?;
    }

    #[test]
    fn from_tables_conversion(t in tables()) {
        prop(diff("CalcData::from", &t, &old::from_tables(&t), &new::from_tables(&t)))?;
    }

    #[test]
    fn rules_conversion_and_unknown_notes(r in rules_v1()) {
        prop(diff("Rules::from", &r, &old::from_rules(&r), &new::from_rules(&r)))?;
        prop(diff("unknown_notes", &r, &old::unknown_notes(&r), &new::unknown_notes(&r)))?;
    }

    #[test]
    fn note_numbers(n in prop_oneof![3 => -3..12i32, 1 => any::<i32>()]) {
        prop(diff("from_v1", &n, &old::from_v1(n), &new::from_v1(n)))?;
    }

    #[test]
    fn tags_and_sets_target(f in flags_for(vec![])) {
        prop(diff("tags", &f, &old::tags(f), &new::tags(f)))?;
        prop(diff("sets_target", &f, &old::sets_target(f), &new::sets_target(f)))?;
    }

    #[test]
    fn round_matches(
        v in prop_oneof![
            2 => any::<u64>().prop_map(f64::from_bits),
            2 => edge(),
            3 => grid(1e7, -50_000_000, 50_000_000),
            2 => (-10_000_000i64..10_000_000, 0..10u32).prop_map(|(n, p)| (n as f64 + 0.5) / 10f64.powi(p as i32)),
            1 => -1e12..1e12f64,
        ],
        places in prop_oneof![6 => select(vec![2, 4, 6]), 3 => -4..12i32, 1 => select(vec![-400, 400, 0])],
    ) {
        prop(diff("round", &(v, places), &old::round(v, places), &new::round(v, places)))?;
    }

    /// Calculations made by the oracle's `work_out` over a fight of hits, as the app does it.
    #[test]
    fn set_targets_over_worked_out_hits((d, hs) in sequence()) {
        let hits = worked_hits(&d, &hs);
        prop(check_targets(&hits))?;
    }

    /// Calculations made up directly (see `calc_spec`).
    #[test]
    fn set_targets_over_made_up_hits(hits in direct_hits()) {
        prop(check_targets(&hits))?;
    }
}

// ---------------------------------------------------------------------------------------------------------
// The generators reach what they are for.

#[test]
fn generators_reach_the_rules() {
    use proptest::test_runner::{Config, TestRunner};
    let mut runner = TestRunner::new_with_rng(
        Config {
            failure_persistence: None,
            ..Config::default()
        },
        proptest::test_runner::TestRng::deterministic_rng(
            proptest::test_runner::RngAlgorithm::ChaCha,
        ),
    );
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    let mut gaps: BTreeSet<String> = BTreeSet::new();
    let (mut total, mut some, mut defence, mut own, mut inferred_one, mut cases) =
        (0, 0, 0, 0, 0, 0);
    let strat = case();
    for _ in 0..3000 {
        let (d, hits) = strat.new_tree(&mut runner).unwrap().current();
        let od = old::data(&d);
        for h in &hits {
            total += 1;
            if let (Some(c), _) = old::work_out(&od, h) {
                some += 1;
                defence += c.defence.is_some() as u32;
                own += c.own.is_some() as u32;
                for s in &c.steps {
                    kinds.insert(s.kind);
                    inferred_one += (s.inferred
                        && matches!(s.kind, "Atk" | "Dmg" | "Taken" | "Reduction" | "Other"))
                        as u32;
                }
                for g in &c.missing {
                    gaps.insert(format!("{g:?}").split('(').next().unwrap().to_string());
                }
            }
            if old::measured_case(&od, h).is_some() {
                cases += 1;
            }
        }
    }
    assert!(
        some * 3 > total,
        "too few hits are worked out: {some} of {total}"
    );
    assert_eq!(kinds.len(), 15, "step kinds reached: {kinds:?}");
    assert_eq!(gaps.len(), 4, "gaps reached: {gaps:?}");
    assert!(
        defence > 100 && own > 100 && inferred_one > 100 && cases > 100,
        "{defence} {own} {inferred_one} {cases}"
    );

    // set_targets: pools of five and own factors happen.
    let strat = sequence();
    let (mut seqs, mut with_target, mut with_own_target) = (0, 0, 0);
    for _ in 0..1000 {
        let (d, hs) = strat.new_tree(&mut runner).unwrap().current();
        let hits = worked_hits(&d, &hs);
        let (out, _) = old::set_targets(&hits);
        seqs += 1;
        let any_target = out
            .iter()
            .any(|t| t.3.as_ref().is_some_and(|c| c.target.is_some()));
        with_target += any_target as u32;
        with_own_target += out.iter().any(|t| {
            t.3.as_ref()
                .is_some_and(|c| c.own.is_some() && c.target.is_some())
        }) as u32;
    }
    assert!(
        with_target * 5 > seqs && with_own_target * 20 > seqs,
        "sequences with a target {with_target}, with an own target {with_own_target}, of {seqs}"
    );
    let strat = direct_hits();
    let mut with_target = 0;
    for _ in 0..1000 {
        let hits = strat.new_tree(&mut runner).unwrap().current();
        let (out, _) = old::set_targets(&hits);
        with_target +=
            out.iter()
                .any(|t| t.3.as_ref().is_some_and(|c| c.target.is_some())) as u32;
    }
    assert!(with_target > 300, "{with_target}");
}
