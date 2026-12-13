# Spec: `meter/src/calc.rs` (the damage receipt and the target factor)

- **Written FROM THE OLD CODE** at commit `7e74540` (`ci: move an issue's card with the in-progress label (#288)`), file
  `meter/src/calc.rs`, lines 1..857 (the `#[cfg(test)] mod tests` from line 858 was read for intent only and is not specified).
  `proto/` and `calc.rs` are unchanged between `7e74540` and the oracle harness commit `8557925`.
- **Date**: 2026-12-13/14.
- **Status**: from old code, unverified by independent implementation.
- **Tags**: `[source]` = read directly from the code. 「推論」 = inferred: a fitted or assumed rule (the code's own
  comments say so), or intent guessed by the spec author. The behaviour in both cases is what the old code does, and
  must be reproduced bit for bit; the tag only says how much to trust the *reason*.
- Goal of the rebuild: outputs bit-identical to the old code: `f64` compared exactly (including the sign of zero, and NaN versus a number), `Vec` order, `Option`-ness, panics. Floating-point operation order is therefore part of the spec.
- Sections: 1 Interface, 2 Contract-to-data conversion, 3 Small functions, 4 `work_out`, 5 `set_targets`, 6 Determinism and
  panics, 7 Suspicions, 8 Refactor ideas, 9 Test vectors.
- Public-repo note: only `mmk_proto::v1` types are mentioned from outside this module.

## 1. Interface

### 1.1 Callers and what they pin

| Caller | Uses |
|---|---|
| `meter/src/hits.rs` | `calc::{self, CalcData, HitCalc, HitIn}`; `CalcData::from(&v1::CalcTables)`; `calc::tags(u64)`; `calc::work_out(&CalcData, &HitIn, u64)`; `calc::set_targets(&mut [(u64,u64,u64,Option<HitCalc>)])`; `calc::inferred::FRESH_WITHIN`; fields `CalcData.buffs`, `CalcData.rules.crit`, `CalcData.rules.measured` (values iterated; `Measured.fresh`, `Measured.on_target`); tests use `calc::flag::{POWERFUL, CRITICAL, ELEMENTS}` (`ELEMENTS[4].0` is ice). `HitView.calc: Option<HitCalc>` (serialised by serde, TS generated). |
| `src-tauri/src/types_ts.rs` | `mmk_meter::calc::{CalcGap, CalcNote, CalcSource, CalcStep, HitCalc, StepKind}` through `ts_rs::TS` (feature `ts`), declared into `src/types.ts` in the order `HitCalc, CalcGap, CalcNote, CalcStep, StepKind, CalcSource`; `npm run types:check` byte-compares. |
| `src-tauri/src/game.rs` | `mmk_meter::calc::unknown_notes(&v1::CalcRules) -> Vec<i32>`. |
| `meter/build.rs`, `record.rs` | The file must stay at `meter/src/calc.rs` (hashed into `RULES_VERSION`; a test asserts the name `src/calc.rs`). Any edit changes `RULES_VERSION`: expected. |

`Cargo` feature `ts` = `ts-rs` 12 (optional dep). `serde` with `derive`. Crate edition 2024.

### 1.2 Imports of the module `[source]`

```rust
use mmk_proto::v1;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
```

### 1.3 Data declarations (verbatim; these are the exact names, visibility, field order, derives, attributes and docs)

Doc comments on `HitCalc`, `CalcSource`, `CalcStep`, `CalcGap`, `CalcNote`, `StepKind` feed `src/types.ts`; ts-rs 12
emits struct-field docs and the type's own doc, and emits **no** variant docs (none appear in the generated file) but keep
them anyway. Line breaks inside the docs are significant (they appear in `types.ts` as written, e.g. the odd wrap in
`HitCalc.target`). `HitCalc.own` is `#[serde(skip)]`, hence absent from `types.ts` and from JSON. Serde names: struct
fields camelCase (`on_target` is `onTarget`); `StepKind`/`CalcNote` values camelCase strings; `CalcGap` is internally tagged
`{"kind": "manyCoefs" | "gradeNotInTable" | "gradeUnknown" | "note", ...}`.

```rust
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
```

```rust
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
```

```rust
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
```

```rust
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
```

```rust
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
```

Function signatures (names and visibility exact):

```rust
impl From<&v1::CalcTables> for CalcData { fn from(t: &v1::CalcTables) -> Self }
impl From<&v1::CalcRules> for Rules     { fn from(r: &v1::CalcRules) -> Self }
impl CalcNote { pub fn from_v1(n: i32) -> Option<Self> }
pub fn unknown_notes(r: &v1::CalcRules) -> Vec<i32>
fn fitted(f: &Option<v1::Fitted>) -> f64                                  // private
pub fn tags(flags: u64) -> Vec<String>
pub(crate) fn work_out(d: &CalcData, h: &HitIn, actual: u64) -> Option<HitCalc>
pub(crate) fn measured_case<'d>(d: &'d CalcData, h: &HitIn) -> Option<(usize, &'d Measured)>
fn defence_factor(d: &CalcData, def: Option<u64>) -> Option<f64>          // private
fn grade(h: &HitIn, skill: u32) -> Option<u32>                            // private
pub(crate) fn sets_target(flags: u64) -> bool
pub(crate) fn round(v: f64, places: i32) -> f64
pub(crate) fn set_targets(hits: &mut [(u64, u64, u64, Option<HitCalc>)])
```

### 1.4 The `v1` shapes the module reads `[source]` (`mmk_proto::v1`, prost, **all maps are `BTreeMap`** per `proto/build.rs`)

