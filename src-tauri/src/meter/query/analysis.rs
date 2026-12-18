//! Encounter points retain the player evidence at the original event, never
//! at the revision, page boundary or end of the selection.
use super::{Body, CombatReader, Context, EncounterEnd, ReadError, ReadTarget, Row, decimal};
use mmk_proto::v1::HitSourceKind;
use serde::Serialize;
use std::collections::BTreeMap;
use std::num::NonZeroU64;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitDetail {
    pub target: ReadTarget,
    #[serde(with = "decimal")]
    pub version: u64,
    pub current: Row,
    pub observation: Exposure,
    pub revisions: Vec<Row>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Exposure {
    pub attack: Option<String>,
    pub damage_attack: Option<String>,
    pub defence: Option<String>,
    pub ratio: Option<f64>,
    pub active: Vec<Layer>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    side: String,
    effect: Option<String>,
    caster: Option<String>,
    pub count: Option<u32>,
    pub previous: Option<u32>,
    elapsed_ms: i64,
    pub consumed_by: Option<String>,
}

impl CombatReader {
    pub fn hit(&self, target: ReadTarget, id: u64, version: u64) -> Result<HitDetail, ReadError> {
        self.hit_at(target, id, version, Default::default())
    }

    pub fn hit_at(
        &self,
        target: ReadTarget,
        id: u64,
        version: u64,
        playback: super::Playback,
    ) -> Result<HitDetail, ReadError> {
        self.hit_in(target, id, version, playback, None)
    }

    pub(crate) fn hit_in(
        &self,
        target: ReadTarget,
        id: u64,
        version: u64,
        playback: super::Playback,
        share: Option<&super::Share>,
    ) -> Result<HitDetail, ReadError> {
        // An explicit detail request reads the revision evidence on demand.
        // Keep the ingest lock out of the scan, as for ordinary queries.
        let mut guard = self.cache_for(target)?;
        let (session, scope) = self.snapshot(target, playback, &mut guard, share)?;
        if version != session.version {
            return Err(ReadError::Stale);
        }
        // As in Hits, first copy wins ties; missing revision numbers are
        // never filled. Keep the revision's own time in the evidence.
        let mut revisions = BTreeMap::new();
        for (ingest_order, fact) in session.located() {
            if let Some(Body::Hit(hit)) = &fact.body
                && hit.hit_id == id
            {
                revisions.entry(hit.revision).or_insert(Row {
                    ts_ns: fact.ts_ns,
                    ingest_order,
                    body: fact.body,
                });
            }
        }
        let origin = revisions.first_key_value().ok_or(ReadError::NotFound)?.1;
        let current = Row {
            ts_ns: origin.ts_ns,
            ingest_order: origin.ingest_order,
            body: revisions.last_key_value().unwrap().1.body.clone(),
        };
        let Some(Body::Hit(hit)) = &current.body else {
            return Err(ReadError::NotFound);
        };
        let mut observation = Exposure::default();
        let mut active = BTreeMap::new();
        let relevant =
            |id| Some(id) == hit.attacker_instance_id || Some(id) == hit.target_instance_id;
        let mut before: Vec<_> = session
            .located()
            .filter(|(order, event)| {
                (event.ts_ns, *order) < (origin.ts_ns, origin.ingest_order)
                    && match &event.body {
                        Some(Body::Entity(e)) => relevant(e.instance_id),
                        Some(Body::Effect(e)) => relevant(e.target_instance_id),
                        _ => false,
                    }
            })
            .collect();
        before.sort_unstable_by_key(|(order, event)| (event.ts_ns, *order));
        for (_, event) in before {
            match event.body {
                Some(Body::Entity(e)) => {
                    if let Some(p) = e.appearance_power {
                        if Some(e.instance_id) == hit.attacker_instance_id {
                            observation.attack = Some(p.attack.to_string());
                            observation.damage_attack = Some(p.damage_attack.to_string());
                            observation.ratio = hit
                                .damage
                                .filter(|_| p.attack > 0)
                                .map(|d| d as f64 / p.attack as f64);
                        }
                        if Some(e.instance_id) == hit.target_instance_id {
                            observation.defence = Some(p.defence.to_string());
                        }
                    }
                }
                Some(Body::Effect(e)) => {
                    let side = if Some(e.target_instance_id) == hit.attacker_instance_id {
                        "attack"
                    } else if Some(e.target_instance_id) == hit.target_instance_id {
                        "target"
                    } else {
                        continue;
                    };
                    let key = (e.target_instance_id, e.instance_id);
                    let prior: Option<Layer> = active.remove(&key);
                    use mmk_proto::v1::EffectAction;
                    if !matches!(e.action(), EffectAction::Apply | EffectAction::Update) {
                        continue;
                    }
                    let prior = prior.filter(|_| e.action() == EffectAction::Update);
                    active.insert(
                        key,
                        Layer {
                            side: side.into(),
                            effect: e
                                .effect_id
                                .map(|n| n.to_string())
                                .or_else(|| prior.as_ref()?.effect.clone()),
                            caster: e
                                .caster_instance_id
                                .map(|n| n.to_string())
                                .or_else(|| prior.as_ref()?.caster.clone()),
                            count: e.stacks,
                            previous: prior.and_then(|p| p.count),
                            elapsed_ms: origin.ts_ns.saturating_sub(event.ts_ns) / 1_000_000,
                            consumed_by: None,
                        },
                    );
                }
                _ => {}
            }
        }
        observation.active = active.into_values().collect();
        self.check_scope(scope)?;
        Ok(HitDetail {
            observation,
            target,
            version,
            current,
            revisions: revisions.into_values().collect(),
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    #[serde(with = "decimal")]
    start_ns: i64,
    end_ns: Option<String>,
    pub(super) duration_ns: Option<String>,
    pub(super) end: Option<EncounterEnd>,
    local_instance_id: Option<String>,
    points: Vec<EncounterPoint>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EncounterPoint {
    #[serde(with = "decimal")]
    ts_ns: i64,
    #[serde(with = "decimal")]
    ingest_order: u64,
    player_instance_id: Option<String>,
    party_member: Option<bool>,
    local_instance_id: Option<String>,
    #[serde(flatten)]
    action: Action,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Action {
    Hit {
        #[serde(with = "decimal")]
        hit_id: u64,
        #[serde(with = "decimal")]
        damage: u64,
        skill_id: Option<String>,
    },
    SkillCast {
        #[serde(with = "decimal")]
        caster_instance_id: u64,
        #[serde(with = "decimal")]
        skill_id: u64,
    },
}

// Store compact evidence only, alongside the selection's cached totals.
// Decode the actual payload once on the requested page.
#[derive(Default)]
pub(super) struct Evidence {
    start_ns: i64,
    stop_ns: Option<i64>,
    end: Option<EncounterEnd>,
    players: Vec<Option<NonZeroU64>>,
    members: Vec<Option<bool>>,
    locals: Vec<Option<NonZeroU64>>,
    stable_local: Option<NonZeroU64>,
}

impl Evidence {
    pub(super) fn new(start_ns: i64, stop_ns: Option<i64>, end: Option<EncounterEnd>) -> Self {
        Self {
            start_ns,
            stop_ns,
            end,
            ..Default::default()
        }
    }

    pub(super) fn duration(&self) -> Option<u64> {
        self.stop_ns.map(|t| t.abs_diff(self.start_ns))
    }

    fn local(actors: &Context) -> Option<NonZeroU64> {
        if actors.local.len() != 1 {
            return None;
        }
        actors
            .local
            .iter()
            .next()
            .copied()
            .and_then(NonZeroU64::new)
    }

    pub(super) fn before_start(&mut self, actors: &Context) {
        self.stable_local = Self::local(actors);
    }

    pub(super) fn observe(&mut self, time: i64, actors: &Context, body: &Option<Body>) {
        let actor = match body {
            Some(Body::Hit(h)) => h.attacker_instance_id,
            Some(Body::SkillCast(c)) => Some(c.caster_instance_id),
            _ => None,
        };
        let local = Self::local(actors);
        // An upsert exactly at the start can establish the whole window.
        // Later rows can only narrow what was known at the start.
        if self.locals.is_empty() && time == self.start_ns {
            self.stable_local = local;
        } else if self.stable_local != local {
            self.stable_local = None;
        }
        let player = if matches!(body, Some(Body::Hit(_))) {
            actor.and_then(|id| actors.credit(id))
        } else {
            actor.filter(|&id| actors.player(id))
        };
        self.players.push(player.and_then(NonZeroU64::new));
        self.members.push(match body {
            Some(Body::Hit(h)) => actors.hit_member(h),
            _ => player.and_then(|id| actors.member(id)),
        });
        self.locals.push(local);
    }

    fn point(&self, row: &Row, i: usize) -> Option<EncounterPoint> {
        let (_actor, action) = match row.body.as_ref()? {
            Body::Hit(h) => (
                h.attacker_instance_id,
                Action::Hit {
                    hit_id: h.hit_id,
                    damage: super::super::hits::counted_damage(h)?,
                    skill_id: h
                        .source_id
                        .filter(|_| h.source_kind() == HitSourceKind::Skill)
                        .map(|id| id.to_string()),
                },
            ),
            Body::SkillCast(c) => (
                Some(c.caster_instance_id),
                Action::SkillCast {
                    caster_instance_id: c.caster_instance_id,
                    skill_id: c.skill_id,
                },
            ),
            _ => return None,
        };
        Some(EncounterPoint {
            ts_ns: row.ts_ns,
            ingest_order: row.ingest_order,
            player_instance_id: self.players[i].map(|id| id.to_string()),
            party_member: self.members[i],
            local_instance_id: self.locals[i].map(|id| id.to_string()),
            action,
        })
    }

    pub(super) fn project(
        &self,
        rows: &[Row],
        offset: usize,
        running_through: Option<i64>,
    ) -> Analysis {
        let stop = running_through.or(self.stop_ns);
        Analysis {
            start_ns: self.start_ns,
            end_ns: stop.map(|t| t.to_string()),
            duration_ns: stop.map(|t| t.abs_diff(self.start_ns).to_string()),
            end: self.end,
            local_instance_id: self.stable_local.map(|id| id.to_string()),
            points: rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| self.point(row, offset + i))
                .collect(),
        }
    }
}

impl Analysis {
    pub(super) fn reverse(&mut self) {
        self.points.reverse();
    }
}
