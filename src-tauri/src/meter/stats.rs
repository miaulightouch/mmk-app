//! Aggregate a source-time selection after hit replacement. The query uses the
//! same accumulator incrementally so it never needs to retain decoded rows.
use super::query::{Row, decimal};
use mmk_proto::v1::{
    EntityAction, EntityKind, Hit, HitFlag, HitSourceKind, PartyRoster, fact::Body,
    party_roster::Change,
};
use serde::{Serialize, Serializer};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

/// Requires a known, nonzero duration supplied by the caller.
pub fn dps(damage: u128, ns: Option<u64>) -> Option<f64> {
    ns.filter(|&v| v > 0)
        .map(|duration| damage as f64 * 1e9 / duration as f64)
}

fn amount<S: Serializer>(n: &Option<u128>, serializer: S) -> Result<S::Ok, S::Error> {
    match n {
        Some(v) => serializer.collect_str(v),
        None => serializer.serialize_none(),
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    #[serde(serialize_with = "amount")]
    pub damage: Option<u128>,
    #[serde(serialize_with = "amount")]
    pub estimated_damage: Option<u128>,
    #[serde(serialize_with = "amount")]
    pub shield_absorbed: Option<u128>,
    pub hits: u32,
    pub casts: u32,
    pub share: Option<f64>,
    pub dps: Option<f64>,
    pub critical: Option<f64>,
    pub combo: Option<f64>,
    pub follow_up: Option<f64>,
    pub strong: Option<f64>,
    pub rapid: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStats {
    #[serde(with = "decimal")]
    pub instance_id: u64,
    #[serde(flatten)]
    pub metrics: Metrics,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionStats {
    #[serde(with = "decimal")]
    pub instance_id: u64,
    pub owner_instance_id: Option<String>,
    #[serde(flatten)]
    pub metrics: Metrics,
    pub party: Option<Metrics>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enhancement_level: Option<u32>,
    #[serde(with = "decimal")]
    pub instance_id: u64,
    #[serde(with = "decimal")]
    pub skill_id: u64,
    #[serde(flatten)]
    pub metrics: Metrics,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stats {
    #[serde(flatten)]
    pub total: Metrics,
    pub unattributed: Metrics,
    pub companions: Vec<CompanionStats>,
    pub players: Vec<PlayerStats>,
    pub skills: Vec<SkillStats>,
    pub ranking: Option<Vec<PlayerStats>>,
}

impl Stats {
    // The source clock can advance without changing the cached damage totals.
    pub(super) fn update_duration(&mut self, ns: u64) {
        let update = |metrics: &mut Metrics| {
            metrics.dps = metrics.damage.and_then(|d| dps(d, Some(ns)));
        };
        update(&mut self.total);
        update(&mut self.unattributed);
        for player in self
            .players
            .iter_mut()
            .chain(self.ranking.iter_mut().flatten())
        {
            update(&mut player.metrics);
        }
        for companion in &mut self.companions {
            update(&mut companion.metrics);
            if let Some(party) = &mut companion.party {
                update(party);
            }
        }
        for skill in &mut self.skills {
            update(&mut skill.metrics);
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Flags {
    critical: Option<bool>,
    critical_positive_only: bool,
    combo: Option<bool>,
    follow_up: Option<bool>,
    strong: Option<bool>,
}

impl From<&Hit> for Flags {
    fn from(hit: &Hit) -> Self {
        // Repeated flags carry positive observations only. An absent flag
        // cannot distinguish a confirmed negative from missing evidence.
        Self {
            critical_positive_only: true,
            critical: hit
                .flags
                .contains(&(HitFlag::Critical as i32))
                .then_some(true),
            ..Self::default()
        }
    }
}

#[derive(Default)]
struct Rate {
    positives: u32,
    samples: u32,
}
impl Rate {
    fn record(&mut self, value: Option<bool>) {
        if let Some(yes) = value {
            self.positives += u32::from(yes);
            self.samples += 1;
        }
    }
    fn ratio(self) -> Option<f64> {
        (self.samples > 0).then(|| f64::from(self.positives) / f64::from(self.samples))
    }
}

#[derive(Default)]
struct Counts {
    damage: Option<u128>,
    estimated_damage: Option<u128>,
    shield_absorbed: Option<u128>,
    hits: u32,
    casts: u32,
    critical: Rate,
    critical_positive_only: bool,
    combo: Rate,
    follow_up: Rate,
    strong: Rate,
    rapid: Rate,
}

impl Counts {
    fn record(&mut self, damage: u64, hit: &Hit, flags: Flags) {
        self.hits += 1;
        *self.damage.get_or_insert(0) += u128::from(damage);
        if hit.estimated {
            *self.estimated_damage.get_or_insert(0) += u128::from(damage);
        }
        if let Some(shield) = hit.shield_absorbed {
            *self.shield_absorbed.get_or_insert(0) += u128::from(shield);
        }
        if let Some(observed) = hit.observed_flags {
            self.critical.record(Some(observed.critical));
            self.strong.record(Some(observed.strong));
            self.rapid.record(Some(observed.rapid));
            return;
        }
        self.critical_positive_only |= flags.critical_positive_only;
        self.critical.record(flags.critical);
        self.combo.record(flags.combo);
        self.follow_up.record(flags.follow_up);
        self.strong.record(flags.strong);
    }
    fn metrics(self, total: Option<u128>, duration: Option<u64>) -> Metrics {
        // All three observed rates share the full hit count. A partially
        // upgraded history must not report rates from just its known subset.
        let partial = self.rapid.samples != 0 && self.rapid.samples < self.hits;
        let damage = self.damage;
        Metrics {
            damage,
            estimated_damage: self.estimated_damage,
            shield_absorbed: self.shield_absorbed,
            hits: self.hits,
            casts: self.casts,
            share: damage
                .zip(total.filter(|&v| v > 0))
                .map(|(d, t)| d as f64 / t as f64),
            dps: damage.and_then(|d| dps(d, duration)),
            // With positive-only reporting, selecting just the flagged
            // samples would always yield 100%, even with unknown hits.
            critical: if partial
                || (self.critical_positive_only && self.critical.samples < self.hits)
            {
                None
            } else {
                self.critical.ratio()
            },
            combo: self.combo.ratio(),
            follow_up: self.follow_up.ratio(),
            strong: if partial { None } else { self.strong.ratio() },
            rapid: if partial { None } else { self.rapid.ratio() },
        }
    }
}

// All casts feed the activity query, including non-player casts. Only casts
// from a known player at cast time can accompany that player's damage.
#[derive(Default)]
struct CastCounts {
    all: u32,
    player: u32,
}

#[derive(Default)]
struct SkillCounts {
    counts: Counts,
    enhancement_level: Option<u32>,
}

#[derive(Default)]
pub(super) struct Accumulator {
    names: BTreeMap<u64, String>,
    total: Counts,
    unattributed: Counts,
    companions: BTreeMap<(u64, Option<u64>), (Counts, Option<Counts>)>,
    players: BTreeMap<u64, Counts>,
    party: Option<BTreeMap<u64, Counts>>,
    skills: BTreeMap<(u64, u64), SkillCounts>,
    casts: BTreeMap<(u64, u64), CastCounts>,
}

impl Accumulator {
    pub(super) fn casts(&self) -> u32 {
        self.total.casts
    }

    pub(super) fn player_casts(&self) -> impl Iterator<Item = (u64, u32)> {
        self.players
            .iter()
            .filter(|(_, p)| p.casts > 0)
            .map(|(&id, p)| (id, p.casts))
    }

    pub(super) fn skill_casts(&self) -> impl Iterator<Item = ((u64, u64), u32)> {
        self.casts.iter().map(|(&key, c)| (key, c.all))
    }

    fn hit(
        &mut self,
        hit: &Hit,
        actor: Option<u64>,
        member: Option<bool>,
        flags: Flags,
        context: &Context,
    ) {
        let Some(damage) = super::hits::counted_damage(hit) else {
            return;
        };
        self.total.record(damage, hit, flags);
        let Some(id) = actor else {
            self.unattributed.record(damage, hit, flags);
            return;
        };
        self.players
            .entry(id)
            .or_default()
            .record(damage, hit, flags);
        if let Some(yes) = member {
            let party = self.party.get_or_insert_default();
            if yes {
                party.entry(id).or_default().record(damage, hit, flags);
            }
        }
        if hit.source_kind() == HitSourceKind::Skill
            && let Some(skill) = hit.source_id
        {
            if let Some(name) = &hit.candidate_name {
                self.names.entry(skill).or_insert_with(|| name.clone());
            }
            let row = self.skills.entry((id, skill)).or_default();
            // Companion damage can share an owner's skill row. Only the
            // original attacker can supply a level, even after reattribution.
            let level = hit
                .attacker_instance_id
                .and_then(|attacker| context.enhancement(attacker, skill));
            if row.counts.hits == 0 {
                row.enhancement_level = level;
            } else if row.enhancement_level != level {
                row.enhancement_level = None;
            }
            row.counts.record(damage, hit, flags);
        }
    }

    pub(super) fn observe(
        &mut self,
        body: &Option<Body>,
        context: &Context,
        party: Option<&[u64]>,
    ) {
        let member = |id| {
            party
                .map(|ids| ids.contains(&id))
                .or_else(|| context.member(id))
        };
        match body {
            Some(Body::Hit(hit)) => {
                let actor = hit.attacker_instance_id.and_then(|id| context.credit(id));
                let party_member = actor.and_then(|id| {
                    party
                        .map(|ids| ids.contains(&id))
                        .or_else(|| context.hit_member(hit))
                });
                if let Some(id) = hit.attacker_instance_id
                    && context.owners.contains_key(&id)
                    && let Some(damage) = super::hits::counted_damage(hit)
                {
                    let (all, team) = self.companions.entry((id, actor)).or_default();
                    all.record(damage, hit, hit.into());
                    if party_member == Some(true) {
                        team.get_or_insert_default().record(damage, hit, hit.into());
                    }
                }
                self.hit(hit, actor, party_member, hit.into(), context);
            }
            Some(Body::SkillCast(c)) => {
                self.total.casts += 1;
                let id = c.caster_instance_id;
                let casts = self.casts.entry((id, c.skill_id)).or_default();
                casts.all += 1;
                if context.player(id) {
                    self.players.entry(id).or_default().casts += 1;
                    casts.player += 1;
                    if member(id) == Some(true) {
                        self.party
                            .get_or_insert_default()
                            .entry(id)
                            .or_default()
                            .casts += 1;
                    }
                } else {
                    self.unattributed.casts += 1;
                }
            }
            _ => {}
        }
    }

    pub(super) fn finish(self, duration: Option<u64>) -> Stats {
        let total = self.total.damage;
        let by_player = |counts: BTreeMap<u64, Counts>, denominator| {
            let mut players = counts
                .into_iter()
                .filter(|(_, c)| c.hits != 0)
                .map(|(instance_id, c)| PlayerStats {
                    instance_id,
                    metrics: c.metrics(denominator, duration),
                })
                .collect::<Vec<_>>();
            players.sort_by_key(|p| Reverse(p.metrics.damage));
            players
        };
        let mut skills = self
            .skills
            .into_iter()
            .map(|((instance_id, skill_id), row)| {
                let mut c = row.counts;
                c.casts = self
                    .casts
                    .get(&(instance_id, skill_id))
                    .map_or(0, |c| c.player);
                SkillStats {
                    skill_name: self.names.get(&skill_id).cloned(),
                    enhancement_level: row.enhancement_level,
                    instance_id,
                    skill_id,
                    metrics: c.metrics(total, duration),
                }
            })
            .collect::<Vec<_>>();
        skills.sort_by_key(|s| Reverse(s.metrics.damage));
        Stats {
            total: self.total.metrics(total, duration),
            unattributed: self.unattributed.metrics(total, duration),
            companions: self
                .companions
                .into_iter()
                .map(|((instance_id, owner), (all, team))| CompanionStats {
                    instance_id,
                    owner_instance_id: owner.map(|v| v.to_string()),
                    metrics: all.metrics(total, duration),
                    party: team.map(|t| t.metrics(total, duration)),
                })
                .collect(),
            players: by_player(self.players, total),
            skills,
            ranking: self.party.map(|counts| {
                let damage = counts.values().filter_map(|c| c.damage).sum();
                by_player(counts, Some(damage))
            }),
        }
    }
}

#[derive(Default)]
struct Roster {
    local: String,
    members: HashSet<String>,
}

// A later confirmation may update only the exact unresolved appearance.
// Index by row location, never by a reusable object or character name.
#[derive(Clone)]
pub(super) struct Confirmation {
    owner: u64,
    character: Option<String>,
}

pub(super) fn confirmations(
    rows: impl Iterator<Item = (u64, Option<Body>)>,
) -> BTreeMap<u64, Confirmation> {
    let mut players = BTreeMap::new();
    let mut pending: BTreeMap<u64, (Vec<u64>, EntityKind)> = BTreeMap::new();
    let mut resolved = BTreeMap::new();
    for (loc, body) in rows {
        match body {
            Some(Body::Zone(_)) => {
                players.clear();
                pending.clear();
            }
            Some(Body::Entity(e)) if e.instance_id != 0 => {
                let id = e.instance_id;
                let before = pending.remove(&id);
                players.remove(&id);
                if e.action() != EntityAction::Upsert {
                    continue;
                }
                match e.kind() {
                    EntityKind::Player => {
                        players.insert(id, e.character_id.filter(|k| !k.is_empty()));
                    }
                    kind @ (EntityKind::Pet | EntityKind::Companion) => {
                        if let Some(owner) = e.owner_instance_id {
                            if let Some((appearances, prior)) = before
                                && prior == kind
                                && let Some(character) = players.get(&owner)
                            {
                                for initial in appearances {
                                    resolved.insert(
                                        initial,
                                        Confirmation {
                                            owner,
                                            character: character.clone(),
                                        },
                                    );
                                }
                            }
                        } else {
                            let mut appearances = before
                                .filter(|(_, prior)| *prior == kind)
                                .map(|(rows, _)| rows)
                                .unwrap_or_default();
                            appearances.push(loc);
                            pending.insert(id, (appearances, kind));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    resolved
}

enum Ownership {
    Unknown,
    Known(u64),
    Later(Confirmation),
}

#[derive(Default)]
pub(crate) struct Context {
    owners: BTreeMap<u64, Ownership>,
    players: BTreeMap<u64, Option<String>>,
    appearances: BTreeMap<String, usize>,
    pub(super) local: HashSet<u64>,
    // Valid only while the same unique local instance remains active.
    enhancements: BTreeMap<u64, u32>,
    zone: Option<u64>,
    roster: Option<Roster>,
}

impl Context {
    pub(super) fn player(&self, id: u64) -> bool {
        self.players.contains_key(&id)
    }

    pub(super) fn credit(&self, id: u64) -> Option<u64> {
        if self.player(id) {
            return Some(id);
        }
        match self.owners.get(&id)? {
            Ownership::Later(c) => Some(c.owner),
            Ownership::Known(owner) if self.player(*owner) => Some(*owner),
            _ => None,
        }
    }

    pub(super) fn hit_member(&self, hit: &Hit) -> Option<bool> {
        let id = hit.attacker_instance_id?;
        let owner = self.credit(id)?;
        if self.player(owner) {
            return self.member(owner);
        }
        let Ownership::Later(c) = self.owners.get(&id)? else {
            return None;
        };
        let key = c.character.as_ref()?;
        let roster = self.roster.as_ref()?;
        if self.appearances.contains_key(key) || roster.local != self.local_character()? {
            return None;
        }
        Some(roster.members.contains(key))
    }

    fn character(&self, id: u64) -> Option<&str> {
        let key = self.players.get(&id)?.as_deref()?;
        (self.appearances.get(key) == Some(&1)).then_some(key)
    }

    fn local_character(&self) -> Option<&str> {
        if self.local.len() != 1 {
            return None;
        }
        self.character(*self.local.iter().next()?)
    }

    pub(super) fn member(&self, id: u64) -> Option<bool> {
        let roster = self.roster.as_ref()?;
        if roster.local != self.local_character()? {
            return None;
        }
        Some(roster.members.contains(self.character(id)?))
    }

    fn roster_change(&mut self, change: &PartyRoster) {
        if self.zone != Some(change.zone_generation)
            || change.local_character_id.is_empty()
            || self
                .local_character()
                .is_some_and(|current| current != change.local_character_id)
        {
            self.roster = None;
            return;
        }
        let local = &change.local_character_id;
        // A delta cannot establish a roster, including after invalidation.
        let previous = self.roster.take().filter(|r| r.local == *local);
        let next = match &change.change {
            Some(Change::Snapshot(s)) => Some(Roster {
                local: local.clone(),
                members: s.character_ids.iter().cloned().collect(),
            }),
            Some(Change::Added(key)) => previous.map(|mut r| {
                r.members.insert(key.clone());
                r
            }),
            Some(Change::Removed(key)) => previous.map(|mut r| {
                r.members.remove(key);
                r
            }),
            _ => None,
        };
        self.roster = next.filter(|r| {
            !r.members.contains("") && (r.members.is_empty() || r.members.contains(local))
        });
    }

    pub(crate) fn enhancement(&self, actor: u64, skill: u64) -> Option<u32> {
        if self.local.len() != 1 || !self.local.contains(&actor) {
            return None;
        }
        self.enhancements.get(&skill).copied()
    }

    pub(crate) fn has_enhancements(&self) -> bool {
        !self.enhancements.is_empty()
    }

    pub(crate) fn has_roster(&self) -> bool {
        self.roster.is_some()
    }

    pub(crate) fn update(&mut self, body: &Option<Body>, scoped: bool) {
        self.update_confirmed(body, scoped, None);
    }

    pub(super) fn update_confirmed(
        &mut self,
        body: &Option<Body>,
        scoped: bool,
        confirmation: Option<&Confirmation>,
    ) {
        if !scoped {
            // A real query never links membership across an unknown or
            // conflicting region. Player activity remains independently usable.
            self.roster = None;
            self.zone = None;
            self.enhancements.clear();
        }
        match body {
            Some(Body::Zone(z)) => {
                *self = Self::default();
                self.zone = (scoped && z.zone_generation != 0).then_some(z.zone_generation);
            }
            Some(Body::PartyRoster(r)) if scoped => self.roster_change(r),
            Some(Body::SkillEnhancement(e))
                if scoped
                    && e.skill_id != 0
                    && self.local.len() == 1
                    && self.local.contains(&e.character_instance_id) =>
            {
                self.enhancements.insert(e.skill_id, e.level);
            }
            Some(Body::Entity(e)) if e.instance_id != 0 => {
                let id = e.instance_id;
                self.owners.remove(&id);
                if e.action() == EntityAction::Upsert
                    && matches!(e.kind(), EntityKind::Pet | EntityKind::Companion)
                {
                    let owner = match (e.owner_instance_id, confirmation) {
                        (Some(v), _) if v != id && v != 0 => Ownership::Known(v),
                        (None, Some(c)) => Ownership::Later(c.clone()),
                        _ => Ownership::Unknown,
                    };
                    self.owners.insert(id, owner);
                }
                let was_local = self.local.remove(&id);
                if let Some(Some(key)) = self.players.remove(&id) {
                    let n = self.appearances.get_mut(&key).unwrap();
                    *n -= 1;
                    if *n == 0 {
                        self.appearances.remove(&key);
                    }
                }
                if e.action() == EntityAction::Upsert && e.kind() == EntityKind::Player {
                    let key = e.character_id.clone().filter(|s| !s.is_empty());
                    if let Some(k) = &key {
                        *self.appearances.entry(k.clone()).or_default() += 1;
                    }
                    self.players.insert(id, key);
                    if scoped && e.is_local == Some(true) {
                        self.local.insert(id);
                    }
                }
                if was_local != self.local.contains(&id) {
                    self.enhancements.clear();
                }
                if (was_local || self.local.contains(&id))
                    && self
                        .roster
                        .as_ref()
                        .is_some_and(|r| Some(r.local.as_str()) != self.local_character())
                {
                    self.roster = None;
                }
            }
            _ => {}
        }
    }
}

/// Rows from a single reconciled source in time order, including any entity
/// context. A caller may supply confirmed member instances and a duration.
pub fn summarize(rows: &[Row], party: Option<&[u64]>, duration_ns: Option<u64>) -> Stats {
    let mut stats = Accumulator::default();
    let mut context = Context::default();
    let late = confirmations(
        rows.iter()
            .enumerate()
            .map(|(i, row)| (i as u64, row.body.clone())),
    );
    for (i, row) in rows.iter().enumerate() {
        // Rows share one source. Only the caller supplies party membership.
        if !matches!(row.body, Some(Body::PartyRoster(_))) {
            context.update_confirmed(&row.body, true, late.get(&(i as u64)));
        }
        stats.observe(&row.body, &context, party);
    }
    stats.finish(duration_ns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmk_proto::v1::{self, HitFlag};

    #[test]
    fn dps_uses_selected_source_duration() {
        assert_eq!(dps(100, Some(5_000_000_000)), Some(20.0));
        assert_eq!(dps(0, Some(1)), Some(0.0));
        assert_eq!(dps(100, Some(0)), None);
        assert_eq!(dps(100, None), None);
    }

    fn row(body: Body) -> Row {
        Row {
            ts_ns: 1,
            ingest_order: 1,
            body: Some(body),
        }
    }
    fn actor(id: u64) -> Row {
        row(Body::Entity(v1::Entity {
            action: EntityAction::Upsert as i32,
            kind: EntityKind::Player as i32,
            instance_id: id,
            ..Default::default()
        }))
    }
    fn hit(id: u64, amount: u64) -> Hit {
        Hit {
            hit_id: id,
            revision: 1,
            countable: true,
            attacker_instance_id: Some(id),
            damage: Some(amount),
            source_kind: HitSourceKind::Skill as i32,
            source_id: Some(9),
            ..Default::default()
        }
    }

    #[test]
    fn enhancement_survives_a_refresh_of_the_same_local_instance() {
        let local = || {
            row(Body::Entity(v1::Entity {
                instance_id: 1,
                action: EntityAction::Upsert as i32,
                kind: EntityKind::Player as i32,
                is_local: Some(true),
                ..Default::default()
            }))
        };
        let rows = [
            local(),
            row(Body::SkillEnhancement(v1::SkillEnhancement {
                character_instance_id: 1,
                skill_id: 9,
                level: 3,
            })),
            local(),
            row(Body::Hit(hit(1, 10))),
        ];
        assert_eq!(
            summarize(&rows, None, None).skills[0].enhancement_level,
            Some(3)
        );
    }

    #[test]
    fn companion_is_a_subset_of_owner_damage() {
        let companion = row(Body::Entity(v1::Entity {
            action: EntityAction::Upsert as i32,
            kind: EntityKind::Pet as i32,
            instance_id: 2,
            owner_instance_id: Some(1),
            ..Default::default()
        }));
        let stats = summarize(
            &[
                actor(1),
                companion,
                row(Body::Hit(hit(1, 100))),
                row(Body::Hit(hit(2, 20))),
            ],
            Some(&[1]),
            Some(1),
        );
        assert_eq!(stats.players[0].metrics.damage, Some(120));
        assert_eq!(stats.companions[0].metrics.damage, Some(20));
        assert_eq!(stats.ranking.unwrap()[0].metrics.damage, Some(120));
        assert_eq!(stats.total.damage, Some(120));
    }

    #[test]
    fn missing_evidence_is_not_zero() {
        let hp = row(Body::HealthObservation(v1::HealthObservation {
            target_instance_id: 1,
            previous_hp: 100,
            current_hp: 0,
        }));
        let missing = row(Body::Hit(Hit {
            damage: None,
            ..hit(1, 20)
        }));
        let revoked = row(Body::Hit(Hit {
            countable: false,
            ..hit(2, 20)
        }));
        let empty = summarize(&[hp, missing, revoked], None, Some(1));
        assert_eq!(empty.total.damage, None);
        assert_eq!(empty.total.hits, 0);
        assert!(empty.ranking.is_none());
        let zero = summarize(&[actor(1), row(Body::Hit(hit(1, 0)))], None, Some(0));
        assert_eq!(zero.total.damage, Some(0));
        assert_eq!(
            (
                zero.total.critical,
                zero.total.dps,
                zero.total.shield_absorbed
            ),
            (None, None, None)
        );
        assert_eq!(zero.players[0].metrics.share, None);
        assert!(zero.ranking.is_none());
    }

    #[test]
    fn unknown_actor_and_non_skill_sources_are_separate() {
        let unknown = Hit {
            estimated: true,
            shield_absorbed: Some(4),
            ..hit(8, u64::MAX)
        };
        let extra = Hit {
            source_kind: HitSourceKind::Extra as i32,
            flags: vec![HitFlag::Kill as i32, HitFlag::DefenseBreak as i32],
            ..hit(2, u64::MAX)
        };
        let stats = summarize(
            &[
                actor(1),
                actor(2),
                row(Body::Hit(extra)),
                row(Body::Hit(unknown)),
                row(Body::Hit(hit(1, 1))),
            ],
            Some(&[1]),
            None,
        );
        assert_eq!(stats.total.damage, Some(36_893_488_147_419_103_231));
        assert_eq!(stats.unattributed.damage, Some(u128::from(u64::MAX)));
        assert_eq!(stats.total.estimated_damage, stats.unattributed.damage);
        assert_eq!(stats.total.shield_absorbed, Some(4));
        assert_eq!(stats.players.len(), 2);
        assert_eq!(stats.players[0].instance_id, 2);
        assert_eq!(stats.skills.len(), 1);
        assert_eq!(stats.skills[0].instance_id, 1);
        assert_eq!(stats.total.follow_up, None);
        assert_eq!(stats.total.combo, None);
        assert_eq!(stats.total.strong, None);
        assert_eq!(stats.total.critical, None);
        let wire = serde_json::to_value(&stats).unwrap();
        assert_eq!(wire["damage"], "36893488147419103231");
        let party = stats.ranking.unwrap();
        assert_eq!(party.len(), 1);
        assert_eq!(party[0].instance_id, 1);
    }

    #[test]
    fn rates_use_independent_confirmed_counts_at_each_level() {
        let mut stats = Accumulator::default();
        for (n, (actor, damage, critical, combo, follow_up, strong)) in [
            (1, 40, Some(true), Some(false), Some(true), None),
            (1, 60, Some(false), Some(true), None, Some(true)),
            (2, 80, Some(true), None, Some(false), Some(false)),
            (2, 0, None, None, None, None),
        ]
        .into_iter()
        .enumerate()
        {
            let h = Hit {
                hit_id: n as u64,
                ..hit(actor, damage)
            };
            stats.hit(
                &h,
                Some(actor),
                None,
                Flags {
                    critical_positive_only: false,
                    critical,
                    combo,
                    follow_up,
                    strong,
                },
                &Context::default(),
            );
        }
        let s = stats.finish(Some(2_000_000_000));
        let a = &s.players[0].metrics;
        assert_eq!((a.damage, a.critical), (Some(100), Some(0.5)));
        assert_eq!(
            (a.dps, a.combo, a.follow_up, a.strong),
            (Some(50.), Some(0.5), Some(1.), Some(1.))
        );
        assert_eq!(a.share, Some(100. / 180.));
        assert_eq!(s.skills[0].metrics, *a);
        assert_eq!(s.skills[1].metrics, s.players[1].metrics);
        assert_eq!(s.skills[1].metrics.critical, Some(1.));
        assert_eq!(s.total.dps, Some(90.));
        assert_eq!(s.total.critical, Some(2. / 3.));
        assert_eq!(
            (s.total.combo, s.total.follow_up, s.total.strong),
            (Some(0.5), Some(0.5), Some(0.5))
        );
    }
}