- `CalcTables`: `buffs: map<u32, BuffParams{params: Vec<BuffParam{value: f64, effect: i32 (accessor effect() -> BuffEffect), largest_only: bool}>}>`, `buff_skills: map<u32,u32>`, `coefs: map<u32, Numbers{values: Vec<f64>}>`, `enhance: map<u32, GradeTable{by_grade: map<u32,f64>}>`, `variance: f64`, `defence: f64`, `level_cap: u32`, `armor_scale: map<u32,f64>`, `rules: Option<CalcRules>`. (`extend_break` exists and is not read.)
- `CalcRules`: `crit, multi_hit, counter, rapid, on_broken: Option<Fitted{value: f64, jobs, hits}>`, `enhance_as: map<u32,u32>`, `skill_bonus: map<u32, SkillBonus{factor: f64, extended: f64}>`, `ignores_defence_on_kill: Vec<u32>`, `coef_by_flags: map<u32, FlagCoefs{cases: Vec<FlagCoef{flags: u64, coef: f64}>}>`, `measured: map<u32, MeasuredBonuses{cases: Vec<MeasuredBonus{fitted: Option<Fitted>, note: i32, on_target: u32, without_flags: u64, fresh: bool, ignores_defence: bool}>}>`, `skill_note: map<u32,i32>`, `flag_note: map<u32,i32>`.
- `v1::BuffEffect`: Unspecified=0, Attack=1, AttackFlat=2, Damage=3, Final=4, Bonus=5, Taken=6, Reduction=7, Defence=8. The accessor `effect()` of an unrecognised integer gives `Unspecified` (prost default behaviour).
- `v1::CalcNote`: Unspecified=0, FactorSourceUnknown=1, CoefFromExplosion=2, EnhanceFromBaseSkill=3, SeasonModuleRateUnread=4, BasicAttackStagesShareId=5, KillingHitCappedByHp=6. `try_from(i32)` fails for any other integer.
- `v1::HitMark` discriminants (bit n of `Hit.flags`): Critical 0, OnBroken 1, Break 2, BrokeBySkill 3, BreakLengthened 4, Killed 5, (mark 6), MultiStrike 7, DoubleHit 8, Powerful 9, Rapid 10, Counter 11, (mark 12), (mark 13), Dot 14, Bleed 15, Dark 16, Fire 17, Holy 18, Ice 19, Lightning 20, Poison 21, Soul 22.

### 1.5 Constants and tables, exact values `[source]`

| Name | Value | Tag |
|---|---|---|
| `flag::CRITICAL` | `1<<0` | [source] |
| `flag::ON_BROKEN` | `1<<1` | [source] |
| `flag::BREAK` | `1<<2` | [source] |
| `flag::SKILL_BREAK` | `1<<3` (HitMark::BrokeBySkill) | [source] |
| `flag::BREAK_EXTENDED` | `1<<4` (HitMark::BreakLengthened) | [source] |
| `flag::KILLED` | `1<<5` | [source] |
| `flag::MULTI_HIT` | `1<<7` (HitMark::MultiStrike) | [source] |
| `flag::DOUBLE` | `1<<8` (HitMark::DoubleHit) | [source] |
| `flag::POWERFUL` | `1<<9` | [source] |
| `flag::RAPID` | `1<<10` | [source] |
| `flag::COUNTER` | `1<<11` | [source] |
| `flag::DOT` | `1<<14` | [source] |
| `flag::ELEMENTS` | `[(1<<15,"bleed"),(1<<16,"dark"),(1<<17,"fire"),(1<<18,"holy"),(1<<19,"ice"),(1<<20,"lightning"),(1<<21,"poison"),(1<<22,"soul")]` | [source] |
| `inferred::TARGET_MIN_HITS` | `5usize`: least number of hits in a pool for a median to exist | 「推論」 (module is named `inferred`; fitted/guessed) |
| `inferred::FRESH_WITHIN` | `0.05` seconds | 「推論」 (module `inferred`; comment: the server sends both in the same moment) |

The `flag` constants are built with a `const fn bit(F) -> u64 { 1 << f as u64 }`, i.e. `1 << (F as u64)`. `flag` and
`inferred` are `pub(crate) mod`. The `HitMark` values numbered 6, 12 and 13 have no constant and never show.

## 2. Conversion from the contract

### 2.1 `CalcData::from(&v1::CalcTables)` `[source]`

- C1 [source] `buffs`: each key maps to the `params` in order as `BuffParam{effect: p.effect(), value: p.value, largest_only: p.largest_only}`. An empty `params` stays an empty `Vec` (key present).
- C2 [source] `buff_skills`, `armor_scale`: copied entry for entry. `coefs`: `values` cloned (order kept; may be empty, key present). `enhance`: per skill key a map grade → multiplier.
- C3 [source] `variance`, `defence`, `level_cap` copied. `rules` = `Rules::from(rules)` when the contract has them, else `Rules::default()` (all zeros / empty).
- C4 [source] The target maps are `HashMap`; no code depends on their iteration order (section 6).

### 2.2 `Rules::from(&v1::CalcRules)` `[source]`

- C5 [source] `crit`, `multi_hit`, `counter`, `rapid`, `on_broken` = `fitted(x)` = the `Fitted.value`, or `0.0` when the option is `None`. `Fitted.jobs` and `Fitted.hits` are **not looked at**: the multiplier applies to every dealer (code comment: "as before contract 1.22"). Reason 「推論」 (placeholder until jobs are read), behaviour [source].
- C6 [source] `enhance_as` copied. `skill_bonus[k] = (factor, extended)`. `ignores_defence_on_kill` = set of the list. `coef_by_flags[k]` = cases in order as `(flags, coef)`.
- C7 [source] `skill_notes` = for each `skill_note` entry, `CalcNote::from_v1(v)`; entries for which it is `None` (value 0) are **dropped**. A value this build does not know becomes `CalcNote::Unknown` (entry kept).
- C8 [source] `flag_notes` = same conversion over `flag_note`, dropped on `None`, then the `Vec<(u32, CalcNote)>` is sorted with `sort()` (stable irrelevant: keys unique), i.e. ascending by key. Keys `>= 64` are kept here (they never fire, see W9).
- C9 [source] `measured[k]` = every case in order (none dropped) as `Measured{factor: fitted(c.fitted), on_target, without_flags, note: CalcNote::from_v1(c.note), fresh, ignores_defence}`. So `note` is `None` for 0, `Some(Unknown)` for an unknown value; `factor` is `0.0` without `fitted` (such a case never fits: see M2).

### 2.3 `CalcNote::from_v1(n: i32) -> Option<CalcNote>` `[source]`

`0 -> None`; `1..=6` -> the variant of the same name in the order `FactorSourceUnknown, CoefFromExplosion,
EnhanceFromBaseSkill, SeasonModuleRateUnread, BasicAttackStagesShareId, KillingHitCappedByHp`; any other integer
(negative or `>= 7`) -> `Some(CalcNote::Unknown)`. Never panics.

### 2.4 `unknown_notes(r: &v1::CalcRules) -> Vec<i32>` `[source]`

Collect the integers of `skill_note` values, then `flag_note` values, then, for every `measured` entry and each of its
cases, `case.note`; keep those for which `v1::CalcNote::try_from(n)` fails; `sort_unstable` ascending (numerically,
negatives first); `dedup`. `0` is not unknown (it is `Unspecified`). Result order is therefore independent of map order.

## 3. Small functions

### 3.1 `round(v, places)` `[source]`

`m = 10f64.powi(places); (v * m).round() / m`, with `f64::round` = half away from zero, on the product (so ties are
decided on `v*m` as computed, not on decimal digits). Consequences: NaN -> NaN; +-inf -> +-inf; `-0.0` -> `-0.0`; a small
negative that rounds to zero gives `-0.0` (e.g. `round(-1e-9, 6)` is `-0.0`, bits `0x8000000000000000`); a large `v`
whose `v*m` overflows gives inf (`round(1e308, 6) = inf`); `places = 0` -> `round(v)`; negative places: `m =
10f64.powi(-k)` (a reciprocal power from `powi`), results `round(1234.5,-2)=1200.0`, `round(1250.0,-2)=1300.0`. The module
only calls it with 2, 4, 6. `powi(10, 2|4|6)` are exact (100, 10000, 1e6).

### 3.2 `tags(flags: u64) -> Vec<String>` `[source]`

Output order: first the entries of this list, in this order, included when `flags & mask != 0`; then the elements of
`flag::ELEMENTS` in table order, same test.

| order | mask | word |
|---|---|---|
| 1 | CRITICAL | `crit` |
| 2 | BREAK \| SKILL_BREAK (either bit) | `break` |
| 3 | ON_BROKEN | `broken` |
| 4 | BREAK_EXTENDED | `breakExtended` |
| 5 | KILLED | `killed` |
| 6 | MULTI_HIT | `multiHit` |
| 7 | DOUBLE | `doubleHit` |
| 8 | POWERFUL | `powerful` |
| 9 | RAPID | `rapid` |
| 10 | COUNTER | `counter` |
| 11 | DOT | `dot` |
| 12.. | each element `bleed, dark, fire, holy, ice, lightning, poison, soul` | same word |

Bits 6, 12, 13 and bits `>= 23` never produce a word. `tags(0) = []`.

### 3.3 `sets_target(flags) -> bool` `[source]`

`flags & KILLED == 0`: a killing hit does not count toward its target's factor. Why: the killing hit's damage is capped
by remaining HP (note `KillingHitCappedByHp`); 「推論」 for the reason, `[source]` for the rule.

### 3.4 `defence_factor(d, def: Option<u64>) -> Option<f64>` `[source]`

1. `def?` (None -> None), converted `as f64`.
2. `s = *d.armor_scale.get(&d.level_cap)?` (missing level -> None).
3. `f = d.defence`. Return `None` if `s <= 0.0 || !(0.0..1.0).contains(&f) || f == 0.0` (so `f` must satisfy `0 < f < 1`; NaN `f` fails `contains` -> None; NaN `s` passes `s <= 0.0` -> continue).
4. `k = s * f / (1.0 - f)` evaluated as `(s*f)/(1.0-f)`; result `Some(k / (k + def))`.
The curve `K/(K+def)` with "a half at K = S*f/(1-f)" is 「推論」 (comment: "the tables do not give the curve; it is inferred").
With `def = 0` the result is exactly `1.0` when `k > 0` finite.

### 3.5 `grade(h, skill) -> Option<u32>` `[source]`

1. If `h.grades` has `skill`, return that grade (including 0).
2. Else `slot = h.slots.get(&skill)?` (no slot -> None).
3. Collect grades `g` of every `(k, g)` in `h.grades` whose `h.slots.get(k) == Some(slot)` (same button string); sort ascending, dedup; return `Some(on[0])` iff exactly one distinct grade remains, else None (zero or several).
Rule for "button sharing" as intended is 「推論」 (doc: "else the one of the skills on its button when they share one"); behaviour [source]. Order of iteration over the `BTreeMap` cannot change the result.

### 3.6 `measured_case(d, h) -> Option<(usize, &Measured)>` `[source]`

Cases = `d.rules.measured.get(&h.skill)?` (no entry -> None). Return the **first** `(index, case)` (index = position in the case list) that fits:

```
fits(m) := m.factor > 0.0
        && on(m)
        && ( m.without_flags == 0 || (h.flags & m.without_flags) != m.without_flags )
on(m)   := m.on_target == 0
        || ( if m.fresh { h.fresh.contains(&m.on_target) }
             else       { h.on_target.iter().any(|e| e.0 == m.on_target) } )
```

`fresh` is ignored when `on_target == 0`. `without_flags` excludes a hit only when the hit has **all** those bits; a hit with
some of them is still eligible. Stack counts (including 0) are not looked at: presence of the key is enough. A NaN
`factor` never fits (`NaN > 0.0` false).

## 4. `work_out(d, h, actual) -> Option<HitCalc>`

Notation: `A = h.attack as f64` (`u64 -> f64`, round-to-nearest, lossy above 2^53). `round6` etc. = `round(_, n)`.
All arithmetic is IEEE `f64`; operations are performed in the order written.

### 4.1 Early exits and the coefficient

- W1 [source] `h.attack` is `None` -> return `None`.
- W2 [source] `execute := (h.flags & KILLED != 0) && d.rules.ignores_defence_on_kill.contains(&h.skill)`.
- W3 [source] Coefficient: if `d.rules.coef_by_flags[h.skill]` exists, take the **first** case `(f, c)` with `h.flags & f == f` (a case with `f == 0` always matches; a case with bits the hit lacks does not); if one matches, `coef = c` and `d.coefs` is **not consulted** (no `ManyCoefs`; the skill need not be in `d.coefs`). If none matches (or no entry), then `coefs = d.coefs.get(&h.skill)?` (missing -> `None`); if `coefs.len() > 1` push `CalcGap::ManyCoefs` (before the empty check); `coef = *coefs.first()?` (empty -> `None`).
- W4 [source] `coef <= 0.0` -> return `None` (applies to a by-flags coefficient too). A NaN coef passes this test and flows through (everything NaN, `rest = 0.0`).
- Order of `missing` pushes (all later pushes append): `ManyCoefs`; skill note; flag notes; grade gap; measured note.

### 4.2 Notes

- W5 [source] If `d.rules.skill_notes` has `h.skill`, push `Note{note}`.
- W6 [source] Then for each `(bit, n)` of `d.rules.flag_notes` in their stored order (ascending bit), push `Note{n}` iff `bit < 64 && (h.flags >> bit) & 1 != 0 && !(execute && bit == 5)` (Rust precedence: shift, then `&`, then `!=`). So with `execute` the note on the KILLED bit (bit 5) is suppressed; bits `>= 64` never fire (and are not evaluated, so no shift overflow).

### 4.3 Enhancement

- W7 [source] `root = d.rules.enhance_as.get(&h.skill).copied().unwrap_or(h.skill)`.
- W8 [source] `enhance`:
  - `d.enhance.get(&root)` absent -> `1.0`, no gap.
  - present `by`: `grade(h, root)` ->
    `Some(0)` -> `1.0` (no gap); `Some(g)` with `by[g]` present -> `by[g]` (any value, even 0 or negative); `Some(g)` absent -> push `GradeNotInTable{grade: g}`, `1.0`; `None` -> push `GradeUnknown`, `1.0`.
  (`enhance_as` applies only to the enhancement table and grade; the coefficient uses `h.skill`. Intent 「推論」.)
- W9 [source] `base = (A * coef) * enhance` (left to right), unrounded, kept for `predicted`.

### 4.4 Sources and kinds

A working list `kinds: Vec<(StepKind, Vec<CalcSource>)>` in first-appearance order; adding a source to a kind appends to its
vector (kind found by equality), else pushes a new kind. A helper `src(key, stacks, value, on_target)` builds
`CalcSource{key, skill: d.buff_skills.get(&key).copied(), stacks, value: round(value, 6), on_target}`: **the stored value is
rounded to 6 places, and every later sum uses the rounded value**. `largest_only: Vec<(StepKind, u32)>` records pairs.

- W10 [source] Effects on the attacker: for each `(key, stacks)` of `h.on_self` in slice order, for each param `p` of `d.buffs[key]` in order (absent key -> nothing), with `v = p.value * (stacks as f64)`:

| `p.effect` | kind | stored value before rounding |
|---|---|---|
| Attack | Atk | `v` |
| AttackFlat | Atk | `v / A` (division by `A`; `A = 0` gives inf or NaN, no panic) |
| Damage | Dmg | `v` |
| Final | Final | `v` |
| Bonus | Other | `v` |
| anything else (Unspecified, Taken, Reduction, Defence) | skipped | |

  `on_target = false`. If `p.largest_only`, push `(kind, key)` to `largest_only`.
- W11 [source] Effects on the target: for each `(key, stacks)` of `h.on_target`, each param, `v = p.value * stacks as f64`:

| `p.effect` | handling |
|---|---|
| Taken | kind Taken, stored `v` |
| Reduction | kind Reduction, stored `-v` (negative share; `-0.0` when `v == 0`) |
| Defence | **not a step source**: appended to `defence_by` as `src(key, stacks, v, true)` (signed), and `largest_only` is not consulted |
| anything else | skipped |

  `on_target = true`; for Taken/Reduction, `largest_only` pair pushed if `p.largest_only`.
- W12 [source] `kinds` is stably sorted by the kind's order (declaration order of `StepKind`: Atk < Dmg < Taken < Reduction < Final < SkillBonus < Measured < Crit < MultiStrike < Counter < Rapid < Break < Execute < Defence < Other). Only Atk, Dmg, Taken, Reduction, Final, Other can occur here, so the step order from this stage is **Atk, Dmg, Taken, Reduction, Final, Other** (only those present). Within a kind, sources keep insertion order.

### 4.5 One step per kind

For a kind with sources `S` (stored, rounded values `s.value`), let `one(s) := largest_only contains (kind, s.key)`,
`any := exists s in S: one(s)`.

```
total = ( Σ_{s in S, !one(s)} s.value  [left-to-right, additive start] )
      + ( fold over s in S, one(s): acc = f64::max(acc, s.value), starting from acc = 0.0 )
```

| kind | factor (before rounding) | `inferred` |
|---|---|---|
| Final | `Π_{all s in S} (1.0 + s.value)`, product from `1.0` in source order; `one` is **ignored** | `false` |
| Reduction | `f64::max(1.0 + total, 0.0)` | `any` |
| Atk, Dmg, Taken, Other | `1.0 + total` | `any` |

- W13 [source] Stored `factor = round(factor, 6)`; `sources` = the vector as built (rounded values).
- W14 「推論」 "Of those marked largest-only only the largest counts" is an assumption (code comment: "assumed, hence inferred"); this is why `inferred = any`. The `f64::max` fold starts at `0.0`, so a largest-only source with a negative value (every Reduction, since reduction values are stored negative) contributes `0.0`; see Suspicions S1. The sign of a zero partial sum can not change `1.0 + total`.
- W15 [source] `f64::max` ignores NaN operands (returns the other); for Reduction `max(NaN, 0.0) = 0.0`.

### 4.6 Skill bonus

- W16 [source] If `d.rules.skill_bonus[h.skill]` exists as `(factor, extended)` **and** `factor > 0.0`: `f = factor * extended` if `(h.flags & BREAK_EXTENDED != 0) && extended > 0.0`, else `f = factor`. Push `CalcStep{SkillBonus, factor: round(f, 6), inferred: true, sources: []}`. (Pushed after the kind steps.) `inferred: true` is 「推論」 for reason, [source] for value.

### 4.7 Measured case

- W17 [source] `measured_case(d, h)` (3.6) may return `(i, m)`. Then `ignores_defence = m.ignores_defence`; `sources = []` if `m.on_target == 0`, else `[src(m.on_target, 1, m.factor - 1.0, true)]` (skill looked up in `buff_skills`; value `round(m.factor - 1.0, 6)`); push `CalcStep{Measured, factor: round(m.factor, 6), inferred: true, sources}`; if `m.note` is `Some(n)` push `Note{n}` to `missing`; `own = Some((h.skill, i, m.factor))` (the **unrounded** factor). Otherwise `own = None`, `ignores_defence = false`.

### 4.8 Fixed-multiplier steps ("flagged")

- W18 [source] `flagged(on, kind, factor)` pushes `CalcStep{kind, factor, inferred: true, sources: []}` iff `on && factor > 0.0`. **`factor` is stored as given: not rounded.** In this order: Crit if `CRITICAL` with `rules.crit`; MultiStrike if `MULTI_HIT` with `rules.multi_hit`; Counter if `COUNTER` with `rules.counter`; Rapid if `RAPID` with `rules.rapid`; **Break** if `ON_BROKEN` (not `BREAK`) with `rules.on_broken`. A rule value `0.0` (not given) or NaN -> no step. `inferred: true`: 「推論」 (fitted multipliers).

### 4.9 Defence step

- W19 [source] `by = Σ defence_by[i].value` (rounded stored values, in order; additive start; empty -> zero). `adj = (1.0 + by)` then `f64::max(adj, 0.0)`. `defence_in = h.defence.map(|x| ((x as f64) * adj).round() as u64)` where `.round()` is `f64::round` (half away from zero) and `as u64` is the saturating cast (NaN -> 0, negative -> 0, too large -> `u64::MAX`). `def = defence_factor(d, defence_in)` (3.4).
- W20 [source] Cases on `(def, execute || ignores_defence)`:
  - `(Some(_), true)`: no step (the hit ignores defence; `defence_by` sources are dropped).
  - `(Some(f), false)`: push `CalcStep{Defence, factor: round(f, 6), inferred: true, sources: defence_by}` (the sources in order; moved).
  - `(None, true)` and `d.defence > 0.0`: push, through `flagged`, `CalcStep{Execute, factor: round(1.0 / d.defence, 6), inferred: true, sources: []}` (pushed only if that factor is `> 0.0`, i.e. unless `1/d.defence` rounds to 0 or is NaN).
  - everything else (`(None, false)`, or `(None, true)` with `d.defence <= 0.0` or NaN): no step.
  Reason of the Execute step ("taken back out of the target's factor at the standard defence"): 「推論」; behaviour [source].
- W21 [source] The vector order of steps is therefore: kind steps (Atk, Dmg, Taken, Reduction, Final, Other), SkillBonus, Measured, Crit, MultiStrike, Counter, Rapid, Break, then at most one of Defence / Execute. (So `Other` precedes `SkillBonus`: the `StepKind` doc "in the order steps are listed" is not exactly true.)

### 4.10 Own-scale adjustment

- W22 [source] If `own` is `Some(o)` **and** `ignores_defence && !execute`: with `o.2` the scale (third element):
  - `def == Some(f)` with `f > 0.0` -> `o.2 = o.2 / f` (**unrounded** `f`);
  - `def == Some(f)` with `f <= 0.0` or NaN -> unchanged;
  - `def == None` -> `o.2 = o.2 * (factor of the first step of kind Execute in `steps`, else 1.0)` (the rounded one).
  Otherwise the scale stays `m.factor`. Intent ("its kind's factor sees the hit with the defence step it skipped") from the doc comment; mechanism [source]; the whole mechanism 「推論」 as to correctness.

### 4.11 Result

- W23 [source] `P = base * (Π_{steps in vector order} step.factor)` where the product is a left fold from `1.0` over the **stored** factors (rounded for table/skill/measured/defence/execute steps, raw for Crit/MultiStrike/Counter/Rapid/Break), computed first, then multiplied by `base` (not `base*f1*f2...`). `rest0 = if P > 0.0 { actual as f64 / P } else { 0.0 }` (NaN P -> 0.0).
- W24 [source] Returned `HitCalc{ attack: A (raw), coef: round(coef,6), enhance: round(enhance,6), base: round(base,2), steps, predicted: round(P,2), defence: def.and(h.defence), target: None, rest: round(rest0,4), variance: d.variance (raw), missing, own }`. `defence` is `Some(h.defence value)` (the **original**, not the adjusted) exactly when `def` is `Some` (even if the Defence step was omitted by execute/ignores-defence); `None` otherwise.

## 5. `set_targets(hits)`

Input element `(kind: u64, actual: u64, flags: u64, calc: Option<HitCalc>)`; elements with `calc == None` are untouched and
never contribute. Mutates `target` and `rest` of every `Some(calc)`.

### 5.1 Pooling `[source]`

For each element with `calc = Some(c)` where `c.predicted > 0.0` (the **rounded** `predicted`) and `sets_target(flags)`:

```
r     = actual as f64 / c.predicted
plain = r * (c.own.map_or(1.0, |o| o.2))
by_kind[kind].push(plain)
if c.defence.is_some():  with_defence.push(plain)
if c.own == Some((skill, case, _)):
    own_by_kind[(kind, skill, case)].push(r)
    if c.defence.is_some(): own_with_defence[(skill, case)].push(r)
```

Pools keep element order (irrelevant: see median). Hits with `KILLED` set, or `predicted <= 0`, or `calc == None` contribute nothing.

### 5.2 Median `[source]` (the threshold value is 「推論」)

`median(v)`: `None` if `v.len() < 5` (`TARGET_MIN_HITS`); else sort ascending with `f64::total_cmp`; `n` odd -> `v[n/2]`; `n` even -> `(v[n/2-1] + v[n/2]) / 2.0`. Applied to every pool, giving `by_kind`, `shared` (over `with_defence`), `own_by_kind`, `own_shared` (pools below 5 are absent).

### 5.3 Assignment `[source]`

For every element with `calc = Some(c)` (killed ones and `predicted <= 0` included):

```
kind_factor := by_kind[kind]  else (shared if c.defence.is_some() else None)
m = match c.own {
      Some((skill, case, _)) =>  own_by_kind[(kind, skill, case)]
                                 else (own_shared[(skill, case)] if c.defence.is_some() else None)
                                 else kind_factor,
      None => kind_factor }
c.target = m.map(|m| round(m, 4))
p        = c.predicted * c.target.unwrap_or(1.0)
c.rest   = if p > 0.0 { round(actual as f64 / p, 4) } else { 0.0 }
```

`rest` is thus recomputed from the **rounded** `predicted` and **rounded** `target` for every hit with a calc, overwriting the
value `work_out` set; `rest = 0.0` when `predicted` is `0.0` or the target rounds to 0. `variance`, `missing` etc. untouched.
Meaning of the factors ("median of actual/predicted over hits on that kind of monster... inferred"): 「推論」.

## 6. Determinism, panics, edge cases

- D1 [source] No hash-map iteration order reaches an output: `CalcData`/`Rules` maps are only looked up by key or iterated for `any`/`values` in `hits.rs` (membership only); `set_targets` uses `HashMap`s only for keyed lookup, and each pool is sorted before use (median of sorted values, the even case adds two sorted middle elements, commutative); `grade` sorts+dedups; `unknown_notes` sorts+dedups; `flag_notes` sorted. **Float-sum order does depend on input order**: source order follows the order of `h.on_self`/`h.on_target` and of `buffs[key]` params (Vec), all deterministic inputs. The contract's maps are `BTreeMap`.
- D2 [source] Panics: none reachable. No indexing without a guard (`v[n/2-1]` needs `n >= 5`; `on[0]` needs `len == 1`), shifts guarded by `bit < 64`, all float division unguarded (inf/NaN, no panic), `as u64` of float saturates, `u32 as f64` exact. No integer arithmetic that can overflow inside the module (`HitIn` carries `u64`s as given).
- D3 [source] Empty inputs: empty `on_self`/`on_target`/`fresh` fine; empty `hits` slice for `set_targets` is a no-op.
- D4 [source] `Iterator::sum::<f64>()` of an empty iterator is `-0.0` (verified with rustc 1.97; older compilers gave `+0.0`). No output is affected: every such sum is added to `1.0` (`1.0 + -0.0 == 1.0`) or compared. Keep the `1.0 + total` form and the `max` fold starting at `0.0`.
- D5 [source] NaN/inf inputs are not special-cased beyond the comparisons stated; where a comparison with NaN is false the "negative" branch is taken as stated in each rule.

## 7. Suspicions (describe, do not fix)

- S1 **Largest-only reductions never reduce.** Reduction source values are negative; the largest-only fold starts at `0.0` with `f64::max`, so their contribution is `0.0` while the step is still marked `inferred = true`. The same holds for any negative largest-only value in other kinds (an Atk/Dmg/Taken/Other with a negative param value counts as 0).
- S2 `Final` ignores `largest_only` and `inferred` is always `false`, although the loop recorded `(Final, key)` pairs.
- S3 Fixed-multiplier steps (Crit...Break) store the raw factor, all other steps store `round(.,6)`. Execute is rounded (`round(1/defence, 6)`).
- S4 Rounding is stacked: source values round to 6 places and are then summed; step factors round to 6 then multiply; `predicted` is rounded to 2 places and `set_targets` divides by that rounded value (hits with `predicted` below 0.005 become `0.0` and are excluded from medians); `rest` from `work_out` is overwritten in `set_targets` with a slightly different formula (rounded predicted, rounded target).
- S5 `own` scale adjustment uses the unrounded defence factor in one branch and the rounded Execute factor in the other.
- S6 `Fitted.jobs` is ignored: fitted multipliers apply to every dealer (known, commented).
- S7 `execute` suppresses the flag note on bit 5 only; the reason (an executing hit is not capped by HP) is 「推論」.
- S8 `defence` of `HitCalc` is `Some` whenever the curve could be evaluated, even when the Defence step is not in `steps` (execute / ignores defence). `defence_by` effect sources are then lost from the output.
- S9 `AttackFlat` divides by `A`; with attack 0 the value is inf or NaN (`base` is then 0 and `predicted` 0, `rest` 0, but a source with `inf` value can appear).
- S10 A `coef_by_flags` case with `flags == 0` matches every hit and shadows later cases and the table coefficient.
- S11 `on_self`/`on_target` "each key once" is a caller precondition, not enforced; duplicates would produce duplicate sources.
- S12 `measured_case`'s `on_target` test ignores stack count (a 0-stack entry counts as present); `fresh` is ignored when `on_target == 0`.
- S13 `StepKind` doc says "in the order steps are listed" but `Other` (last in the enum) is emitted before `SkillBonus`.
- S14 `HitCalc.target` doc says "kills left out", but a killed hit still receives a target and a `rest`; it only does not contribute to the pool.
- S15 Notes with flag bit `>= 64` are stored and can never fire.
- S16 `kind` keys in `set_targets` are caller-defined (hits.rs sets bit 63 for NPC kinds) and are not interpreted.

## 8. Refactor ideas (NOT to be applied now)

- Replace `own: Option<(u32, usize, f64)>` with a small struct; replace the `(u64,u64,u64,Option<HitCalc>)` tuple input of `set_targets` with a struct.
- Make fixed-multiplier steps round like the others; store `Option` for the "unknown" cases instead of `0.0` sentinel values (`crit == 0.0`, `factor == 0.0`).
- Make largest-only handling explicit per kind (and fix S1) once evidence exists; read `Fitted.jobs`.
- Keep the contract maps `BTreeMap` in `CalcData` to remove all doubt about iteration order.
- Split "parse the contract" from "compute"; give `work_out` a result enum with the reason for `None`.
- One rounding helper with documented tie rules; compute `rest` once, in one place.
- Test the median and pools as their own function.

## 9. Test vectors (hand-worked; confirmed against the old code in a scratch crate outside the repo)

Fixtures. **F0**: `coefs{1:[2.0]}`, `variance 0.1`, `defence 0.0`, `level_cap 0`, everything else empty. Input default: skill 1,
flags 0, attack `Some(1000)`, defence `None`, empty grades/slots/on_self/on_target/fresh. **FD** = F0 plus `level_cap 60`,
`armor_scale{60: 1000.0}`, `defence 0.5`. `HitCalc` is written `attack/coef/enhance/base/predicted/defence/target/rest`,
`variance` is `0.1`, `target` is `None` after `work_out` unless said, `own` is `None` unless said, `steps` and `missing` empty
unless said. Floats are Rust `{:?}` shortest round-trip.

| # | Fixture and input | Output |
|---|---|---|
| T1 | F0, actual 2000 | `1000.0 / 2.0 / 1.0 / 2000.0 / predicted 2000.0 / def None / rest 1.0` |
| T2 | F0, attack `None`; or skill 9 (no coefs); or `coefs{1:[0.0]}`; or `coefs{1:[]}` | `None` each |
| T3 | F0 with `coefs{1:[2.0,3.0]}`, actual 2000 | as T1 with `coef 2.0`, `missing = [ManyCoefs]` |
| T4 | F0 + `buffs{10:[Attack 0.25]}`, `buff_skills{10:77}`, `on_self[(10,2)]`, actual 3000 | step `Atk factor 1.5 inferred false sources[(key10, skill Some(77), stacks 2, value 0.5, on_target false)]`; `predicted 3000.0`, `rest 1.0` |
| T5 | T4 + `buffs{11:[AttackFlat 300.0]}`, `on_self[(10,2),(11,1)]`, actual 3000 | one `Atk` step, sources 0.5 and 0.3 (`300*1/1000`), `factor 1.8`; `predicted 3600.0`; `rest 0.8333` |
| T6 | F0 + `buffs{20:[Damage 0.1 largest],21:[Damage 0.3 largest],22:[Damage 0.2]}`, `on_self[(20,1),(21,1),(22,1)]`, actual 3000 | step `Dmg factor 1.5` (non-largest 0.2, plus largest `max(0, 0.1, 0.3) = 0.3`, total 0.5), **`inferred true`**, sources in order 0.1, 0.3, 0.2; `predicted 3000.0`; `rest 1.0` |
| T7 | F0 + `buffs{30:[Reduction 0.2 largest]}`, `on_target[(30,1)]`, actual 2000 | step `Reduction factor 1.0 inferred true`, source `(30, None, 1, -0.2, on_target true)`; `predicted 2000.0`; `rest 1.0` (S1) |
| T8 | F0 + `buffs{31:[Reduction 0.2], 32:[Reduction 1.5], 33:[Taken 0.1]}`. (a) `on_target[(31,1)]`, actual 1600; (b) `[(32,1)]`, actual 0; (c) `[(33,2),(31,1)]`, actual 2000 | (a) `Reduction factor 0.8 inferred false`, `predicted 1600.0`, `rest 1.0`. (b) `Reduction factor 0.0`, source value `-1.5`, `predicted 0.0`, `rest 0.0`. (c) steps `[Taken 1.2 (source value 0.2, stacks 2), Reduction 0.8]`, `predicted 1920.0`, `rest 1.0417` |
| T9 | F0 + `buffs{40:[Final 0.1], 41:[Final 0.2 largest, Bonus 0.05]}`, `on_self[(40,1),(41,1)]`, actual 3000 | steps `[Final factor 1.32 inferred false (sources 0.1, 0.2; largest-only ignored), Other factor 1.05 inferred false (source key 41, 0.05)]`; `predicted 2772.0`; `rest 1.0823` |
| T10 | FD, defence `Some(1000)`, actual 1000 | `k = 1000*0.5/0.5 = 1000`; step `Defence factor 0.5 inferred true sources []`; `predicted 1000.0`; `defence Some(1000)`; `rest 1.0`. With defence `None`: no step, `defence None`, `predicted 2000.0`, `rest 0.5` |
| T11 | FD + `buffs{50:[Defence -0.5]}`, `on_target[(50,1)]`, defence `Some(1000)`, actual 1000 | defence input `1000*(1-0.5)=500`; factor `1000/1500 -> 0.666667`; step `Defence 0.666667` with source `(50, None, 1, -0.5, true)`; `predicted 1333.33` (2000*0.666667=1333.334); `defence Some(1000)`; `rest 0.75` |
| T12 | FD + `ignores_defence_on_kill{1}`, flags `KILLED`, actual 2000. (a) defence `Some(1000)`; (b) defence `None` | (a) no step, `defence Some(1000)`, `predicted 2000.0`, `rest 1.0`. (b) step `Execute factor 2.0 inferred true` (`1/0.5`), `predicted 4000.0`, `defence None`, `rest 0.5` |
| T13 | F0 + `enhance{1:{1:1.1, 2:1.2}}`, actual 2000. grades `{1:2}`; `{1:0}`; `{1:3}`; none; slots `{1:"a",2:"a"}` with grades `{2:2}`; slots `{1,2,3:"a"}` with grades `{2:2,3:1}` | `enhance 1.2, base 2400.0`; `1.0`; `1.0 + missing [GradeNotInTable{grade 3}]`; `1.0 + [GradeUnknown]`; `1.2` (skill 1 has no grade of its own; skill 2 on the same button has 2); `1.0 + [GradeUnknown]` (grades `{2:2,3:1}`, skills 1, 2, 3 all on button "a": two distinct grades). With `enhance_as{5:1}`, `coefs{5:[2.0]}`, skill 5, grades `{1:1}`: `enhance 1.1`, `base 2200.0`, `rest 0.9091` |
| T14 | F0 + rules `crit 1.2345678, multi_hit 1.3, counter 1.1, rapid 0.0, on_broken 1.5`, flags `CRITICAL\|MULTI_HIT\|COUNTER\|RAPID\|ON_BROKEN`, actual 5000 | steps `[Crit 1.2345678 (unrounded), MultiStrike 1.3, Counter 1.1, Break 1.5]` all `inferred true`; `predicted 5296.3`; `rest 0.9441` |
| T15 | F0 + `skill_bonus{1:(1.5,2.0)}`. (a) flags 0, actual 3000; (b) `BREAK_EXTENDED`, actual 6000; (c) bonus `(0.0,2.0)`, flags `BREAK_EXTENDED`, actual 6000 | (a) step `SkillBonus 1.5 inferred true`, `predicted 3000.0`, `rest 1.0`. (b) `SkillBonus 3.0`, `predicted 6000.0`. (c) no step, `predicted 2000.0`, `rest 3.0` |
| T16 | F0 + `coef_by_flags{1:[(CRITICAL\|POWERFUL, 4.0),(CRITICAL, 3.0)]}`, actual 0. flags `CRITICAL\|POWERFUL`; `CRITICAL`; 0 | `coef 4.0, base 4000.0`; `coef 3.0, base 3000.0`; `coef 2.0, base 2000.0` (table). `predicted` `4000.0`, `3000.0`, `2000.0`; `rest 0.0` each (actual is 0) |
| T17 | F0 + `skill_notes{1:CoefFromExplosion}`, `flag_notes[(1,SeasonModuleRateUnread),(5,KillingHitCappedByHp),(70,Unknown)]`, flags `KILLED\|ON_BROKEN`, actual 2000. (a) with `ignores_defence_on_kill{1}` (b) without | (a) `missing [Note CoefFromExplosion, Note SeasonModuleRateUnread]` (bit 5 suppressed, bit 70 never). (b) the same plus `Note KillingHitCappedByHp` (third). Note: in (a) no Execute step (`d.defence = 0`) |
| T18 | FD + `measured{1:[ A{factor 1.5, on_target 50, without_flags CRITICAL}, B{2.0, on_target 51, fresh, ignores_defence, note FactorSourceUnknown}, C{1.25, on_target 0} ]}`, defence `Some(1000)`, actual 1500. (a) `on_target[(50,1)]`; (b) same + flags `CRITICAL`; (c) `on_target[(51,1)]`, `fresh []`; (d) `on_target[(51,1)]`, `fresh [51]`; (e) as (d), defence `None` | (a) case 0: steps `[Measured 1.5 (source (50,None,1,0.5,true)), Defence 0.5]`, `predicted 1500.0`, `rest 1.0`, `own Some((1,0,1.5))`. (b) A excluded by `without_flags`, B not on target: case 2 `[Measured 1.25 sources [], Defence 0.5]`, `predicted 1250.0`, `rest 1.2`, `own Some((1,2,1.25))`. (c) same as (b) (B needs fresh). (d) case 1: steps `[Measured 2.0 (source (51,None,1,1.0,true))]` (ignores defence, no Defence step), `missing [Note FactorSourceUnknown]`, `predicted 4000.0`, `defence Some(1000)`, `rest 0.375`, `own Some((1,1,4.0))` (scale `2.0 / 0.5`). (e) steps `[Measured 2.0, Execute 2.0]`, `predicted 8000.0`, `defence None`, `rest 0.1875`, `own Some((1,1,4.0))` (`2.0 * 2.0`) |
| T19 | `round`, `tags` | `round(0.125,2)=0.13`, `round(-0.125,2)=-0.13`, `round(2.5e-7,6)=0.0`, `round(-1e-9,6)=-0.0` (bits `0x8000000000000000`), `round(1e308,6)=inf`, `round(NaN,2)=NaN`, `round(2.5,0)=3.0`, `round(1234.5,-2)=1200.0`. `tags(CRITICAL\|SKILL_BREAK\|KILLED\|ice\|bleed\|1<<6\|1<<12\|1<<13) = ["crit","break","killed","bleed","ice"]`; `tags(0) = []` |
| T20 | `set_targets`, all hits kind 1, `predicted 100.0`, no defence, no own, actual `90,110,100,120,80`, plus a kind-1 killed hit (actual 1000) and a kind-2 hit (actual 100, defence `Some(5)`) and a kind-2 hit with `predicted 0.0`, plus a `calc None` entry | pool of 5: `[0.8,0.9,1.0,1.1,1.2]` -> median `1.0`; every kind-1 hit incl. the killed one: `target Some(1.0)`, `rest` = actual/100: `0.9,1.1,1.0,1.2,0.8` and `10.0` for the killed one. Kind 2: pool of 1 (and `with_defence` of 1) < 5 -> `target None`, `rest 1.0` (`100/100`); the `predicted 0.0` one: `target None, rest 0.0`; the `None` entry stays `None` |
| T21 | `set_targets`: six hits of six different kinds (10..15), `predicted 100.0`, defence `Some(1)`, actual `100,120,110,90,100,300`; plus kind 98 (defence `Some(1)`, actual 200) and kind 99 (no defence, actual 200) | each own kind pool has 1 hit -> falls to `shared` = median of the 7 values `[0.9,1.0,1.0,1.1,1.2,2.0,3.0]` = `1.1`: kinds 10..15 and 98 get `target Some(1.1)`; rests `0.9091, 1.0909, 1.0, 0.8182, 0.9091, 2.7273` and kind 98 `1.8182`. Kind 99 has no defence: `target None`, `rest 2.0` (the hit of kind 99 also does not count as defence-known) |
| T22 | `set_targets` even median: six kind-1 hits, `predicted 100.0`, actual `100..105` | median `(1.02 + 1.03)/2`, `target Some(1.025)` |
| T23 | `set_targets` with own: five kind-1 hits `predicted 100.0` actual 100, no own; five kind-1 hits actual 200 with `own (7,0,2.0)`; two kind-1 hits actual 300 with `own (7,1,3.0)` (all `predicted 100.0`, no defence) | plain pool: five `1.0`, five `2.0*2.0 = 4.0`, two `3.0*3.0 = 9.0` (12 values, median `(4.0+4.0)/2 = 4.0`) -> plain hits `target 4.0, rest 0.25`; the first own group: own pool five `2.0` -> `target 2.0, rest 1.0`; the second own group (2 < 5, no defence) falls back to the kind factor `4.0`: `rest 0.75` |
| T24 | notes | `from_v1(0)=None`; `from_v1(1)=Some(FactorSourceUnknown)`; `from_v1(6)=Some(KillingHitCappedByHp)`; `from_v1(7)=from_v1(-1)=from_v1(100)=Some(Unknown)`. `unknown_notes` of `skill_note{1:9,2:3,3:9}`, `flag_note{4:12,5:0,6:-3}`, `measured{1:[note 99, note 8]}` = `[-3, 8, 9, 12, 99]`. `Rules::from` of the same: `skill_notes{1:Unknown, 2:EnhanceFromBaseSkill, 3:Unknown}`, `flag_notes [(4,Unknown),(6,Unknown)]` (key 5 value 0 dropped), measured cases `note Some(Unknown)` x2, `factor 0.0` |
