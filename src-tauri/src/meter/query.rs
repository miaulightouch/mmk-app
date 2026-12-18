//! Snapshot-local combat queries. Only the requested page retains decoded facts.
use super::encounters::{Encounter, End, Policy, Segmenter};
use super::stats::{Accumulator, Context, Stats};
use super::{Meter, Session, SourceKey, hits::Hits};
use crate::history::{History, Scope, Share};
use mmk_proto::v1::{Region, fact::Body};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::json;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Mutex};

mod analysis;
use analysis::Evidence;
pub use analysis::{Analysis, HitDetail};

pub(super) mod decimal {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::{fmt::Display, str::FromStr};

    pub fn serialize<S: Serializer>(n: &impl Display, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(n)
    }

    pub fn deserialize<'de, T: FromStr, D: Deserializer<'de>>(d: D) -> Result<T, D::Error>
    where
        T::Err: Display,
    {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }

    pub fn optional<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|s| s.parse().map_err(D::Error::custom))
            .transpose()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadTarget {
    Session(SourceKey),
    Saved(#[serde(with = "decimal")] i64),
    Shared {
        #[serde(with = "decimal")]
        saved: i64,
        region: i32,
        alias: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRange {
    #[serde(with = "decimal")]
    pub start_ns: i64,
    #[serde(with = "decimal")]
    // The exclusive endpoint may be one past i64::MAX.
    pub end_ns: i128,
}

/// Snapshot-local first hit. The order disambiguates a zone change at the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterSelector {
    pub target: ReadTarget,
    #[serde(with = "decimal")]
    pub version: u64,
    #[serde(with = "decimal")]
    pub first_ts_ns: i64,
    #[serde(with = "decimal")]
    pub first_ingest_order: u64,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct ProgressTag(#[serde(with = "decimal")] u64);

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    #[serde(default, deserialize_with = "decimal::optional")]
    pub through_order: Option<u64>,
    #[serde(default, deserialize_with = "optional_time")]
    pub playhead_ns: Option<i64>,
}
fn optional_time<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Option::<String>::deserialize(d)?
        .map(|v| v.parse().map_err(serde::de::Error::custom))
        .transpose()
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Cursor {
    #[serde(rename = "throughOrder", skip_serializing_if = "Option::is_none")]
    through_order: Option<ProgressTag>,
    #[serde(rename = "playheadNs", skip_serializing_if = "Option::is_none")]
    playhead_ns: Option<Stamp>,
    #[serde(default, rename = "throughPlayhead")]
    through_playhead: bool,
    #[serde(rename = "observedThroughNs", skip_serializing_if = "Option::is_none")]
    observed_through_ns: Option<Stamp>,
    #[serde(rename = "progressTag", skip_serializing_if = "Option::is_none")]
    progress_tag: Option<ProgressTag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encounter: Option<EncounterSelector>,
    target: ReadTarget,
    range: Option<TimeRange>,
    #[serde(with = "decimal")]
    version: u64,
    offset: usize,
    #[serde(default, rename = "newestFirst")]
    newest_first: bool,
}

impl Cursor {
    // Bind a page's clock to its exact read without retaining past movement
    // timestamps in the session or allocating a cache per cursor.
    fn tag(&self, state: &RandomState) -> u64 {
        state.hash_one((
            self.target,
            self.version,
            self.encounter,
            self.range,
            self.through_playhead,
            self.newest_first,
            self.offset,
            self.observed_through_ns,
            self.through_order.map(|o| o.0),
            self.playhead_ns,
        ))
    }
}

#[derive(Clone, Deserialize)]
pub struct Query {
    #[serde(flatten)]
    pub playback: Playback,
    // Playback includes the final instant of a half-open range, without
    // charging the extra nanosecond needed to address all events at it.
    #[serde(default, rename = "throughPlayhead")]
    pub through_playhead: bool,
    pub encounter: Option<EncounterSelector>,
    pub target: ReadTarget,
    pub range: Option<TimeRange>,
    #[serde(default, deserialize_with = "decimal::optional")]
    pub version: Option<u64>,
    pub cursor: Option<Cursor>,
    pub limit: Option<usize>,
    #[serde(default, rename = "newestFirst")]
    pub newest_first: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadError {
    NotFound,
    Stale,
    Invalid,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Completeness {
    Unknown,
    Complete,
    Incomplete,
}

#[derive(Serialize)]
pub struct SourceSummary {
    #[serde(rename = "protocolVersionState")]
    pub protocol_version_state: super::ProtocolVersionState,
    #[serde(rename = "accountConfirmed")]
    pub account_confirmed: bool,
    #[serde(rename = "historyVisit", skip_serializing_if = "Option::is_none")]
    pub history_visit: Option<String>,
    #[serde(rename = "observedThroughNs")]
    pub observed_through_ns: Option<String>,
    pub target: ReadTarget,
    #[serde(with = "decimal")]
    pub version: u64,
    pub region: i32,
    pub ended: bool,
    pub completeness: Completeness,
}

impl From<&Session> for SourceSummary {
    fn from(s: &Session) -> Self {
        Self {
            protocol_version_state: s.protocol_version_state,
            account_confirmed: s.scope().is_some(),
            history_visit: s.identity_visit().map(|visit| visit.to_string()),
            observed_through_ns: s.observed_through().map(|time| time.to_string()),
            target: ReadTarget::Session(s.key),
            version: s.version,
            region: s.region,
            ended: s.ended,
            completeness: if s.incomplete {
                Completeness::Incomplete
            } else if s.complete() {
                Completeness::Complete
            } else {
                Completeness::Unknown
            },
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    #[serde(with = "decimal")]
    pub ts_ns: i64,
    #[serde(with = "decimal")]
    pub ingest_order: u64,
    #[serde(flatten, serialize_with = "serialize_activity")]
    pub body: Option<Body>,
}

// Project only displayable activity, without account or character identifiers
// or synthetic padding. Unknown optional fields remain null, including damage.
fn serialize_activity<S: Serializer>(body: &Option<Body>, s: S) -> Result<S::Ok, S::Error> {
    let id = |n: Option<u64>| n.map(|x| x.to_string());
    match body {
        None | Some(Body::MapSighting(_) | Body::VisibleTitles(_) | Body::Inventory(_) | Body::DamageFloaterObserved(_) | Body::HitPresentationObserved(_) | Body::SkillCandidate(_) | Body::CharacterPosition(_) | Body::PartyRoster(_)) => json!({"kind":"unknown"}),
        Some(Body::Synthetic(v)) => json!({"kind":"synthetic","seq":v.seq.to_string()}),
        Some(Body::Entity(v)) => json!({
            "kind":"entity", "instanceId":v.instance_id.to_string(),
            "action":v.action, "entityKind":v.kind,
            "ownerInstanceId":id(v.owner_instance_id), "isLocal":v.is_local
        }),
        Some(Body::Zone(v)) => json!({
            "kind":"zone", "zoneGeneration":v.zone_generation.to_string(), "zoneId":id(v.zone_id)
        }),
        Some(Body::HealthObservation(v)) => json!({
            "kind":"healthObservation", "targetInstanceId":v.target_instance_id.to_string(),
            "previousHp":v.previous_hp.to_string(), "currentHp":v.current_hp.to_string()
        }),
        Some(Body::SkillCast(v)) => json!({
            "kind":"skillCast", "casterInstanceId":v.caster_instance_id.to_string(),
            "skillId":v.skill_id.to_string(), "targetInstanceId":id(v.target_instance_id)
        }),
        Some(Body::Effect(v)) => json!({
            "kind":"effect", "instanceId":v.instance_id.to_string(),
            "targetInstanceId":v.target_instance_id.to_string(), "casterInstanceId":id(v.caster_instance_id),
            "effectId":id(v.effect_id), "action":v.action, "stacks":v.stacks
        }),
        Some(Body::SkillEnhancement(v)) => json!({
            "kind":"skillEnhancement", "characterInstanceId":v.character_instance_id.to_string(),
            "skillId":v.skill_id.to_string(), "level":v.level
        }),
        Some(Body::Hit(v)) => json!({
            "kind":"hit", "hitId":v.hit_id.to_string(), "revision":v.revision,
            "targetInstanceId":id(v.target_instance_id), "attackerInstanceId":id(v.attacker_instance_id),
            "damage":id(v.damage), "shieldAbsorbed":id(v.shield_absorbed),
            "estimated":v.estimated, "countable":v.countable, "sourceKind":v.source_kind,
            "sourceId":id(v.source_id), "flags":v.flags,
            "observedFlags": v.observed_flags.map(|f| json!({
                "critical":f.critical, "strong":f.strong, "rapid":f.rapid,
                "killed":f.killed, "breakOccurred":f.break_occurred
            }))
        }),
    }.serialize(s)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    #[serde(with = "decimal")]
    pub ts_ns: i64,
    pub events: u32,
    pub effects: u32,
    pub health_observations: u32,
    pub local_casts: Option<u32>,
    pub casts: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    #[serde(with = "decimal")]
    pub instance_id: u64,
    pub casts: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    #[serde(with = "decimal")]
    pub caster_instance_id: u64,
    #[serde(with = "decimal")]
    pub skill_id: u64,
    pub casts: u32,
}

#[derive(Clone, Copy, Hash, Serialize, Deserialize)]
struct Stamp(#[serde(with = "decimal")] i64);

/// A representative real timestamp per occupied bin and lane. These
/// marks convey timing only. Counts come from the full selection.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Marks {
    casts: Vec<Stamp>,
    effects: Vec<Stamp>,
    health_observations: Vec<Stamp>,
    #[serde(skip)]
    origin: i128,
    #[serde(skip)]
    width: i128,
}

impl Marks {
    fn new(entries: &[Entry]) -> Self {
        let origin = entries.first().map_or(0, |e| i128::from(e.0));
        let end = entries.last().map_or(0, |e| i128::from(e.0));
        Self {
            casts: Vec::new(),
            effects: Vec::new(),
            health_observations: Vec::new(),
            origin,
            width: (end - origin + 240) / 240,
        }
    }

    fn observe(&mut self, time: i64, body: &Option<Body>) {
        let track = match body {
            Some(Body::SkillCast(_)) => &mut self.casts,
            Some(Body::Effect(_)) => &mut self.effects,
            Some(Body::HealthObservation(_)) => &mut self.health_observations,
            _ => return,
        };
        let bin = |t| (i128::from(t) - self.origin) / self.width;
        if track.last().is_none_or(|last| bin(last.0) != bin(time)) {
            track.push(Stamp(time));
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    /// Last encounter started before the exclusive playhead, across all pages.
    pub latest_encounter: Option<EncounterSelector>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analysis: Option<Analysis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<EncounterSelector>,
    #[serde(flatten)]
    pub source: SourceSummary,
    pub range: Option<TimeRange>,
    pub first_ts_ns: Option<String>,
    pub last_ts_ns: Option<String>,
    pub total: usize,
    pub synthetic: bool,
    pub has_hits: bool,
    /// Source-wide, independent of the visible window and page.
    pub has_encounters: bool,
    pub casts: u32,
    pub trend: Vec<Point>,
    overview: Marks,
    selected_marks: Option<Marks>,
    pub players: Vec<Player>,
    pub skills: Vec<Skill>,
    /// Full selection, only on the initial page for this version and range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<Stats>,
    /// Whole encounter spans intersecting these rows, in page order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub battles: Vec<EncounterSummary>,
    pub encounters: Vec<EncounterSummary>,
    pub rows: Vec<Row>,
    pub next_cursor: Option<Cursor>,
}

// Keep one ordered locator per visible fact. Only revised hits need
// another locator to read the current payload at the original position.
type Entry = (i64, u64);

fn current_location(replacements: &BTreeMap<u64, u64>, original: u64) -> u64 {
    replacements.get(&original).copied().unwrap_or(original)
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterSummary {
    #[serde(with = "decimal")]
    pub first_ts_ns: i64,
    #[serde(with = "decimal")]
    pub first_ingest_order: u64,
    #[serde(with = "decimal")]
    pub last_ts_ns: i64,
    #[serde(with = "decimal")]
    pub last_ingest_order: u64,
    pub idle_end_ns: Option<String>,
    pub end: Option<EncounterEnd>,
    pub hits: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "reason",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EncounterEnd {
    RecordingEof {
        #[serde(with = "decimal")]
        ts_ns: i64,
    },
    Idle {
        #[serde(with = "decimal")]
        ts_ns: i64,
    },
    Boss {
        #[serde(with = "decimal")]
        ts_ns: i64,
        #[serde(with = "decimal")]
        ingest_order: u64,
    },
    Zone {
        #[serde(with = "decimal")]
        ts_ns: i64,
        #[serde(with = "decimal")]
        ingest_order: u64,
    },
}

struct OverviewBuilder {
    marks: Marks,
    segments: Segmenter,
}

impl OverviewBuilder {
    fn new(ordered: &[Entry]) -> Self {
        Self {
            marks: Marks::new(ordered),
            segments: Segmenter::new(Policy::default()),
        }
    }

    fn observe(&mut self, i: usize, time: i64, body: &Option<Body>) {
        self.marks.observe(time, body);
        self.segments.observe(i, time, body.as_ref());
    }

    fn finish(mut self, session: &Session) -> Overview {
        // Revisions and private roster updates advance the source clock, but
        // never move an original hit or create extra visible rows.
        let incomplete = session.incomplete;
        if let Some(time) = session.observed_through() {
            self.segments.advance(time);
        }
        if let Some(time) = session.recording_eof_ns {
            self.segments.recording_eof(time);
        }
        let pending_idle_ns = self.segments.pending_idle_ns().filter(|_| !incomplete);
        let mut encounters = self.segments.finish();
        if incomplete {
            for encounter in &mut encounters {
                encounter.end = None;
            }
        }
        let active_first = encounters
            .last()
            .filter(|e| !session.ended && !incomplete && e.end.is_none())
            .map(|e| e.first);
        Overview {
            active_first,
            pending_idle_ns,
            marks: self.marks,
            encounters,
        }
    }
}

struct Overview {
    active_first: Option<usize>,
    pending_idle_ns: Option<i64>,
    marks: Marks,
    encounters: Vec<Encounter>,
}

impl Overview {
    fn summary(ordered: &[Entry], e: &Encounter) -> EncounterSummary {
        let (first_ts_ns, first_ingest_order) = ordered[e.first];
        let (last_ts_ns, last_ingest_order) = ordered[e.last];
        EncounterSummary {
            first_ts_ns,
            first_ingest_order,
            last_ts_ns,
            last_ingest_order,
            idle_end_ns: match e.end {
                Some(End::Idle(time)) => Some(time.to_string()),
                _ => None,
            },
            end: e.end.map(|end| match end {
                End::Idle(ts_ns) => EncounterEnd::Idle { ts_ns },
                End::RecordingEof(ts_ns) => EncounterEnd::RecordingEof { ts_ns },
                End::Boss(index) => {
                    let (ts_ns, ingest_order) = ordered[index];
                    EncounterEnd::Boss {
                        ts_ns,
                        ingest_order,
                    }
                }
                End::Zone(index) => {
                    let (ts_ns, ingest_order) = ordered[index];
                    EncounterEnd::Zone {
                        ts_ns,
                        ingest_order,
                    }
                }
            }),
            hits: e.hits,
        }
    }

    fn latest(
        &self,
        ordered: &[Entry],
        source: &SourceSummary,
        range: Option<TimeRange>,
    ) -> Option<EncounterSelector> {
        let through = range.map_or(self.encounters.len(), |r| {
            self.encounters
                .partition_point(|e| i128::from(ordered[e.first].0) < r.end_ns)
        });
        let (first_ts_ns, first_ingest_order) = ordered[self.encounters[..through].last()?.first];
        Some(EncounterSelector {
            target: source.target,
            version: source.version,
            first_ts_ns,
            first_ingest_order,
        })
    }

    fn page_encounters(
        &self,
        ordered: &[Entry],
        page: std::ops::Range<usize>,
        newest_first: bool,
    ) -> Vec<EncounterSummary> {
        if page.is_empty() {
            return Vec::new();
        }
        // Disjoint spans in source order. Even a page entirely inside a
        // single encounter retains both original endpoints.
        let start = self.encounters.partition_point(|e| match e.end {
            Some(End::Idle(time)) => time <= ordered[page.start].0,
            Some(End::Zone(index) | End::Boss(index)) => index <= page.start,
            Some(End::RecordingEof(time)) => time < ordered[page.start].0,
            None => self.active_first != Some(e.first) && e.last < page.start,
        });
        let mut spans: Vec<_> = self.encounters[start..]
            .iter()
            .take_while(|e| e.first < page.end)
            .map(|e| Self::summary(ordered, e))
            .collect();
        if newest_first {
            spans.reverse();
        }
        spans
    }
}

struct Index {
    key: SourceKey,
    version: u64,
    ordered: Vec<Entry>,
    prior_boss: Option<Entry>,
    replacements: BTreeMap<u64, u64>,
    rosters: Vec<Entry>,
    confirmations: BTreeMap<u64, super::stats::Confirmation>,
    synthetic: bool,
    selections: [Option<Selection>; 2],
    overview: Option<Overview>,
}

impl Index {
    fn build(session: &Session) -> Self {
        Self::index(session, false)
    }

    fn index(session: &Session, history: bool) -> Self {
        // Retain roster changes in the bounded source snapshot for membership
        // evidence, but never count or expose them as combat activity.
        let mut synthetic = false;
        let mut hits = Hits::<u64>::default();
        let mut ordered = Vec::new();
        let mut replacements = BTreeMap::new();
        let mut rosters = Vec::new();
        let mut lifecycle = Vec::new();
        let mut has_owner = false;
        let mut prior_boss = None;
        let mut seen_prior = std::collections::HashSet::new();
        for (loc, f) in session.located() {
            // Keep foreign hits as vetoes. A foreign boss/zone or clock
            // must not close the current visit or supply its context.
            if history
                && session.identity_visit().is_some()
                && (Some(f.ts_ns) > session.history_through()
                    || (!matches!(f.body, Some(Body::Hit(_))) && !session.history_allows(loc, &f)))
            {
                // Keep only a same-visit classification marker. This event cannot
                // split a mixed encounter, advance the clock or enter an archive.
                if session.identity.field_channel
                    && f.source_zone == session.identity_visit()
                    && f.account_id.is_none()
                    && Some(f.ts_ns) <= session.history_through()
                    && super::encounters::boss_instance(f.body.as_ref())
                        .is_some_and(|id| seen_prior.insert(id))
                {
                    prior_boss = prior_boss.max(Some((f.ts_ns, loc)));
                }
                continue;
            }
            match f.body {
                Some(Body::PartyRoster(_)) => rosters.push((f.ts_ns, loc)),
                Some(Body::Hit(hit)) => hits.index(session.key, f.ts_ns, loc, &hit),
                body => {
                    if matches!(body, Some(Body::Zone(_) | Body::Entity(_))) {
                        lifecycle.push((f.ts_ns, loc));
                        has_owner |=
                            matches!(&body,Some(Body::Entity(e)) if e.owner_instance_id.is_some());
                    }
                    synthetic |= matches!(body, Some(Body::Synthetic(_)));
                    ordered.push((f.ts_ns, loc));
                }
            }
        }
        for (origin, current) in hits.entries() {
            ordered.push(origin);
            if origin.1 != current {
                replacements.insert(origin.1, current);
            }
        }
        let confirmations = if has_owner {
            lifecycle.sort_unstable();
            super::stats::confirmations(lifecycle.into_iter().map(|(_, loc)| {
                let f = session.fact_at(loc);
                let body = if f.region == session.region {
                    f.body
                } else {
                    Some(Body::Zone(Default::default()))
                };
                (loc, body)
            }))
        } else {
            BTreeMap::new()
        };
        rosters.sort_unstable();
        ordered.sort_unstable(); // The locator strictly orders ties.
        Self {
            key: session.key,
            version: session.version,
            ordered,
            prior_boss,
            replacements,
            rosters,
            confirmations,
            synthetic,
            selections: [None, None],
            overview: None,
        }
    }

    fn encounter_bounds(
        &mut self,
        session: &Session,
        key: EncounterSelector,
        range: Option<TimeRange>,
        through_playhead: bool,
    ) -> Result<(std::ops::Range<usize>, Evidence), ReadError> {
        let ordered = &self.ordered;
        // A selector can return after a different source displaced the cache.
        let context = self.overview.get_or_insert_with(|| {
            let mut builder = OverviewBuilder::new(ordered);
            for (i, &(time, loc)) in ordered.iter().enumerate() {
                let fact = session.fact_at(current_location(&self.replacements, loc));
                builder.observe(i, time, &fact.body);
            }
            builder.finish(session)
        });
        let i = context
            .encounters
            .binary_search_by_key(&(key.first_ts_ns, key.first_ingest_order), |e| {
                ordered[e.first]
            })
            .map_err(|_| ReadError::Invalid)?;
        let span = &context.encounters[i];
        let settlement = Overview::summary(ordered, span).end;
        let (end, end_time) = match span.end {
            Some(End::Idle(time)) => (ordered.partition_point(|&(t, _)| t < time), Some(time)),
            Some(End::Zone(index) | End::Boss(index)) => (index, Some(ordered[index].0)),
            // EOF is at or beyond the last row. Include ties without adding
            // a nanosecond to elapsed time, even at the signed clock limit.
            Some(End::RecordingEof(time)) => (ordered.len(), Some(time)),
            None if context.active_first == Some(span.first) => {
                (ordered.len(), session.observed_through())
            }
            None => (span.last + 1, None),
        };
        if let Some(r) = range {
            let confirmed = end_time.unwrap_or(ordered[span.last].0);
            let clock_end = r.end_ns - i128::from(through_playhead);
            if session.incomplete
                || r.start_ns < key.first_ts_ns
                || r.end_ns <= i128::from(r.start_ns)
                || clock_end > i128::from(confirmed)
            {
                return Err(ReadError::Invalid);
            }
            // Clamp the first timestamp to this encounter's position within
            // its ties. The half-open end excludes every row at that time.
            let lower = |time| {
                ordered
                    .partition_point(|&(t, _)| i128::from(t) < time)
                    .max(span.first)
            };
            let evidence = Evidence::new(r.start_ns, Some(clock_end as i64), settlement);
            // At a zone, boss or idle boundary the next encounter may
            // already have points at the very same source timestamp.
            let from = lower(r.start_ns.into()).min(end);
            return Ok((from..lower(r.end_ns).min(end), evidence));
        }
        Ok((
            span.first..end,
            Evidence::new(key.first_ts_ns, end_time, settlement),
        ))
    }
}

struct Selection {
    through_playhead: bool,
    evidence: Option<Evidence>,
    encounter: Option<EncounterSelector>,
    range: Option<TimeRange>,
    bounds: std::ops::Range<usize>,
    has_hits: bool,
    casts: u32,
    trend: Vec<Point>,
    selected_marks: Option<Marks>,
    players: Vec<Player>,
    skills: Vec<Skill>,
    stats: Stats,
    running_since: Option<i64>,
}

impl Selection {
    fn build(
        s: &Session,
        index: &mut Index,
        range: Option<TimeRange>,
        encounter: Option<EncounterSelector>,
        through_playhead: bool,
    ) -> Result<Self, ReadError> {
        let (bounds, mut evidence) = if let Some(key) = encounter {
            let (bounds, evidence) = index.encounter_bounds(s, key, range, through_playhead)?;
            (bounds, Some(evidence))
        } else if let Some(r) = range {
            let lower = |time| {
                index
                    .ordered
                    .partition_point(|&(t, _)| i128::from(t) < time)
            };
            (lower(i128::from(r.start_ns))..lower(r.end_ns), None)
        } else {
            (0..index.ordered.len(), None)
        };
        let ordered = &index.ordered;
        let replacements = &index.replacements;
        let rosters = &index.rosters;
        let overview = &mut index.overview;
        let selected = &ordered[bounds.clone()];
        // Up to 240 equal-width source-time bins. Widen before subtracting:
        // even the unbounded query includes both i64 endpoints.
        let mut trend = Vec::new();
        let mut width = 1;
        let mut start = 0;
        if let (Some(&(first, _)), Some(&(last, _))) = (selected.first(), selected.last()) {
            start = i128::from(first);
            let span = i128::from(last) - start + 1;
            width = (span + 239) / 240;
            trend = (0..=(span - 1) / width)
                .map(|i| Point {
                    ts_ns: (start + i * width) as i64,
                    events: 0,
                    effects: 0,
                    health_observations: 0,
                    local_casts: None,
                    casts: 0,
                })
                .collect();
        }

        // Populate the source context once per index, reusing the same
        // decode pass as the first selection. Later reads stop at the range.
        let mut context = overview.is_none().then(|| OverviewBuilder::new(ordered));
        let mut selected_marks =
            (range.is_some() || encounter.is_some()).then(|| Marks::new(selected));
        let through = if context.is_some() {
            ordered.len()
        } else {
            bounds.end
        };
        let mut rosters = rosters.iter().copied().peekable();
        let scoped = |region| {
            s.region == region && matches!(Region::try_from(region), Ok(Region::Tw | Region::Jp))
        };
        let mut actors = Context::default();
        let mut stats = Accumulator::default();
        let duration = evidence.as_ref().and_then(Evidence::duration);
        let mut has_hits = false;

        // Replay prior membership even when the entity appeared before the
        // selected range. A later upsert can replace the kind of an instance.
        for (i, &(time, loc)) in ordered[..through].iter().enumerate() {
            let fact = s.fact_at(current_location(replacements, loc));
            let body = fact.body;
            if let Some(builder) = &mut context {
                builder.observe(i, time, &body);
            }
            if i >= bounds.end {
                continue;
            }
            // Merge private changes only into the membership context.
            while let Some((_, location)) = rosters.next_if(|entry| *entry < (time, loc)) {
                let r = s.fact_at(location);
                actors.update(&r.body, scoped(r.region));
            }
            actors.update_confirmed(&body, scoped(fact.region), index.confirmations.get(&loc));
            let local = &actors.local;
            if i < bounds.start {
                // Retain the context at a leading gap, even when no row
                // follows inside the selection. This is not a point.
                if i + 1 == bounds.start
                    && let Some(evidence) = &mut evidence
                {
                    evidence.before_start(&actors);
                }
                continue;
            }
            stats.observe(&body, &actors, None);
            if let Some(evidence) = &mut evidence {
                evidence.observe(time, &actors, &body);
            }
            if let Some(marks) = &mut selected_marks {
                marks.observe(time, &body);
            }
            let bin = &mut trend[((i128::from(time) - start) / width) as usize];
            bin.events += 1;
            match &body {
                Some(Body::Hit(_)) => has_hits = true,
                Some(Body::Effect(_)) => bin.effects += 1,
                Some(Body::HealthObservation(_)) => bin.health_observations += 1,
                _ => {}
            }
            // Once a cast lacks a unique local actor its bin stays unknown,
            // even if the actor is identified later in the same interval.
            if bin.casts == 0 && local.len() == 1 {
                bin.local_casts = Some(0);
            }
            if let Some(Body::SkillCast(c)) = body {
                if local.len() != 1 {
                    bin.local_casts = None;
                } else if local.contains(&c.caster_instance_id)
                    && let Some(count) = &mut bin.local_casts
                {
                    *count += 1;
                }
                bin.casts += 1;
            }
        }
        if let Some(builder) = context {
            *overview = Some(builder.finish(s));
        }
        let running_since = encounter
            .filter(|_| {
                range.is_none()
                    && overview.as_ref().and_then(|o| o.active_first) == Some(bounds.start)
            })
            .map(|key| key.first_ts_ns);
        Ok(Self {
            through_playhead,
            evidence,
            running_since,
            encounter,
            range,
            selected_marks,
            bounds,
            has_hits,
            casts: stats.casts(),
            trend,
            players: stats
                .player_casts()
                .map(|(instance_id, casts)| Player { instance_id, casts })
                .collect(),
            skills: stats
                .skill_casts()
                .map(|((caster_instance_id, skill_id), casts)| Skill {
                    caster_instance_id,
                    skill_id,
                    casts,
                })
                .collect(),
            stats: stats.finish(duration),
        })
    }
}

// Only the reconciled event time assigns a hit to an encounter. All
// revisions, including an out-of-order original, travel with that hit.
pub(crate) struct Settlement {
    pub encounter: Encounter,
    pub first: Entry,
    pub end: EncounterEnd,
    pub hits: std::collections::BTreeSet<u64>,
    pub damage: u128,
    pub context_start: Option<Entry>,
}

#[derive(Default)]
pub(crate) struct Settlements {
    pub closed: Vec<Settlement>,
    pub open_hits: std::collections::BTreeSet<u64>,
    pub pending_idle_ns: Option<i64>,
}

pub(crate) fn settlements(s: &Session) -> Settlements {
    if s.incomplete || s.scope().is_none() {
        return Settlements::default();
    }
    let index = Index::index(s, true);
    let ordered = &index.ordered;
    let mut builder = OverviewBuilder::new(ordered);
    // The visit's Zone precedes account confirmation and is never archived.
    // Only carry its filter bit. Foreign hits remain vetoes below.
    builder.segments.field_channel = s.identity.field_channel;
    let mut zones = Vec::new();
    for (i, &(time, loc)) in ordered.iter().enumerate() {
        let fact = s.fact_at(current_location(&index.replacements, loc));
        if matches!(fact.body, Some(Body::Zone(_))) {
            zones.push(ordered[i]);
        }
        builder.observe(i, time, &fact.body);
    }
    let overview = if s.identity_visit().is_some() {
        let mut view = s.clone();
        view.fact_through = s.history_through();
        view.movement = Default::default();
        view.recording_eof_ns = None;
        builder.finish(&view)
    } else {
        builder.finish(s)
    };
    let mut open_hits = std::collections::BTreeSet::new();
    let mut prior_boss = index.prior_boss;
    let closed = overview
        .encounters
        .into_iter()
        .filter_map(|mut encounter| {
            // The first counted hit after the appearance consumes it, even if
            // the span is later vetoed. Never relabel a span already in progress.
            if let Some(mark) = prior_boss.take_if(|m| *m < ordered[encounter.last])
                && mark < ordered[encounter.first]
            {
                encounter.kind = Some(super::encounters::Kind::Boss);
            }
            let Some(end) = Overview::summary(ordered, &encounter).end else {
                // A late hit can temporarily reopen an already published span.
                for &(_, loc) in &ordered[encounter.first..=encounter.last] {
                    if let Some(Body::Hit(h)) =
                        s.fact_at(current_location(&index.replacements, loc)).body
                        && super::hits::counted_damage(&h).is_some()
                    {
                        open_hits.insert(h.hit_id);
                    }
                }
                return None;
            };
            let first = ordered[encounter.first];
            let context_start = zones[..zones.partition_point(|z| *z < first)]
                .last()
                .copied();
            let stop = match encounter.end? {
                End::Idle(t) => ordered.partition_point(|&(time, _)| time < t),
                End::RecordingEof(_) => ordered.len(),
                End::Zone(i) | End::Boss(i) => i,
            };
            let mut hits = std::collections::BTreeSet::new();
            let mut damage = 0;
            // Segment the whole stream first. Filtering before segmentation
            // could turn a partly unconfirmed encounter into a saved fragment.
            for &(_, loc) in &ordered[encounter.first..stop] {
                let latest = current_location(&index.replacements, loc);
                let f = s.fact_at(latest);
                if !s.history_allows(latest, &f)
                    || (latest != loc && !s.history_allows(loc, &s.fact_at(loc)))
                {
                    return None;
                }
                if let Some(Body::Hit(h)) = f.body {
                    hits.insert(h.hit_id);
                    damage += u128::from(super::hits::counted_damage(&h).unwrap_or_default());
                }
            }
            Some(Settlement {
                encounter,
                first,
                end,
                hits,
                damage,
                context_start,
            })
        })
        .collect();
    Settlements {
        closed,
        open_hits,
        pending_idle_ns: overview.pending_idle_ns,
    }
}

struct SavedSnapshot {
    target: ReadTarget,
    playback: Playback,
    identity: (Option<SourceKey>, Scope),
    session: Session,
}

#[derive(Default)]
struct ReaderCache {
    index: Option<Index>,
    snapshot: Option<SavedSnapshot>,
}

enum Authorization {
    Local(SourceKey, Option<Scope>),
    Shared(Scope, crate::history::Entry),
}

pub struct CombatReader {
    history: Option<History>,
    meter: Arc<Mutex<Meter>>,
    cache: Mutex<ReaderCache>,
    saved_cache: Mutex<ReaderCache>,
    cursor_tags: RandomState,
}

impl CombatReader {
    pub fn new(meter: Arc<Mutex<Meter>>) -> Self {
        Self {
            meter,
            cache: Default::default(),
            saved_cache: Default::default(),
            history: None,
            cursor_tags: RandomState::new(),
        }
    }

    pub(crate) fn with_history(meter: Arc<Mutex<Meter>>, history: History) -> Self {
        Self {
            history: Some(history),
            ..Self::new(meter)
        }
    }

    pub(crate) fn guild_history(
        &self,
        request: crate::history::guild::Request,
    ) -> Result<crate::history::guild::Page, ReadError> {
        let source = request.source;
        let visit = request.visit.parse().map_err(|_| ReadError::Unavailable)?;
        let authorized = || {
            self.meter
                .lock()
                .map_err(|_| ReadError::Unavailable)?
                .guild_scope(source, visit)
                .ok_or(ReadError::NotFound)
        };
        let scope = authorized()?;
        let page = self
            .history
            .as_ref()
            .ok_or(ReadError::Unavailable)?
            .guild_page(&scope, request)
            .map_err(|_| ReadError::Unavailable)?;
        if authorized()? != scope {
            return Err(ReadError::Stale);
        }
        Ok(page)
    }

    pub(crate) fn scope(&self) -> Result<(SourceKey, Scope), ReadError> {
        let meter = self.meter.lock().map_err(|_| ReadError::Unavailable)?;
        let key = meter.current().ok_or(ReadError::NotFound)?;
        Ok((
            key,
            meter
                .session(key)
                .and_then(Session::scope)
                .ok_or(ReadError::NotFound)?,
        ))
    }

    fn cache_for(
        &self,
        target: ReadTarget,
    ) -> Result<std::sync::MutexGuard<'_, ReaderCache>, ReadError> {
        match target {
            ReadTarget::Session(_) => &self.cache,
            ReadTarget::Saved(_) | ReadTarget::Shared { .. } => &self.saved_cache,
        }
        .lock()
        .map_err(|_| ReadError::Unavailable)
    }

    fn snapshot(
        &self,
        target: ReadTarget,
        playback: Playback,
        cache: &mut ReaderCache,
        share: Option<&Share>,
    ) -> Result<(Session, Authorization), ReadError> {
        match target {
            ReadTarget::Session(key) => {
                if playback != Playback::default() {
                    return Err(ReadError::Invalid);
                }
                let meter = self.meter.lock().map_err(|_| ReadError::Unavailable)?;
                let active = meter.current().ok_or(ReadError::NotFound)?;
                let current = meter.session(active).ok_or(ReadError::NotFound)?.scope();
                let session = meter.session(key).ok_or(ReadError::NotFound)?;
                // Visit-scoped streams may contain unknown or other-account
                // activity. Only their filtered archives survive a switch.
                if active != key
                    && (session.identity_visit().is_some()
                        || current.is_none()
                        || current != session.scope())
                {
                    return Err(ReadError::NotFound);
                }
                Ok((session.clone(), Authorization::Local(active, current)))
            }
            ReadTarget::Saved(id) | ReadTarget::Shared { saved: id, .. } => {
                let (scope, auth) = match (target, share) {
                    (ReadTarget::Saved(_), None) => {
                        let (key, scope) = self.scope()?;
                        (
                            (Some(key), scope.clone()),
                            Authorization::Local(key, Some(scope)),
                        )
                    }
                    (ReadTarget::Shared { region, alias, .. }, Some(share)) => {
                        let (scope, entry) = self
                            .history
                            .as_ref()
                            .ok_or(ReadError::Unavailable)?
                            .header(id)
                            .map_err(|_| ReadError::Unavailable)?
                            .filter(|(scope, _)| share.matches(scope, region, alias))
                            .ok_or(ReadError::NotFound)?;
                        ((None, scope.clone()), Authorization::Shared(scope, entry))
                    }
                    _ => return Err(ReadError::NotFound),
                };
                let db = self.history.as_ref().ok_or(ReadError::Unavailable)?;
                // Reauthorize every page against the scoped file header.
                // Only reuse locators for this exact source, archive and
                // projection. A replacement, move or deletion invalidates it.
                if let Some(stored) = &cache.snapshot
                    && stored.target == target
                    && stored.playback == playback
                    && stored.identity == scope
                    && let Some(header) =
                        db.entry(&scope.1, id).map_err(|_| ReadError::Unavailable)?
                    && stored.session.key == header.source
                    && stored.session.version == header.version
                    && stored
                        .session
                        .archive
                        .as_ref()
                        .is_some_and(|f| f.saved_ns == header.saved_ns)
                {
                    return Ok((stored.session.clone(), auth));
                }
                *cache = ReaderCache::default();
                let saved = db
                    .read(&scope.1, id, playback)
                    .map_err(|_| ReadError::Unavailable)?
                    .ok_or(ReadError::NotFound)?;
                cache.snapshot = Some(SavedSnapshot {
                    target,
                    playback,
                    identity: scope,
                    session: saved.clone(),
                });
                Ok((saved, auth))
            }
        }
    }

    fn check_scope(&self, auth: Authorization) -> Result<(), ReadError> {
        let valid = match auth {
            Authorization::Local(key, scope) => {
                let meter = self.meter.lock().map_err(|_| ReadError::Unavailable)?;
                meter.current() == Some(key) && meter.session(key).and_then(Session::scope) == scope
            }
            Authorization::Shared(scope, entry) => {
                self.history
                    .as_ref()
                    .ok_or(ReadError::Unavailable)?
                    .entry(&scope, entry.id)
                    .map_err(|_| ReadError::Unavailable)?
                    == Some(entry)
            }
        };
        valid.then_some(()).ok_or(ReadError::Stale)
    }

    pub fn current(&self) -> Result<Option<SourceSummary>, ReadError> {
        let meter = self.meter.lock().map_err(|_| ReadError::Unavailable)?;
        Ok(meter
            .current()
            .and_then(|key| meter.session(key))
            .map(SourceSummary::from))
    }

    pub fn query(&self, request: Query) -> Result<Page, ReadError> {
        self.query_in(request, None)
    }

    pub(crate) fn query_in(
        &self,
        request: Query,
        share: Option<&Share>,
    ) -> Result<Page, ReadError> {
        let Query {
            playback,
            through_playhead,
            encounter,
            target,
            range,
            version,
            cursor,
            limit,
            newest_first,
        } = request;
        let limit = limit.unwrap_or(256);
        if (through_playhead && (encounter.is_none() || range.is_none()))
            || !(1..=512).contains(&limit)
            || range.is_some_and(|r| {
                i128::from(r.start_ns) > r.end_ns || r.end_ns > i128::from(i64::MAX) + 1
            })
        {
            return Err(ReadError::Invalid);
        }
        // Serialize expensive reads separately. Queued requests don't hold a
        // snapshot, and the ingest path never waits on the index mutex.
        let mut guard = self.cache_for(target)?;
        let (session, scope) = self.snapshot(target, playback, &mut guard, share)?;
        let saved = !matches!(target, ReadTarget::Session(_));
        let cache = &mut guard.index;
        let key = session.key;
        if encounter.is_some_and(|e| e.target != target || e.version != session.version)
            || version.is_some_and(|v| v != session.version)
            || cursor.is_some_and(|c| {
                c.target != target
                    || c.through_order.map(|o| o.0) != playback.through_order
                    || c.playhead_ns.map(|t| t.0) != playback.playhead_ns
                    || c.range != range
                    || c.through_playhead != through_playhead
                    || c.encounter != encounter
                    || c.version != session.version
                    || c.newest_first != newest_first
            })
        {
            return Err(ReadError::Stale);
        }
        let mut progress = session.observed_through();
        if let Some(c) = cursor {
            match (c.observed_through_ns, c.progress_tag) {
                (Some(Stamp(t)), Some(tag)) if tag.0 == c.tag(&self.cursor_tags) => {
                    progress = Some(t);
                }
                // Ordinary activity views can also construct a previous-page offset.
                (None, None) if encounter.is_none() => {}
                _ => return Err(ReadError::Invalid),
            }
        }
        if cache
            .as_ref()
            .is_some_and(|i| i.key != key || i.version != session.version)
        {
            *cache = None;
        }
        let index = cache.get_or_insert_with(|| Index::build(&session));
        // With no explicit window, a saved target means its encounter;
        // the lead-in is private membership evidence, not extra activity.
        let selected_encounter = if saved && encounter.is_none() && range.is_none() {
            let overview = index.overview.get_or_insert_with(|| {
                let mut builder = OverviewBuilder::new(&index.ordered);
                for (i, &(time, loc)) in index.ordered.iter().enumerate() {
                    let fact = session.fact_at(current_location(&index.replacements, loc));
                    builder.observe(i, time, &fact.body);
                }
                builder.finish(&session)
            });
            let mut summary = SourceSummary::from(&session);
            summary.target = target;
            overview.latest(&index.ordered, &summary, None)
        } else {
            encounter
        };
        // A source refresh between encounter pages must not evict the
        // expensive membership replay for the same version and selection.
        const SOURCE: usize = 0;
        const ENCOUNTER: usize = 1;
        let slot = if encounter.is_some() {
            ENCOUNTER
        } else {
            SOURCE
        };
        if index.selections[slot].as_ref().is_none_or(|s| {
            s.range != range
                || s.encounter != selected_encounter
                || s.through_playhead != through_playhead
        }) {
            index.selections[slot] = None;
            let new_overview = index.overview.is_none();
            let selection =
                Selection::build(&session, index, range, selected_encounter, through_playhead);
            // Register the reconciled tail once per version, even if the caller
            // supplied a bad selector after the index was built. A position
            // may have crossed the deadline while we decoded outside the lock.
            if new_overview
                && !saved
                && let Some(deadline) = index.overview.as_ref().and_then(|o| o.pending_idle_ns)
            {
                let mut meter = self.meter.lock().map_err(|_| ReadError::Unavailable)?;
                if let Some(live) = meter.active(key)
                    && live.version == session.version
                {
                    live.pending_idle_ns = Some(deadline);
                    if live.invalidate_settled() {
                        return Err(ReadError::Stale);
                    }
                }
            }
            index.selections[slot] = Some(selection?);
        }
        let summary = index.selections[slot]
            .as_ref()
            .ok_or(ReadError::Unavailable)?;
        let selected = &index.ordered[summary.bounds.clone()];
        let offset = cursor.map_or(0, |c| c.offset);
        if cursor.is_some() && (offset == 0 || offset >= selected.len()) {
            return Err(ReadError::Invalid);
        }
        let end = (offset + limit).min(selected.len());
        // Reverse the full selection before slicing. Reversing just a page
        // would start with the oldest group of events in large snapshots.
        let page = if newest_first {
            summary.bounds.end - end..summary.bounds.end - offset
        } else {
            summary.bounds.start + offset..summary.bounds.start + end
        };
        let overview = index.overview.as_ref().ok_or(ReadError::Unavailable)?;
        let encounters = overview.page_encounters(&index.ordered, page.clone(), newest_first);
        let page_offset = page.start - summary.bounds.start;
        let mut rows: Vec<_> = index.ordered[page]
            .iter()
            .map(|&(ts_ns, ingest_order)| Row {
                ts_ns,
                ingest_order,
                body: session
                    .fact_at(current_location(&index.replacements, ingest_order))
                    .body,
            })
            .collect();
        let mut analysis = summary.evidence.as_ref().map(|evidence| {
            evidence.project(&rows, page_offset, summary.running_since.and(progress))
        });
        if newest_first {
            rows.reverse();
            if let Some(a) = &mut analysis {
                a.reverse();
            }
        }
        let mut source = SourceSummary::from(&session);
        self.check_scope(scope)?;
        source.target = target;
        source.observed_through_ns = progress.map(|t| t.to_string());
        Ok(Page {
            battles: if encounter.is_none() && cursor.is_none() {
                overview
                    .encounters
                    .iter()
                    .map(|e| Overview::summary(&index.ordered, e))
                    .collect()
            } else {
                Vec::new()
            },
            latest_encounter: overview.latest(&index.ordered, &source, range),
            analysis,
            encounter,
            source,
            range,
            first_ts_ns: index.ordered.first().map(|e| e.0.to_string()),
            last_ts_ns: index.ordered.last().map(|e| e.0.to_string()),
            total: selected.len(),
            synthetic: index.synthetic,
            has_hits: summary.has_hits,
            has_encounters: !overview.encounters.is_empty(),
            casts: summary.casts,
            trend: summary.trend.clone(),
            overview: overview.marks.clone(),
            encounters,
            selected_marks: summary.selected_marks.clone(),
            stats: cursor.is_none().then(|| {
                let mut stats = summary.stats.clone();
                if let Some((start, now)) = summary.running_since.zip(progress) {
                    stats.update_duration(now.abs_diff(start));
                }
                stats
            }),
            players: summary.players.clone(),
            skills: summary.skills.clone(),
            rows,
            next_cursor: (end < selected.len()).then(|| {
                let mut next = Cursor {
                    through_order: playback.through_order.map(ProgressTag),
                    playhead_ns: playback.playhead_ns.map(Stamp),
                    through_playhead,
                    encounter,
                    target,
                    range,
                    version: session.version,
                    offset: end,
                    newest_first,
                    observed_through_ns: progress.map(Stamp),
                    progress_tag: None,
                };
                next.progress_tag = Some(ProgressTag(next.tag(&self.cursor_tags)));
                next
            }),
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Damage {
    #[serde(flatten)]
    source: SourceSummary,
    duration: Option<String>,
    estimated: bool,
    total: String,
    rows: Vec<DamageRow>,
    count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DamageRow {
    instance_id: String,
    damage: Option<String>,
}

impl CombatReader {
    pub(crate) fn work<T>(&self, f: impl FnOnce(&mut super::work::Work) -> Option<T>) -> Option<T> {
        f(&mut self.meter.lock().ok()?.work)
    }

    fn desktop_session(m: &Meter) -> Option<&Session> {
        if !m.formal || m.recording {
            return None;
        }
        m.session(m.current()?).filter(|s| !s.ended)
    }

    pub(crate) fn desktop_source(&self) -> Option<SourceKey> {
        let meter = self.meter.lock().ok()?;
        Some(Self::desktop_session(&meter)?.key)
    }

    pub fn desktop_live(&self) -> bool {
        self.desktop_source().is_some()
    }

    // The ranking query and reminders run outside this lock. Drop the whole
    // frame on source change, but only the ranking if new damage arrived.
    pub(crate) fn finish_overlay(
        &self,
        source: SourceKey,
        damage: Option<Damage>,
        enabled: bool,
    ) -> Result<(Option<Damage>, Option<super::minimap::Snapshot>), ReadError> {
        let meter = self.meter.lock().map_err(|_| ReadError::Unavailable)?;
        let session = Self::desktop_session(&meter)
            .filter(|s| s.key == source)
            .ok_or(ReadError::Stale)?;
        let ranking = damage.filter(|d| {
            d.source.target == ReadTarget::Session(source) && d.source.version == session.version
        });
        let map = if enabled { meter.minimap.snapshot() } else { None };
        Ok((ranking, map))
    }

    pub fn live_matches(&self, snapshot: &Damage) -> Result<bool, ReadError> {
        if !self.desktop_live() {
            return Ok(false);
        }
        Ok(self.current()?.is_some_and(|now| {
            !now.ended
                && now.target == snapshot.source.target
                && now.version == snapshot.source.version
        }))
    }

    /// Never accept a target or range from the renderer. The two small reads
    /// share the live index, and neither decoding nor serialization holds ingest.
    pub fn live_damage(&self) -> Result<Option<Damage>, ReadError> {
        if !self.desktop_live() {
            return Ok(None);
        }
        let Some(live) = self.current()?.filter(|s| !s.ended) else {
            return Ok(None);
        };
        let mut request = Query {
            target: live.target,
            version: Some(live.version),
            range: None,
            through_playhead: false,
            playback: Playback::default(),
            encounter: None,
            limit: Some(1),
            cursor: None,
            newest_first: true,
        };
        let Some(selector) = self.query(request.clone())?.latest_encounter else {
            return Ok(None);
        };
        request.encounter = Some(selector);
        let page = self.query(request)?;
        let (Some(analysis), Some(stats)) = (page.analysis, page.stats) else {
            return Ok(None);
        };
        let Some(total) = stats.total.damage else {
            return Ok(None);
        };
        if analysis.end.is_some() {
            return Ok(None);
        }
        let ranking = stats.players;
        let count = ranking.len();
        let snapshot = Damage {
            source: page.source,
            duration: analysis.duration_ns,
            estimated: stats.total.estimated_damage.is_some(),
            total: total.to_string(),
            count,
            rows: ranking
                .into_iter()
                .take(5)
                .map(|row| DamageRow {
                    instance_id: row.instance_id.to_string(),
                    damage: row.metrics.damage.map(|n| n.to_string()),
                })
                .collect(),
        };
        Ok(self.live_matches(&snapshot)?.then_some(snapshot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmk_proto::v1::{
        self, EntityAction, EntityKind, HitFlag, HitSourceKind, event, fact::Body,
    };
    use serde_json::json;

    const T: i64 = 9_007_199_254_740_993;
    const PROCESS: u64 = u64::MAX;

    fn append(reader: &CombatReader, facts: Vec<(i64, Body)>) {
        let facts = facts
            .into_iter()
            .map(|(ts_ns, body)| v1::Fact {
                source_generation: 1,
                region: v1::Region::Tw as i32,
                ts_ns,
                body: Some(body),
                source_zone: None,
                personal_zone: None,
                account_id: Some("excluded".into()),
            })
            .collect();
        reader.meter.lock().unwrap().observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::Facts(v1::FactBatch { facts })),
            },
        );
    }

    fn cast(caster: u64, skill: u64) -> Body {
        Body::SkillCast(v1::SkillCast {
            caster_instance_id: caster,
            skill_id: skill,
            target_instance_id: None,
        })
    }

    fn setup() -> (CombatReader, Query) {
        let reader = CombatReader::new(Arc::new(Mutex::new(Meter::default())));
        assert!(reader.current().unwrap().is_none());
        reader.meter.lock().unwrap().configured(
            PROCESS,
            &v1::Configure {
                source: Some(v1::configure::Source::Live(Default::default())),
                ..Default::default()
            },
        );
        reader.meter.lock().unwrap().allow_fixture_eof(PROCESS);
        reader.meter.lock().unwrap().observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::SourceStarted(v1::SourceStarted {
                    live_capture: None,
                    source_generation: 1,
                })),
            },
        );
        let target = reader.current().unwrap().unwrap().target;
        (
            reader,
            Query {
                playback: Playback::default(),
                through_playhead: false,
                target,
                encounter: None,
                range: None,
                version: None,
                cursor: None,
                limit: Some(1),
                newest_first: false,
            },
        )
    }

    #[test]
    fn minimap_rejects_an_in_flight_overlay_on_source_change_and_drops_stale_damage() {
        let (reader, _) = setup();
        let source = reader.meter.lock().unwrap().current().unwrap();
        let damage = Damage {
            source: reader.current().unwrap().unwrap(),
            duration: None,
            estimated: false,
            total: "10".into(),
            rows: vec![],
            count: 1,
        };
        append(&reader, vec![(T, cast(1, 2))]);
        let (ranking, _) = reader.finish_overlay(source, Some(damage), true).unwrap();
        assert!(ranking.is_none());
        reader.meter.lock().unwrap().observe(PROCESS, &v1::Event {
            body: Some(event::Body::SourceStarted(v1::SourceStarted { source_generation: 2, live_capture: None })),
        });
        assert!(matches!(reader.finish_overlay(source, None, true), Err(ReadError::Stale)));
    }

    #[test]
    fn query_personal_activity_requires_active_local_evidence_across_pages() {
        let (reader, mut q) = setup();
        let local = |id| {
            Body::Entity(v1::Entity {
                action: EntityAction::Upsert as i32,
                instance_id: id,
                kind: EntityKind::Player as i32,
                is_local: Some(true),
                ..Default::default()
            })
        };
        append(
            &reader,
            vec![
                (T - 1, local(7)),
                (T, cast(8, 1)),
                (T + 1, cast(7, 1)),
                (T + 2, local(8)),
                (T + 3, cast(8, 1)),
                (T + 4, Body::Zone(Default::default())),
                (T + 5, cast(7, 1)),
                (T + 6, Body::Hit(Default::default())),
                (T + 7, Body::Synthetic(Default::default())),
            ],
        );
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 7,
        });
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.rows.len(), 1);
        let json = serde_json::to_value(&page).unwrap();
        assert_eq!(json["trend"][0]["localCasts"], 0);
        assert_eq!(json["trend"][1]["localCasts"], 1);
        assert!(json["trend"][3]["localCasts"].is_null());
        assert!(json["trend"][5]["localCasts"].is_null());
        assert_eq!(json["synthetic"], true);
        assert_eq!(json["hasHits"], true);
        q.cursor = page.next_cursor;
        let next = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        assert_eq!(next["trend"], json["trend"]);
        q.cursor = None;
        q.range = Some(TimeRange {
            start_ns: T + 5,
            end_ns: i128::from(T) + 6,
        });
        let after = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert!(after["trend"][0]["localCasts"].is_null());
        assert_eq!(after["hasHits"], false);
    }

    #[test]
    fn query_unidentified_cast_makes_the_whole_local_bin_unknown() {
        for boundary in [
            Body::Zone(Default::default()),
            Body::Entity(v1::Entity {
                action: EntityAction::Upsert as i32,
                instance_id: 8,
                kind: EntityKind::Player as i32,
                is_local: Some(true),
                ..Default::default()
            }),
        ] {
            let (reader, q) = setup();
            let local = Body::Entity(v1::Entity {
                action: EntityAction::Upsert as i32,
                instance_id: 7,
                kind: EntityKind::Player as i32,
                is_local: Some(true),
                ..Default::default()
            });
            append(
                &reader,
                vec![
                    (T, local.clone()),
                    (T, cast(7, 1)),
                    (T, boundary),
                    (T, cast(7, 1)),
                    (T, Body::Zone(Default::default())),
                    (T, local),
                    (T, cast(7, 1)),
                ],
            );
            let page = reader.query(q).unwrap();
            assert_eq!(page.trend[0].casts, 3);
            assert_eq!(page.trend[0].local_casts, None);
        }
    }

    #[test]
    fn query_maximum_timestamp_has_a_representable_successor() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![(i64::MAX, cast(7, 1)), (i64::MAX, cast(8, 2))],
        );
        let wire = json!({"startNs":i64::MAX.to_string(), "endNs":"9223372036854775808"});
        q.range = Some(serde_json::from_value(wire.clone()).unwrap());
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.casts, 2);
        assert_eq!(serde_json::to_value(page.range).unwrap(), wire);
        q.cursor = page.next_cursor;
        assert_eq!(reader.query(q).unwrap().rows[0].ts_ns, i64::MAX);
    }

    #[test]
    fn query_overview_is_independent_of_range_and_detail_page() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![
                (T, cast(1, 1)),
                (T + 103, Body::Effect(Default::default())),
                (T + 303, cast(2, 1)),
                (T + 304, cast(2, 2)),
                (T + 503, Body::HealthObservation(Default::default())),
                (T + 1000, cast(1, 3)),
            ],
        );
        q.range = Some(TimeRange {
            start_ns: T + 200,
            end_ns: i128::from(T) + 400,
        });
        let first = reader.query(q.clone()).unwrap();
        let wire = serde_json::to_value(&first).unwrap();
        assert_eq!(first.casts, 2);
        assert_eq!(first.rows.len(), 1);
        assert_eq!(wire["overview"]["effects"], json!([(T + 103).to_string()]));
        assert_eq!(
            wire["overview"]["healthObservations"],
            json!([(T + 503).to_string()])
        );
        assert_eq!(
            wire["overview"]["casts"],
            json!([T.to_string(), (T + 303).to_string(), (T + 1000).to_string()])
        );
        q.cursor = first.next_cursor;
        let second = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        assert_eq!(wire["overview"], second["overview"]);
        q.cursor = None;
        q.range = Some(TimeRange {
            start_ns: T + 304,
            end_ns: i128::from(T) + 305,
        });
        let clipped = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert_eq!(wire["overview"], clipped["overview"]);
        assert_eq!(
            clipped["selectedMarks"]["casts"],
            json!([(T + 304).to_string()])
        );
    }

    #[test]
    fn query_newest_first_has_full_activity_lanes_on_every_page() {
        let (reader, query) = setup();
        append(
            &reader,
            vec![
                (T, cast(7, 1)),
                (T + 1, Body::Effect(Default::default())),
                (T + 1, Body::HealthObservation(Default::default())),
            ],
        );
        let mut q: Query = serde_json::from_value(json!({
            "target": query.target, "newestFirst": true, "limit": 1,
        }))
        .unwrap();
        for kind in ["healthObservation", "effect", "skillCast"] {
            let page = reader.query(q.clone()).unwrap();
            let json = serde_json::to_value(&page).unwrap();
            assert_eq!(json["rows"][0]["kind"], kind);
            assert_eq!(page.casts, 1);
            assert_eq!(page.total, 3);
            assert_eq!(page.casts, page.trend.iter().map(|p| p.casts).sum::<u32>());
            assert_eq!(page.casts, page.skills.iter().map(|s| s.casts).sum::<u32>());
            assert_eq!(
                page.total,
                page.trend.iter().map(|p| p.events as usize).sum::<usize>()
            );
            assert_eq!(json["trend"][0]["casts"], 1);
            assert_eq!(json["trend"][1]["effects"], 1);
            assert_eq!(json["trend"][1]["healthObservations"], 1);
            q.cursor = page.next_cursor;
            if q.cursor.is_some() {
                let mut wrong = query.clone();
                wrong.cursor = q.cursor;
                assert!(matches!(reader.query(wrong), Err(ReadError::Stale)));
            }
        }
        assert!(q.cursor.is_none());
    }

    #[test]
    fn query_half_open_preserves_ties() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![(T + 1, cast(1, 3)), (T, cast(1, 2)), (T, cast(1, 1))],
        );
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        let left = reader.query(q.clone()).unwrap();
        assert_eq!(left.casts, 2);
        assert_eq!(left.trend.iter().map(|p| p.casts).sum::<u32>(), 2);
        assert_eq!(left.skills.len(), 2);
        assert_eq!(left.rows.len(), 1);
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T) + 2,
        });
        let right = reader.query(q.clone()).unwrap();
        assert_eq!(right.casts, 1);
        q.range = None;
        let first = reader.query(q.clone()).unwrap();
        assert_eq!(first.casts, 3);
        assert_eq!(first.rows[0].ts_ns, T);
        assert_eq!(
            serde_json::to_value(&first).unwrap()["rows"][0]["skillId"],
            "2"
        );
        q.cursor = Some(first.next_cursor.unwrap());
        let second = reader.query(q.clone()).unwrap();
        assert_eq!(second.casts, 3);
        assert_eq!(
            serde_json::to_value(&second).unwrap()["rows"][0]["skillId"],
            "1"
        );
        q.cursor = Some(second.next_cursor.unwrap());
        let third = reader.query(q).unwrap();
        assert_eq!(third.rows[0].ts_ns, T + 1);
        assert!(third.next_cursor.is_none());
    }

    #[test]
    fn query_invalidates_stale_cursor() {
        let (reader, mut q) = setup();
        append(&reader, vec![(T, cast(1, 1)), (T + 1, cast(1, 1))]);
        let first = reader.query(q.clone()).unwrap();
        q.cursor = Some(first.next_cursor.unwrap());
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.range = None;
        append(&reader, vec![(T, cast(1, 2))]);
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.cursor = None;
        q.version = Some(first.source.version);
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.version = None;
        assert_eq!(reader.query(q).unwrap().casts, 3);
    }

    #[test]
    fn query_player_evidence_survives_selection_but_not_removal_or_switch() {
        let (reader, mut q) = setup();
        let entity = |action: v1::EntityAction| {
            Body::Entity(v1::Entity {
                action: action as i32,
                instance_id: 7,
                kind: v1::EntityKind::Player as i32,
                ..Default::default()
            })
        };
        append(
            &reader,
            vec![
                (T, cast(7, 1)),
                (T - 1, entity(v1::EntityAction::Upsert)),
                (T, cast(7, 1)),
                (T, entity(v1::EntityAction::Remove)),
                (T, cast(7, 1)),
                (T, cast(8, 1)),
            ],
        );
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.players.len(), 1);
        assert_eq!(page.players[0].casts, 2);
        assert_eq!(page.skills.len(), 2);
        assert_eq!(page.skills[0].casts, 3);
        assert_eq!(page.casts, 4);
        reader.meter.lock().unwrap().observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::SourceStarted(v1::SourceStarted {
                    live_capture: None,
                    source_generation: 2,
                })),
            },
        );
        reader.meter.lock().unwrap().observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::Facts(v1::FactBatch {
                    facts: vec![
                        v1::Fact {
                            ts_ns: T,
                            source_generation: 2,
                            body: Some(cast(7, 1)),
                            ..Default::default()
                        };
                        2
                    ],
                })),
            },
        );
        let next = reader.current().unwrap().unwrap().target;
        assert_ne!(next, q.target);
        q.target = next;
        q.cursor = page.next_cursor;
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.cursor = None;
        let page = reader.query(q).unwrap();
        assert_eq!(page.casts, 2);
        assert!(page.players.is_empty());
    }

    #[test]
    fn query_empty_and_limits() {
        let (reader, mut q) = setup();
        let empty = reader.query(q.clone()).unwrap();
        assert!(empty.rows.is_empty() && empty.trend.is_empty() && empty.next_cursor.is_none());
        append(
            &reader,
            vec![(i64::MAX, cast(7, 1)), (i64::MIN, cast(7, 1))],
        );
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.casts, 2);
        assert_eq!(page.rows[0].ts_ns, i64::MIN);
        assert_eq!(page.trend.iter().map(|p| p.events).sum::<u32>(), 2);
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T),
        });
        assert_eq!(reader.query(q.clone()).unwrap().casts, 0);
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T),
        });
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Invalid)));
        q.range = None;
        q.limit = Some(0);
        assert!(matches!(reader.query(q), Err(ReadError::Invalid)));
    }

    #[test]
    fn query_position_burst_preserves_combat_budget_and_cursor() {
        let (reader, mut q) = setup();
        reader.meter.lock().unwrap().budget = 1024;
        append(&reader, vec![(T, cast(1, 3)), (T + 1, cast(1, 4))]);
        let first = reader.query(q.clone()).unwrap();
        q.cursor = first.next_cursor;
        append(
            &reader,
            (0..4096)
                .map(|i| {
                    (
                        T + i,
                        Body::CharacterPosition(v1::CharacterPosition {
                            instance_id: 1,
                            is_teammate: (i % 2 == 0).then_some(true),
                            ..Default::default()
                        }),
                    )
                })
                .collect(),
        );
        let next = reader.query(q).unwrap();
        assert_eq!((next.total, next.casts), (2, 2));
        assert_eq!(next.rows[0].body, Some(cast(1, 4)));
        assert!(next.next_cursor.is_none());
        let meter = reader.meter.lock().unwrap();
        let session = meter.session(meter.current().unwrap()).unwrap();
        assert!(!session.incomplete);
        assert_eq!(session.facts().count(), 2);
    }

    #[test]
    fn query_roster_is_retained_privately_without_activity() {
        let (reader, mut q) = setup();
        let roster = Body::PartyRoster(v1::PartyRoster {
            zone_generation: 1,
            local_character_id: "excluded-local".into(),
            change: Some(v1::party_roster::Change::Snapshot(v1::PartySnapshot {
                character_ids: vec!["excluded-local".into(), "excluded-member".into()],
            })),
        });
        append(
            &reader,
            vec![
                (T - 1, roster.clone()),
                (T, cast(1, 3)),
                (T, roster.clone()),
                (T + 1, cast(1, 4)),
                (T + 2, roster.clone()),
            ],
        );
        let first = reader.query(q.clone()).unwrap();
        assert_eq!((first.total, first.casts), (2, 2));
        assert_eq!(first.first_ts_ns, Some(T.to_string()));
        assert_eq!(first.last_ts_ns, Some((T + 1).to_string()));
        assert_eq!(first.trend.iter().map(|p| p.events).sum::<u32>(), 2);
        assert!(!serde_json::to_string(&first).unwrap().contains("excluded"));
        assert_eq!(first.rows[0].body, Some(cast(1, 3)));
        q.cursor = first.next_cursor;
        let next = reader.query(q).unwrap();
        assert_eq!(next.rows[0].body, Some(cast(1, 4)));
        assert!(next.next_cursor.is_none());
        let meter = reader.meter.lock().unwrap();
        let session = meter.session(meter.current().unwrap()).unwrap();
        assert_eq!(session.facts().next().unwrap().body, Some(roster));
    }

    #[test]
    fn query_roster_only_obeys_the_source_budget() {
        let (reader, q) = setup();
        reader.meter.lock().unwrap().budget = 1024;
        let change = Body::PartyRoster(v1::PartyRoster {
            zone_generation: 1,
            local_character_id: "excluded-local".into(),
            change: Some(v1::party_roster::Change::Invalidated(
                v1::PartyInvalidated {},
            )),
        });
        append(&reader, vec![(T, change); 128]);
        let page = reader.query(q).unwrap();
        assert_eq!(page.total, 0);
        assert!(page.rows.is_empty() && page.trend.is_empty() && page.next_cursor.is_none());
        let meter = reader.meter.lock().unwrap();
        let session = meter.session(meter.current().unwrap()).unwrap();
        assert!(session.incomplete);
        assert!(session.bytes <= 1024);
        assert!((1..128).contains(&session.facts().count()));
    }

    #[test]
    fn query_ipc_retains_facts_and_precision_without_private_identity() {
        let (reader, _) = setup();
        append(
            &reader,
            vec![
                (T, cast(u64::MAX, 0)),
                (T, Body::Zone(Default::default())),
                (
                    T,
                    Body::HealthObservation(v1::HealthObservation {
                        previous_hp: u64::MAX,
                        current_hp: 0,
                        target_instance_id: 42,
                    }),
                ),
                (T, Body::Effect(Default::default())),
                (T, Body::SkillEnhancement(Default::default())),
                (
                    T,
                    Body::Entity(v1::Entity {
                        character_id: Some("excluded-character".into()),
                        instance_id: 42,
                        ..Default::default()
                    }),
                ),
                (T, Body::Hit(Default::default())),
            ],
        );
        let target = json!({"session":{"process": "18446744073709551615", "source": "1"}});
        let range = json!({"startNs":"9007199254740993","endNs":"9007199254740994"});
        let req = || {
            serde_json::from_value::<Query>(json!({"target":target,"range":range,"version":"2"}))
                .unwrap()
        };
        let page = serde_json::to_value(reader.query(req()).unwrap()).unwrap();
        assert_eq!(page["target"], target);
        assert_eq!(page["range"], range);
        assert_eq!(page["version"], "2");
        assert_eq!(page["completeness"], "unknown");
        assert_eq!(page["total"], 7);
        assert_eq!(page["rows"][0]["tsNs"], "9007199254740993");
        assert_eq!(page["rows"][0]["casterInstanceId"], "18446744073709551615");
        assert_eq!(page["rows"][2]["previousHp"], "18446744073709551615");
        assert_eq!(page["rows"][2]["currentHp"], "0");
        assert_eq!(page["rows"][6]["damage"], json!(null));
        assert!(!page.to_string().contains("excluded"));
        assert_eq!(
            page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["kind"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "skillCast",
                "zone",
                "healthObservation",
                "effect",
                "skillEnhancement",
                "entity",
                "hit"
            ]
        );
        let mut meter = reader.meter.lock().unwrap();
        let key = meter.current().unwrap();
        meter.lost(key);
        drop(meter);
        assert_eq!(
            serde_json::to_value(reader.current().unwrap()).unwrap()["completeness"],
            "incomplete"
        );
    }

    #[test]
    #[ignore = "synthetic high-cardinality page measurement"]
    fn query_many_skill_pairs() {
        let (reader, mut q) = setup();
        q.limit = Some(256);
        for actor in 1..=1_000 {
            let entity = Body::Entity(v1::Entity {
                action: EntityAction::Upsert as i32,
                instance_id: actor,
                kind: EntityKind::Player as i32,
                ..Default::default()
            });
            let mut events = vec![(T, entity)];
            events.extend((1..=1_000).map(|skill| (T + 1, cast(actor, skill))));
            append(&reader, events);
        }
        for index in 1..=2 {
            let mut page = reader.query(q.clone()).unwrap();
            assert_eq!(page.skills.len(), 1_000_000);
            assert_eq!(page.players.len(), 1_000);
            assert_eq!(page.rows.len(), 256);
            page.rows.clear();
            let size = serde_json::to_vec(&page).unwrap().len();
            eprintln!("page {index} summary JSON bytes: {size}");
            q.cursor = Some(page.next_cursor.unwrap());
        }
    }

    #[test]
    #[ignore = "large synthetic query measurement"]
    fn query_large_stream() {
        let (reader, mut q) = setup();
        q.limit = Some(512);
        for i in 0..2980 {
            append(&reader, (0..1000).map(|j| (T + i, cast(7, j))).collect());
        }
        let started = std::time::Instant::now();
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.total, 2_980_000);
        assert_eq!(page.casts, 2_980_000);
        assert_eq!(page.skills.len(), 1000);
        assert_eq!(page.trend.iter().map(|p| p.events).sum::<u32>(), 2_980_000);
        assert_eq!(page.rows.len(), 512);
        let index_bytes = reader
            .cache
            .lock()
            .unwrap()
            .index
            .as_ref()
            .unwrap()
            .ordered
            .capacity()
            * size_of::<Entry>();
        eprintln!(
            "first page: {:?}, index capacity: {index_bytes} bytes",
            started.elapsed()
        );
        q.cursor = Some(page.next_cursor.unwrap());
        let started = std::time::Instant::now();
        let next = reader.query(q).unwrap();
        eprintln!("next page: {:?}", started.elapsed());
        assert_eq!(next.rows[488].ts_ns, T + 1);
        assert_eq!(next.casts, 2_980_000);
    }

    fn player(id: u64) -> Body {
        Body::Entity(v1::Entity {
            instance_id: id,
            action: EntityAction::Upsert as i32,
            kind: EntityKind::Player as i32,
            character_id: Some(format!("excluded-{id}")),
            is_local: Some(id == 1),
            ..Default::default()
        })
    }

    fn hit(id: u64, revision: u32, actor: u64, amount: Option<u64>) -> Body {
        Body::Hit(v1::Hit {
            hit_id: id,
            revision,
            attacker_instance_id: Some(actor),
            source_kind: HitSourceKind::Skill as i32,
            source_id: Some(actor * 10),
            damage: amount,
            countable: amount.is_some(),
            flags: vec![if amount == Some(40) {
                HitFlag::Critical
            } else {
                HitFlag::DefenseBreak
            } as i32],
            ..Default::default()
        })
    }

    #[test]
    fn hit_exposure_obeys_time_then_order() {
        let (reader, q) = setup();
        let effect = |action: v1::EffectAction, n| {
            Body::Effect(v1::Effect {
                instance_id: 7,
                target_instance_id: 2,
                action: action.into(),
                stacks: Some(n),
                ..Default::default()
            })
        };
        use v1::EffectAction::*;
        append(
            &reader,
            vec![
                (T + 3, effect(End, 0)),
                (T + 2, effect(Update, 2)),
                (T + 2, hit(3, 1, 1, Some(5))),
                (T + 2, effect(End, 0)),
                (T, effect(Apply, 1)),
                (T + 4, hit(3, 2, 2, Some(6))),
            ],
        );
        let version = reader.query(q.clone()).unwrap().source.version;
        let detail = reader.hit(q.target, 3, version).unwrap();
        assert_eq!(detail.observation.active.len(), 1);
        let layer = &detail.observation.active[0];
        assert_eq!(
            (layer.previous, layer.count, layer.consumed_by.as_ref()),
            (Some(1), Some(2), None)
        );
    }

    #[test]
    fn hit_detail_tracks_original_time_and_revision() {
        let (reader, q) = setup();
        let id = u64::MAX;
        append(&reader, vec![(T, hit(id, 1, 1, Some(100)))]);
        let old = reader.query(q.clone()).unwrap().source.version;
        append(&reader, vec![(T + 4, hit(id, 2, 2, Some(150)))]);
        let version = reader.query(q.clone()).unwrap().source.version;
        let detail = reader.hit(q.target, id, version).unwrap();
        let Some(Body::Hit(current)) = &detail.current.body else {
            panic!()
        };
        let damage = current.damage;
        assert_eq!(damage, Some(150));
        let wire = serde_json::to_value(detail).unwrap();
        assert_eq!(wire["version"], version.to_string());
        assert_eq!(wire["current"]["hitId"], "18446744073709551615");
        assert_eq!(wire["current"]["tsNs"], "9007199254740993");
        assert_eq!(wire["current"]["attackerInstanceId"], "2");
        assert_eq!(wire["current"]["revision"], 2);
        assert_eq!(wire["revisions"].as_array().unwrap().len(), 2);
        assert_eq!(wire["revisions"][0]["damage"], "100");
        assert_eq!(wire["revisions"][1]["tsNs"], "9007199254740997");
        assert_eq!(wire["revisions"][1]["damage"], "150");
        assert!(!wire.to_string().contains("excluded"));
        assert!(matches!(
            reader.hit(q.target, id, old),
            Err(ReadError::Stale)
        ));
        let other = ReadTarget::Session(SourceKey {
            process: PROCESS,
            source: 2,
        });
        assert!(matches!(
            reader.hit(other, id, version),
            Err(ReadError::NotFound)
        ));
        assert!(matches!(
            reader.hit(q.target, 0, version),
            Err(ReadError::NotFound)
        ));

        append(&reader, vec![(T + 5, hit(id, 3, 2, None))]);
        assert!(matches!(
            reader.hit(q.target, id, version),
            Err(ReadError::Stale)
        ));
        let page = reader.query(q.clone()).unwrap();
        assert!(page.latest_encounter.is_none());
        let revoked = reader.hit(q.target, id, page.source.version).unwrap();
        assert_eq!(revoked.revisions.len(), 3);
        assert_eq!(revoked.current.body, Some(hit(id, 3, 2, None)));
    }

    #[test]
    fn hit_detail_keeps_first_copy_of_each_revision_even_with_late_original() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (T + 10, hit(8, 3, 1, Some(20))),
                (T + 9, hit(8, 3, 1, Some(50))),
                (T, hit(8, 1, 2, Some(10))),
            ],
        );
        let page = reader.query(q.clone()).unwrap();
        let detail = reader.hit(q.target, 8, page.source.version).unwrap();
        assert_eq!(detail.current.body, page.rows[0].body);
        assert_eq!(detail.current.ingest_order, page.rows[0].ingest_order);
        assert_eq!(detail.current.ts_ns, T);
        assert_eq!(detail.revisions.len(), 2);
        assert_eq!(detail.revisions[0].ts_ns, T);
        assert_eq!(detail.revisions[1].ts_ns, T + 10);
    }

    #[test]
    fn hit_detail_projects_exact_points_and_evidence_on_every_encounter_page() {
        let (reader, mut all) = setup();
        let start = T + 32_045_000_000;
        let next = T + 32_087_000_000;
        append(
            &reader,
            vec![
                (T, player(1)),
                (T + 1, hit(1, 1, 1, Some(40))),
                (start, hit(2, 1, 2, Some(100))),
                (start + 1, cast(1, u64::MAX)),
                (start + 2, cast(2, 20)),
                (next, hit(3, 1, 2, Some(20))),
                (next + 1, player(2)),
                (next + 2, hit(2, 2, 1, Some(150))),
                (next + 16 * SECOND, cast(1, 10)),
            ],
        );
        all.newest_first = true;
        let latest = reader.query(all.clone()).unwrap();
        assert!(latest.encounters.is_empty());
        let selector = latest.latest_encounter.unwrap();
        assert_eq!(selector.first_ts_ns, start);
        let mut q = Query {
            encounter: Some(selector),
            limit: Some(2),
            newest_first: false,
            ..all.clone()
        };
        let first = reader.query(q.clone()).unwrap();
        let wire = serde_json::to_value(&first).unwrap();
        let analysis = &wire["analysis"];
        assert_eq!(analysis["startNs"], start.to_string());
        assert_eq!(analysis["endNs"], (next + 15 * SECOND).to_string());
        assert_eq!(analysis["durationNs"], "15042000000");
        assert_eq!(analysis["end"]["reason"], "idle");
        assert_eq!(analysis["localInstanceId"], "1");
        let points = &analysis["points"];
        assert_eq!(points[0]["hitId"], "2");
        assert_eq!(points[0]["tsNs"], start.to_string());
        assert_eq!(points[0]["damage"], "150");
        assert_eq!(points[0]["playerInstanceId"], "1");
        assert_eq!(points[0]["skillId"], "10");
        assert_eq!(points[1]["skillId"], u64::MAX.to_string());
        assert_eq!(points[1]["tsNs"], (start + 1).to_string());
        assert_eq!(points[1]["playerInstanceId"], "1");
        q.cursor = first.next_cursor;
        let second = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        let points = &second["analysis"]["points"];
        assert_eq!(points[0]["kind"], "skillCast");
        assert_eq!(points[0]["playerInstanceId"], json!(null));
        assert_eq!(points[1]["hitId"], "3");
        assert_eq!(points[1]["tsNs"], next.to_string());
        assert_eq!(points[1]["playerInstanceId"], json!(null));
        assert_eq!(points[1]["localInstanceId"], "1");
        q.cursor = None;
        q.range = Some(TimeRange {
            start_ns: start,
            end_ns: next.into(),
        });
        q.limit = Some(512);
        let sliced = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert_eq!(sliced["analysis"]["points"].as_array().unwrap().len(), 3);
        assert_eq!(sliced["analysis"]["durationNs"], "42000000");
        assert_eq!(sliced["stats"]["damage"], "150");

        all.range = Some(TimeRange {
            start_ns: T,
            end_ns: start.into(),
        });
        let earlier = reader.query(all).unwrap().latest_encounter.unwrap();
        assert_eq!(earlier.first_ts_ns, T + 1);
    }

    #[test]
    fn hit_detail_local_player_persists_across_an_empty_window() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (0, player(1)),
                (SECOND, hit(1, 1, 1, Some(100))),
                (5 * SECOND, cast(1, 10)),
            ],
        );
        let mut q = single_encounter(&reader, &all, 0);
        q.range = Some(TimeRange {
            start_ns: 2 * SECOND,
            end_ns: (5 * SECOND).into(),
        });
        let page = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert_eq!(page["analysis"]["points"], json!([]));
        assert_eq!(page["analysis"]["localInstanceId"], "1");
    }

    #[test]
    fn hit_detail_local_player_confirmed_mid_window_cannot_cover_the_leading_gap() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (SECOND, hit(1, 1, 1, Some(100))),
                (4 * SECOND, player(1)),
                (4 * SECOND, cast(1, 10)),
                (5 * SECOND, cast(1, 10)),
            ],
        );
        let mut q = single_encounter(&reader, &all, 0);
        q.range = Some(TimeRange {
            start_ns: 2 * SECOND,
            end_ns: (5 * SECOND).into(),
        });
        let page = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        assert_eq!(page["analysis"]["localInstanceId"], json!(null));
        assert_eq!(page["analysis"]["points"][0]["localInstanceId"], "1");
        assert_eq!(page["analysis"]["points"][0]["playerInstanceId"], "1");

        q.range.as_mut().unwrap().start_ns = 4 * SECOND;
        let aligned = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert_eq!(aligned["analysis"]["localInstanceId"], "1");
    }

    #[test]
    fn hit_detail_includes_eof_ties_and_preserves_missing_evidence() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (T, hit(1, 1, 1, Some(0))),
                (T + SECOND, hit(2, 1, 1, Some(40))),
            ],
        );
        finish_recording(&reader, T + SECOND);
        let q = single_encounter(&reader, &all, 0);
        let wire = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        let a = &wire["analysis"];
        assert_eq!(a["end"]["reason"], "recordingEof");
        assert_eq!(a["endNs"], (T + SECOND).to_string());
        assert_eq!(a["durationNs"], "1000000000");
        assert_eq!(a["points"][0]["damage"], "0");
        assert_eq!(a["points"][1]["damage"], "40");
        assert_eq!(a["points"][0]["playerInstanceId"], json!(null));
        assert_eq!(a["localInstanceId"], json!(null));
        assert!(a["points"][0].get("modifiers").is_none());
        assert!(a["points"][0].get("stacks").is_none());
        assert!(a["points"][0].get("profession").is_none());
    }

    fn encounters(reader: &CombatReader, q: &Query) -> serde_json::Value {
        let page = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        page["encounters"].clone()
    }

    #[test]
    fn encounters_keep_full_bounds_on_partial_and_reverse_pages() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![
                (T + 5, hit(2, 1, 1, Some(0))),
                (T, hit(1, 1, 2, Some(10))),
                (T + 1, cast(2, 3)),
                (T + 5, Body::Zone(Default::default())),
                (T + 5, hit(3, 1, 1, Some(20))),
            ],
        );
        // Build the index from an empty selection, then select only a cast.
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T) + 1,
        });
        assert_eq!(encounters(&reader, &q), json!([]));
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T) + 2,
        });
        let partial = encounters(&reader, &q);
        assert_eq!(partial[0]["firstTsNs"], T.to_string());
        assert_eq!(partial[0]["lastTsNs"], (T + 5).to_string());
        assert_eq!(partial[0]["hits"], 2);

        q.range = None;
        q.newest_first = true;
        q.limit = Some(3);
        let first = reader.query(q.clone()).unwrap();
        let page = serde_json::to_value(&first).unwrap();
        let spans = page["encounters"].as_array().unwrap();
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0]["hits"], 1);
        assert_eq!(spans[0]["firstIngestOrder"], page["rows"][0]["ingestOrder"]);
        assert_eq!(spans[1]["lastIngestOrder"], page["rows"][2]["ingestOrder"]);
        assert_eq!(spans[1], partial[0]);
        q.cursor = first.next_cursor;
        assert_eq!(encounters(&reader, &q), partial);
    }

    #[test]
    fn encounters_rebuild_after_late_retraction_and_original() {
        let (reader, mut q) = setup();
        q.limit = Some(2);
        let second = 1_000_000_000;
        append(
            &reader,
            vec![
                (0, hit(1, 1, 1, Some(10))),
                (10 * second, hit(2, 1, 1, Some(10))),
                (20 * second, hit(3, 1, 2, Some(10))),
            ],
        );
        assert_eq!(encounters(&reader, &q)[0]["hits"], 3);
        let mut next = q.clone();
        next.cursor = reader.query(q.clone()).unwrap().next_cursor;
        append(&reader, vec![(21 * second, hit(2, 2, 1, None))]);
        assert!(matches!(reader.query(next), Err(ReadError::Stale)));
        q.limit = Some(5);
        let revised = encounters(&reader, &q);
        assert_eq!(revised[0]["hits"], 1);
        assert_eq!(revised[1]["firstTsNs"], "20000000000");
        append(&reader, vec![(40 * second, hit(4, 2, 1, Some(0)))]);
        assert_eq!(encounters(&reader, &q).as_array().unwrap().len(), 3);
        append(&reader, vec![(12 * second, hit(4, 1, 1, None))]);
        let merged = encounters(&reader, &q);
        assert_eq!(merged.as_array().unwrap().len(), 1);
        assert_eq!(merged[0]["hits"], 3);
        assert_eq!(merged[0]["lastTsNs"], "20000000000");
    }

    #[test]
    fn slow_live_selection_does_not_block_saved_authorization() {
        let (reader, _) = setup();
        let reader = Arc::new(reader);
        let blocked = reader.cache.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let other = Arc::clone(&reader);
        let worker = std::thread::spawn(move || {
            let reply = other.hit(ReadTarget::Saved(7), 1, 1);
            let _ = tx.send(matches!(reply, Err(ReadError::NotFound)));
        });
        let result = rx.recv_timeout(std::time::Duration::from_secs(2));
        drop(blocked);
        worker.join().unwrap();
        assert_eq!(result, Ok(true));
    }

    #[test]
    fn encounters_stay_with_their_source_after_end() {
        let (reader, q) = setup();
        append(&reader, vec![(0, hit(1, 1, 1, Some(10)))]);
        let last = encounters(&reader, &q);
        assert_eq!(last[0]["hits"], 1);
        let mut meter = reader.meter.lock().unwrap();
        meter.observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::SourceStarted(v1::SourceStarted {
                    live_capture: None,
                    source_generation: 2,
                })),
            },
        );
        meter.observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        source_generation: 2,
                        ts_ns: 1,
                        region: v1::Region::Tw as i32,
                        source_zone: None,
                        personal_zone: None,
                        account_id: Some("excluded".into()),
                        body: Some(hit(1, 1, 1, Some(5))),
                    }],
                })),
            },
        );
        drop(meter);
        let mut next = q.clone();
        next.target = reader.current().unwrap().unwrap().target;
        assert_eq!(encounters(&reader, &next)[0]["firstTsNs"], "1");
        assert!(reader.query(q.clone()).unwrap().source.ended);
        assert_eq!(encounters(&reader, &q), last);
    }

    #[test]
    fn encounters_match_batched_and_incremental_playback() {
        let events = vec![
            (T, hit(1, 1, 1, None)),
            (T, hit(2, 1, 2, Some(2))),
            (T, Body::Zone(Default::default())),
            (T, hit(3, 1, 2, Some(3))),
            (T + 15_000_000_000, hit(4, 1, 2, Some(4))),
            // A delayed correction stays before the zone change, even at a tie.
            (T + 17_000_000_000, hit(1, 2, 1, Some(1))),
        ];
        let (fast, mut q) = setup();
        let (incremental, _) = setup();
        q.limit = Some(10);
        append(&fast, events.clone());
        for event in events {
            append(&incremental, vec![event]);
            incremental.query(q.clone()).unwrap();
        }
        let fast = fast.query(q.clone()).unwrap();
        let realtime = incremental.query(q).unwrap();
        assert_eq!(fast.encounters, realtime.encounters);
        assert_eq!(fast.encounters.len(), 3);
        assert_eq!(fast.encounters[0].hits, 2);
        assert_eq!(
            fast.encounters[0].first_ingest_order,
            fast.rows[0].ingest_order
        );
        assert_eq!(
            fast.encounters[1].first_ingest_order,
            fast.rows[3].ingest_order
        );
    }

    #[test]
    fn encounters_are_bounded_by_the_requested_page() {
        let (reader, mut q) = setup();
        append(
            &reader,
            (0..1000)
                .map(|id| (id as i64 * 15_000_000_000, hit(id, 1, 1, Some(1))))
                .collect(),
        );
        q.limit = Some(3);
        let first = reader.query(q.clone()).unwrap();
        let spans = encounters(&reader, &q);
        assert_eq!(spans.as_array().unwrap().len(), 3);
        assert_eq!(spans[2]["firstTsNs"], "30000000000");
        q.cursor = first.next_cursor;
        assert_eq!(encounters(&reader, &q)[0]["firstTsNs"], "45000000000");
    }

    const SECOND: i64 = 1_000_000_000;

    fn single_encounter(reader: &CombatReader, q: &Query, index: usize) -> Query {
        let page = reader
            .query(Query {
                limit: Some(512),
                ..q.clone()
            })
            .unwrap();
        let key = &page.encounters[index];
        serde_json::from_value(json!({
            "target": page.source.target,
            "encounter": {
                "target": page.source.target,
                "version": page.source.version.to_string(),
                "firstTsNs": key.first_ts_ns.to_string(),
                "firstIngestOrder": key.first_ingest_order.to_string()
            }
        }))
        .unwrap()
    }

    fn end(source_generation: u64, recording_eof_ns: Option<i64>) -> v1::Event {
        v1::Event {
            body: Some(event::Body::CaptureEnded(v1::CaptureEnded {
                source_generation,
                recording_eof_ns,
            })),
        }
    }

    fn finish_recording(reader: &CombatReader, time: i64) {
        reader
            .meter
            .lock()
            .unwrap()
            .observe(PROCESS, &end(1, Some(time)));
    }

    #[test]
    fn playback_window_includes_ties_and_uses_elapsed_time_without_widening_selection() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (0, hit(1, 1, 1, Some(20))),
                (10 * SECOND, hit(2, 1, 1, Some(60))),
                (10 * SECOND, hit(3, 1, 1, Some(40))),
                (12 * SECOND, hit(4, 1, 1, Some(20))),
                (12 * SECOND, hit(5, 1, 1, Some(20))),
            ],
        );
        finish_recording(&reader, 12 * SECOND);
        let key = single_encounter(&reader, &all, 0).encounter.unwrap();
        let request = |start: i64, end: i64, playback: bool| {
            serde_json::from_value::<Query>(json!({
                "target": key.target, "encounter": key, "throughPlayhead": playback,
                "range": { "startNs": start.to_string(), "endNs": (end + 1).to_string() },
                "limit": 1
            }))
            .unwrap()
        };
        let instant = reader
            .query(request(10 * SECOND, 10 * SECOND, true))
            .unwrap();
        assert_eq!(instant.total, 2);
        assert_eq!(instant.stats.unwrap().total.dps, None);
        let manual = reader
            .query(request(10 * SECOND, 10 * SECOND, false))
            .unwrap();
        assert!(manual.stats.unwrap().total.dps.unwrap() > 1e9);
        let tail = reader
            .query(request(10 * SECOND, 12 * SECOND, true))
            .unwrap();
        assert_eq!(tail.total, 4);
        assert_eq!(tail.stats.unwrap().total.dps, Some(70.0));
        let mut other = request(10 * SECOND, 12 * SECOND, false);
        assert!(matches!(
            reader.query(other.clone()),
            Err(ReadError::Invalid)
        ));
        other.cursor = tail.next_cursor;
        assert!(matches!(reader.query(other), Err(ReadError::Stale)));
    }

    #[test]
    fn playback_window_never_crosses_zone_or_idle_boundary_ties() {
        for zone in [true, false] {
            let (reader, all) = setup();
            let mut rows = vec![(0, hit(1, 1, 1, Some(30)))];
            if zone {
                rows.push((SECOND, hit(2, 1, 1, Some(10))));
                rows.push((SECOND, Body::Zone(Default::default())));
            }
            let edge = if zone { SECOND } else { 15 * SECOND };
            rows.push((edge, hit(3, 1, 1, Some(70))));
            append(&reader, rows);
            let mut q = single_encounter(&reader, &all, 0);
            q.through_playhead = true;
            q.range = Some(TimeRange {
                start_ns: 0,
                end_ns: i128::from(edge) + 1,
            });
            let page = reader.query(q).unwrap();
            assert_eq!(
                page.stats.unwrap().total.damage,
                Some(if zone { 40 } else { 30 })
            );
        }
    }

    #[test]
    fn recording_eof_replaces_the_running_clock_at_every_level() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (
                    -4,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (-3, player(1)),
                (-2, player(2)),
                (-1, snapshot()),
                (0, hit(1, 1, 1, Some(126_000))),
                (12 * SECOND, hit(2, 1, 2, Some(54_000))),
            ],
        );
        let mut old = single_encounter(&reader, &all, 0);
        old.limit = Some(1);
        let running = reader.query(old.clone()).unwrap();
        assert_eq!(running.stats.unwrap().total.dps, Some(15_000.0));
        let mut next = all.clone();
        next.cursor = reader.query(all.clone()).unwrap().next_cursor;
        finish_recording(&reader, 18 * SECOND);
        assert!(matches!(reader.query(old), Err(ReadError::Stale)));
        assert!(matches!(reader.query(next), Err(ReadError::Stale)));
        assert_eq!(
            reader.query(all.clone()).unwrap().stats.unwrap().total.dps,
            None
        );
        let mut q = single_encounter(&reader, &all, 0);
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(
            page.source.observed_through_ns.as_deref(),
            Some("18000000000")
        );
        assert_eq!(page.encounters[0].idle_end_ns, None);
        let stats = page.stats.unwrap();
        assert_eq!(stats.total.dps, Some(10_000.0));
        assert_eq!(stats.players[1].metrics.dps, Some(3_000.0));
        assert_eq!(stats.skills[1].metrics.dps, Some(3_000.0));
        assert_eq!(stats.ranking.unwrap()[1].metrics.dps, Some(3_000.0));
        q.range = Some(TimeRange {
            start_ns: 9 * SECOND,
            end_ns: i128::from(18 * SECOND),
        });
        assert_eq!(
            reader.query(q.clone()).unwrap().stats.unwrap().total.dps,
            Some(6_000.0)
        );
        q.range.as_mut().unwrap().end_ns += 1;
        assert!(matches!(reader.query(q), Err(ReadError::Invalid)));
    }

    #[test]
    fn recording_eof_includes_all_terminal_ties_but_ranges_remain_half_open() {
        for incremental in [false, true] {
            let (reader, all) = setup();
            let events = vec![
                (i64::MAX - SECOND, hit(1, 1, 1, Some(5))),
                (i64::MAX, hit(2, 1, 1, Some(7))),
                (i64::MAX, hit(3, 1, 1, Some(11))),
                (i64::MAX, cast(1, 10)),
            ];
            if incremental {
                for event in events {
                    append(&reader, vec![event]);
                    reader.query(all.clone()).unwrap();
                }
            } else {
                append(&reader, events);
            }
            finish_recording(&reader, i64::MAX);
            let mut q = single_encounter(&reader, &all, 0);
            q.limit = Some(1);
            q.newest_first = true;
            let page = reader.query(q.clone()).unwrap();
            assert_eq!(page.total, 4);
            let stats = page.stats.unwrap();
            assert_eq!(stats.total.dps, Some(23.0));
            assert_eq!(stats.unattributed.dps, Some(23.0));
            let mut cursor = page.next_cursor;
            for _ in 0..3 {
                q.cursor = Some(cursor.unwrap());
                let page = reader.query(q.clone()).unwrap();
                assert_eq!(page.encounters.len(), 1);
                assert_eq!(
                    serde_json::to_value(&page.encounters[0]).unwrap()["end"],
                    json!({"reason":"recordingEof", "tsNs":"9223372036854775807"})
                );
                assert!(page.stats.is_none());
                cursor = page.next_cursor;
            }
            q.cursor = None;
            q.range = Some(TimeRange {
                start_ns: i64::MAX - SECOND,
                end_ns: i64::MAX.into(),
            });
            let filtered = reader.query(q).unwrap();
            assert_eq!(filtered.total, 1);
            assert_eq!(filtered.stats.unwrap().total.dps, Some(5.0));
        }
    }

    #[test]
    fn recording_eof_follows_idle_and_zone_and_can_be_zero() {
        for eof in [15 * SECOND, 30 * SECOND] {
            let (reader, q) = setup();
            append(&reader, vec![(0, hit(1, 1, 1, Some(150)))]);
            finish_recording(&reader, eof);
            assert_eq!(
                encounters(&reader, &q)[0]["end"],
                json!({"reason":"idle","tsNs":"15000000000"})
            );
            let page = reader.query(single_encounter(&reader, &q, 0)).unwrap();
            assert_eq!(page.stats.unwrap().total.dps, Some(10.0));
        }
        let (reader, mut q) = setup();
        q.limit = Some(10);
        append(
            &reader,
            vec![
                (-SECOND, hit(1, 1, 1, Some(10))),
                (0, Body::Zone(Default::default())),
                (0, hit(2, 1, 1, Some(20))),
                (0, hit(3, 1, 1, Some(30))),
            ],
        );
        finish_recording(&reader, 0);
        let spans = encounters(&reader, &q);
        assert_eq!(spans[0]["end"]["reason"], "zone");
        assert_eq!(spans[1]["end"], json!({"reason":"recordingEof","tsNs":"0"}));
        let page = reader.query(single_encounter(&reader, &q, 1)).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.stats.unwrap().total.dps, None);
    }

    #[test]
    fn recording_eof_needs_a_current_uninterrupted_source_and_monotonic_time() {
        for case in [
            "missing", "stopped", "exit", "reset", "error", "loss", "rewind", "movement",
            "switched",
        ] {
            let (reader, all) = setup();
            append(
                &reader,
                vec![(0, hit(1, 1, 1, Some(10))), (2 * SECOND, cast(1, 10))],
            );
            if case == "movement" {
                append(&reader, vec![(4 * SECOND, movement(None))]);
            }
            let ReadTarget::Session(key) = all.target else {
                unreachable!()
            };
            let mut meter = reader.meter.lock().unwrap();
            meter.observe(PROCESS - 1, &end(1, Some(3 * SECOND)));
            meter.observe(PROCESS, &end(2, Some(3 * SECOND)));
            assert!(!meter.session(key).unwrap().ended);
            match case {
                "missing" => meter.observe(PROCESS, &end(1, None)),
                "stopped" => meter.stop(key),
                "exit" => meter.process_ended(PROCESS),
                "reset" => meter.observe(
                    PROCESS,
                    &v1::Event {
                        body: Some(event::Body::CoreReset(v1::CoreReset { count: 1 })),
                    },
                ),
                "error" => meter.pong(
                    PROCESS,
                    &v1::Status {
                        state: v1::CaptureState::Error as i32,
                        ..Default::default()
                    },
                ),
                "loss" => meter.lost(key),
                "rewind" => meter.observe(PROCESS, &end(1, Some(SECOND))),
                "switched" => meter.observe(
                    PROCESS,
                    &v1::Event {
                        body: Some(event::Body::SourceStarted(v1::SourceStarted {
                            live_capture: None,
                            source_generation: 2,
                        })),
                    },
                ),
                "movement" => (),
                _ => unreachable!(),
            }
            meter.observe(PROCESS, &end(1, Some(3 * SECOND)));
            if case == "switched" {
                // The old generation is readable only after the new one
                // independently confirms the same account and region.
                meter.observe(
                    PROCESS,
                    &v1::Event {
                        body: Some(event::Body::Facts(v1::FactBatch {
                            facts: vec![v1::Fact {
                                source_generation: 2,
                                region: v1::Region::Tw as i32,
                                source_zone: None,
                                personal_zone: None,
                                account_id: Some("excluded".into()),
                                ts_ns: 3 * SECOND,
                                body: Some(cast(1, 10)),
                            }],
                        })),
                    },
                );
            }
            drop(meter);
            let page = reader.query(single_encounter(&reader, &all, 0)).unwrap();
            assert_eq!(page.encounters[0].end, None, "{case}");
            let expected = if case == "movement" {
                "4000000000"
            } else {
                "2000000000"
            };
            assert_eq!(
                page.source.observed_through_ns.as_deref(),
                Some(expected),
                "{case}"
            );
            assert_eq!(page.stats.unwrap().total.dps, None, "{case}");
        }
    }

    #[test]
    fn recording_eof_is_revoked_by_known_loss_on_the_final_status_sample() {
        let (reader, all) = setup();
        append(&reader, vec![(0, hit(1, 1, 1, Some(10)))]);
        finish_recording(&reader, SECOND);
        let previous = single_encounter(&reader, &all, 0);
        assert_eq!(
            reader
                .query(previous.clone())
                .unwrap()
                .stats
                .unwrap()
                .total
                .dps,
            Some(10.0)
        );
        reader.meter.lock().unwrap().pong(
            PROCESS,
            &v1::Status {
                facts_dropped: 1,
                ..Default::default()
            },
        );
        assert!(matches!(reader.query(previous), Err(ReadError::Stale)));
        let page = reader.query(single_encounter(&reader, &all, 0)).unwrap();
        assert_eq!(page.encounters[0].end, None);
        assert_eq!(page.stats.unwrap().total.dps, None);
        assert_eq!(page.source.observed_through_ns.as_deref(), Some("0"));
    }

    #[test]
    fn encounter_dps_uses_team_clock_at_every_level_and_excludes_the_next_hit() {
        let (reader, mut all) = setup();
        let Body::Hit(mut skill) = hit(2, 1, 1, Some(54_000)) else {
            unreachable!()
        };
        skill.source_id = Some(51);
        append(
            &reader,
            vec![
                (
                    -4,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (-3, player(1)),
                (-2, player(2)),
                (-1, snapshot()),
                (0, hit(1, 1, 2, Some(50_000))),
                (6 * SECOND, Body::Hit(skill)),
                (8 * SECOND, hit(3, 1, 1, Some(66_000))),
                (12 * SECOND, hit(4, 1, 2, Some(100_000))),
                (23 * SECOND, cast(1, 10)),
                (27 * SECOND, hit(5, 1, 2, Some(80))),
                (70 * SECOND, cast(2, 20)),
            ],
        );
        let selected = single_encounter(&reader, &all, 0);
        let page = reader.query(selected).unwrap();
        assert_eq!(page.total, 5);
        let stats = page.stats.as_ref().unwrap();
        assert_eq!(stats.total.dps, Some(10_000.0));
        assert_eq!(stats.players[1].metrics.dps, Some(120_000.0 / 27.0));
        assert_eq!(
            stats.ranking.as_ref().unwrap()[1].metrics.dps,
            Some(120_000.0 / 27.0)
        );
        assert_eq!(
            stats
                .skills
                .iter()
                .find(|s| s.skill_id == 51)
                .unwrap()
                .metrics
                .dps,
            Some(2_000.0)
        );
        let wire = serde_json::to_value(page).unwrap();
        assert_eq!(wire["encounters"][0]["lastTsNs"], "12000000000");
        assert_eq!(wire["encounters"][0]["idleEndNs"], "27000000000");
        assert_eq!(wire["encounters"].as_array().unwrap().len(), 1);
        assert_eq!(
            reader.query(all.clone()).unwrap().stats.unwrap().total.dps,
            None
        );
        for end_ns in [8 * SECOND, 27 * SECOND, 40 * SECOND] {
            all.range = Some(TimeRange {
                start_ns: 0,
                end_ns: end_ns.into(),
            });
            assert_eq!(
                reader.query(all.clone()).unwrap().stats.unwrap().total.dps,
                None
            );
        }
    }

    #[test]
    fn encounter_dps_needs_observed_idle_time_without_an_early_boundary() {
        for (t, zone, expected) in [
            (15 * SECOND - 1, false, None),
            (15 * SECOND, false, Some(10.0)),
            (60 * SECOND, false, Some(10.0)),
            (15 * SECOND - 1, true, Some(150e9 / 14_999_999_999.0)),
            (15 * SECOND, true, Some(10.0)),
        ] {
            let (reader, q) = setup();
            append(
                &reader,
                vec![
                    (0, hit(1, 1, 1, Some(150))),
                    (
                        t,
                        if zone {
                            Body::Zone(Default::default())
                        } else {
                            cast(1, 10)
                        },
                    ),
                ],
            );
            if zone {
                append(&reader, vec![(100 * SECOND, cast(2, 20))]);
            }
            let check = |expected| {
                let query = single_encounter(&reader, &q, 0);
                let stats = reader.query(query).unwrap().stats.unwrap();
                assert_eq!(stats.total.dps, expected, "zone={zone}, t={t}");
                assert_eq!(stats.unattributed.dps, expected);
            };
            check(expected.or(Some(150e9 / 14_999_999_999.0)));
            let ReadTarget::Session(key) = q.target else {
                unreachable!()
            };
            reader.meter.lock().unwrap().stop(key);
            check(expected);
        }
    }

    #[test]
    fn encounter_dps_reconciles_late_corrections_and_rejects_stale_selectors() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (0, hit(1, 1, 1, Some(150))),
                (12 * SECOND, hit(2, 1, 1, Some(120))),
            ],
        );
        let initial = single_encounter(&reader, &all, 0);
        assert_eq!(
            reader
                .query(initial.clone())
                .unwrap()
                .stats
                .unwrap()
                .total
                .dps,
            Some(22.5)
        );
        // The revision proves source progress, preserving the original hit position.
        append(&reader, vec![(30 * SECOND, hit(2, 2, 1, Some(390)))]);
        assert!(matches!(reader.query(initial), Err(ReadError::Stale)));
        let current = || {
            reader
                .query(single_encounter(&reader, &all, 0))
                .unwrap()
                .stats
                .unwrap()
                .total
                .dps
        };
        assert_eq!(current(), Some(20.0));
        append(&reader, vec![(31 * SECOND, hit(2, 3, 1, None))]);
        assert_eq!(current(), Some(10.0));
        let ReadTarget::Session(key) = all.target else {
            unreachable!()
        };
        reader.meter.lock().unwrap().lost(key);
        assert_eq!(current(), None);
    }

    #[test]
    fn encounter_dps_uses_stable_order_and_scopes_cursors() {
        let (reader, mut all) = setup();
        append(
            &reader,
            vec![
                (T, hit(1, 1, 1, Some(900))),
                (T, Body::Zone(Default::default())),
                (T, hit(2, 1, 1, Some(100))),
                (T, hit(3, 1, 1, Some(50))),
                (T + 15 * SECOND, cast(2, 10)),
            ],
        );
        let mut selected = single_encounter(&reader, &all, 1);
        selected.limit = Some(1);
        let cold = CombatReader::new(reader.meter.clone());
        let page = cold.query(selected.clone()).unwrap();
        assert_eq!(page.stats.unwrap().total.dps, Some(10.0));
        assert_eq!(page.total, 2);
        selected.cursor = page.next_cursor;
        assert_eq!(
            cold.query(selected.clone()).unwrap().rows[0].body,
            Some(hit(3, 1, 1, Some(50)))
        );
        let mut other = single_encounter(&reader, &all, 0);
        other.cursor = selected.cursor;
        assert!(matches!(cold.query(other), Err(ReadError::Stale)));
        all.cursor = selected.cursor;
        assert!(matches!(cold.query(all), Err(ReadError::Stale)));
        selected.cursor = None;
        selected.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        assert_eq!(
            cold.query(selected).unwrap().stats.unwrap().total.damage,
            Some(150)
        );
    }

    #[test]
    fn encounter_dps_checks_signed_clock_boundaries() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (i64::MIN, hit(1, 1, 1, Some(150))),
                (i64::MAX - 15 * SECOND, hit(2, 1, 1, Some(300))),
                (i64::MAX, hit(3, 1, 1, Some(450))),
            ],
        );
        for (i, expected) in [Some(10.0), Some(20.0), None].into_iter().enumerate() {
            let page = reader.query(single_encounter(&reader, &q, i)).unwrap();
            assert_eq!(page.stats.unwrap().total.dps, expected);
        }
    }

    #[test]
    fn encounter_selector_cannot_be_reused_on_a_matching_source_version() {
        let (reader, q) = setup();
        append(&reader, vec![(T, hit(1, 1, 1, Some(150)))]);
        let mut stale = single_encounter(&reader, &q, 0);
        let mut meter = reader.meter.lock().unwrap();
        meter.observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::SourceStarted(v1::SourceStarted {
                    live_capture: None,
                    source_generation: 2,
                })),
            },
        );
        meter.observe(
            PROCESS,
            &v1::Event {
                body: Some(event::Body::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        source_generation: 2,
                        ts_ns: T,
                        body: Some(hit(1, 1, 1, Some(250))),
                        ..Default::default()
                    }],
                })),
            },
        );
        drop(meter);
        stale.target = reader.current().unwrap().unwrap().target;
        assert!(matches!(reader.query(stale), Err(ReadError::Stale)));
    }

    #[test]
    fn encounter_dps_counts_roster_progress_without_returning_private_rows() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (T, hit(1, 1, 1, Some(150))),
                (T + SECOND, cast(1, 10)),
                (T + 15 * SECOND, snapshot()),
            ],
        );
        let mut selected = single_encounter(&reader, &q, 0);
        selected.limit = Some(1);
        selected.newest_first = true;
        let page = reader.query(selected.clone()).unwrap();
        assert_eq!(page.stats.unwrap().total.dps, Some(10.0));
        assert_eq!(page.total, 2);
        assert_eq!(page.rows[0].ts_ns, T + SECOND);
        assert_eq!(
            page.encounters[0].idle_end_ns,
            Some((T + 15 * SECOND).to_string())
        );
        let selector = selected.encounter.as_mut().unwrap();
        selector.first_ingest_order = page.rows[0].ingest_order;
        assert!(matches!(reader.query(selected), Err(ReadError::Invalid)));
    }

    fn movement(generation: Option<u64>) -> Body {
        Body::CharacterPosition(v1::CharacterPosition {
            instance_id: 1,
            zone_generation: generation,
            ..Default::default()
        })
    }

    #[test]
    fn movement_expires_only_the_pending_idle_version() {
        let (reader, mut q) = setup();
        append(&reader, vec![(0, hit(1, 1, 1, Some(150))), (1, cast(1, 1))]);
        let version = || reader.current().unwrap().unwrap().version;
        let original_version = version();
        let first = reader.query(q.clone()).unwrap();
        let mut next = q.clone();
        next.cursor = first.next_cursor;
        let selected = single_encounter(&reader, &q, 0);
        assert_eq!(
            reader
                .query(selected.clone())
                .unwrap()
                .stats
                .unwrap()
                .total
                .dps,
            Some(150_000_000_000.0)
        );
        append(&reader, vec![(15 * SECOND - 1, movement(None))]);
        assert_eq!(version(), original_version);
        assert_eq!(reader.query(next.clone()).unwrap().total, 2);
        append(&reader, vec![(15 * SECOND, movement(None))]);
        assert!(matches!(reader.query(next), Err(ReadError::Stale)));
        assert!(matches!(reader.query(selected), Err(ReadError::Stale)));
        let settled = version();
        assert_eq!(settled, original_version + 1);
        let result = reader.query(single_encounter(&reader, &q, 0)).unwrap();
        assert_eq!(result.stats.unwrap().total.dps, Some(10.0));
        assert_eq!(result.last_ts_ns.as_deref(), Some("1"));
        q.cursor = reader.query(q.clone()).unwrap().next_cursor;
        for t in [0, 20, 30, 90] {
            append(&reader, vec![(t * SECOND, movement(None))]);
        }
        assert_eq!(version(), settled);
        assert_eq!(reader.query(q).unwrap().total, 2);
        let meter = reader.meter.lock().unwrap();
        assert_eq!(
            meter
                .session(meter.current().unwrap())
                .unwrap()
                .facts()
                .count(),
            2
        );
    }

    #[test]
    fn movement_progress_requires_the_active_source_region_and_zone() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (
                    -1,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (0, hit(1, 1, 1, Some(150))),
            ],
        );
        let before = reader.query(q.clone()).unwrap().source.version;
        for (process, source_generation, region, zone) in [
            (PROCESS - 1, 1, Region::Tw, 7),
            (PROCESS, 2, Region::Tw, 7),
            (PROCESS, 1, Region::Jp, 7),
            (PROCESS, 1, Region::Tw, 8),
        ] {
            reader.meter.lock().unwrap().observe(
                process,
                &v1::Event {
                    body: Some(event::Body::Facts(v1::FactBatch {
                        facts: vec![v1::Fact {
                            source_generation,
                            ts_ns: 90 * SECOND,
                            region: region as i32,
                            body: Some(movement(Some(zone))),
                            ..Default::default()
                        }],
                    })),
                },
            );
        }
        let cold = CombatReader::new(reader.meter.clone());
        let dps = |r: &CombatReader| {
            r.query(single_encounter(r, &q, 0))
                .unwrap()
                .stats
                .unwrap()
                .total
                .dps
        };
        assert_eq!(reader.current().unwrap().unwrap().version, before);
        assert_eq!(dps(&cold), None);
        append(&reader, vec![(30 * SECOND, movement(Some(7)))]);
        assert_eq!(dps(&reader), Some(10.0));
        assert_eq!(dps(&cold), Some(10.0));
    }

    #[test]
    fn movement_progress_reconciles_before_first_query_and_after_retraction() {
        for warm in [false, true] {
            let (reader, q) = setup();
            append(
                &reader,
                vec![
                    (0, hit(1, 1, 1, Some(150))),
                    (12 * SECOND, hit(2, 1, 1, Some(390))),
                ],
            );
            if warm {
                reader.query(q.clone()).unwrap();
            }
            append(&reader, vec![(20 * SECOND, movement(None))]);
            let dps = || {
                reader
                    .query(single_encounter(&reader, &q, 0))
                    .unwrap()
                    .stats
                    .unwrap()
                    .total
                    .dps
            };
            assert_eq!(dps(), Some(27.0));
            append(&reader, vec![(12 * SECOND, hit(2, 2, 1, None))]);
            assert_eq!(dps(), Some(10.0));
            append(&reader, vec![(12 * SECOND, hit(2, 3, 1, Some(390)))]);
            assert_eq!(dps(), Some(27.0));
            append(&reader, vec![(27 * SECOND, movement(None))]);
            assert_eq!(dps(), Some(20.0));
        }
    }

    #[test]
    fn playback_bound_does_not_depend_on_visible_encounter() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![
                (0, Body::Entity(Default::default())),
                (10 * SECOND, hit(1, 1, 1, Some(150))),
                (20 * SECOND, movement(None)),
            ],
        );
        q.range = Some(TimeRange {
            start_ns: 0,
            end_ns: 1,
        });
        let page = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        assert!(page["latestEncounter"].is_null());
        assert_eq!(page["hasEncounters"], true);
        assert_eq!(page["observedThroughNs"], "20000000000");
        append(&reader, vec![(10 * SECOND, hit(1, 2, 1, None))]);
        let page = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert_eq!(page["hasEncounters"], false);
    }

    #[test]
    fn movement_clock_does_not_cross_a_late_zone_boundary() {
        let (reader, q) = setup();
        let zone = |n| {
            Body::Zone(v1::Zone {
                zone_generation: n,
                ..Default::default()
            })
        };
        append(
            &reader,
            vec![(0, zone(1)), (50 * SECOND, movement(Some(1)))],
        );
        append(
            &reader,
            vec![(SECOND, zone(2)), (2 * SECOND, hit(1, 1, 1, Some(150)))],
        );
        let selected = single_encounter(&reader, &q, 0);
        assert_eq!(
            reader.query(selected).unwrap().stats.unwrap().total.dps,
            None
        );
    }

    #[test]
    fn encounter_dps_ends_at_the_first_of_idle_or_zone() {
        for (t, reason, end, dps) in [
            (18, "zone", "18000000000", 10_000.0),
            (27, "idle", "27000000000", 180_000.0 / 27.0),
            (50, "idle", "27000000000", 180_000.0 / 27.0),
        ] {
            let (reader, q) = setup();
            append(
                &reader,
                vec![
                    (0, hit(1, 1, 1, Some(60_000))),
                    (12 * SECOND, hit(2, 1, 2, Some(120_000))),
                    (t * SECOND, Body::Zone(Default::default())),
                    (t * SECOND, hit(3, 1, 2, Some(600_000))),
                ],
            );
            let page = reader.query(single_encounter(&reader, &q, 0)).unwrap();
            assert_eq!(page.stats.as_ref().unwrap().total.dps, Some(dps));
            let wire = serde_json::to_value(&page).unwrap();
            let endpoint = &wire["encounters"][0]["end"];
            assert_eq!(endpoint["tsNs"], end);
            assert_eq!(endpoint["reason"], reason);
            assert_eq!(wire["encounters"][0]["lastTsNs"], "12000000000");
        }
    }

    #[test]
    fn boss_end_respects_ties_paging_and_retractions() {
        use crate::meter::encounters::boss_fixture;
        for t in [0, 6 * SECOND] {
            let (reader, q) = setup();
            append(
                &reader,
                vec![
                    (0, hit(1, 1, 1, Some(100))),
                    (t, hit(2, 1, 1, Some(20))),
                    (t, boss_fixture()),
                    (t, hit(3, 1, 1, Some(30))),
                ],
            );
            finish_recording(&reader, t);
            let boundary = reader
                .query(Query {
                    limit: Some(4),
                    ..q.clone()
                })
                .unwrap()
                .rows[2]
                .ingest_order;
            let mut old = single_encounter(&reader, &q, 0);
            old.limit = Some(1);
            for first in [true, false] {
                let page = reader.query(old.clone()).unwrap();
                assert_eq!(page.next_cursor.is_some(), first);
                if first {
                    let total = page.stats.unwrap().total;
                    assert_eq!(total.damage, Some(120));
                    assert_eq!(total.dps, (t != 0).then_some(20.));
                }
                assert_eq!(page.total, 2);
                assert_eq!(
                    serde_json::to_value(&page.encounters[0]).unwrap()["end"],
                    json!({"reason":"boss","tsNs":t.to_string(),"ingestOrder":boundary.to_string()})
                );
                old.cursor = page.next_cursor;
            }
            let next = reader.query(single_encounter(&reader, &q, 1)).unwrap();
            assert_eq!(next.stats.unwrap().total.damage, Some(30));
            assert_eq!(
                next.encounters[0].end,
                Some(EncounterEnd::RecordingEof { ts_ns: t })
            );
            let mut reverse = Query {
                newest_first: true,
                ..q
            };
            reverse.cursor = reader.query(reverse.clone()).unwrap().next_cursor;
            assert!(reader.query(reverse).unwrap().encounters.is_empty());
        }
        let (reader, mut q) = setup();
        q.limit = Some(10);
        append(
            &reader,
            vec![
                (0, hit(1, 1, 1, Some(120))),
                (6 * SECOND, boss_fixture()),
                (6 * SECOND, hit(2, 1, 1, Some(30))),
            ],
        );
        let old = reader.query(single_encounter(&reader, &q, 0)).unwrap();
        assert_eq!(old.stats.unwrap().total.dps, Some(20.));
        append(&reader, vec![(7 * SECOND, hit(1, 2, 1, None))]);
        let after = reader.query(q).unwrap();
        assert_eq!(after.encounters.len(), 1);
        assert_eq!(after.encounters[0].first_ts_ns, 6 * SECOND);
    }

    #[test]
    fn zone_end_preserves_hits_at_the_same_timestamp_in_source_order() {
        for (t, expected) in [(0, None), (5 * SECOND, Some(30.0))] {
            let (reader, q) = setup();
            append(
                &reader,
                vec![
                    (0, hit(1, 1, 1, Some(60))),
                    (t, hit(2, 1, 2, Some(90))),
                    (t, cast(2, 10)),
                    (t, Body::Zone(Default::default())),
                    (t, hit(3, 1, 2, Some(600))),
                ],
            );
            let selected = single_encounter(&reader, &q, 0);
            let page = reader.query(selected).unwrap();
            assert_eq!(page.total, 3);
            let wire = serde_json::to_value(&page).unwrap();
            let all = reader
                .query(Query {
                    limit: Some(5),
                    ..q
                })
                .unwrap();
            assert_eq!(
                wire["encounters"][0]["end"]["ingestOrder"],
                all.rows[3].ingest_order.to_string()
            );
            let stats = page.stats.unwrap();
            assert_eq!(stats.total.damage, Some(150));
            assert_eq!(stats.total.dps, expected);
        }
    }

    #[test]
    fn encounter_selection_counts_the_whole_half_open_window_at_all_levels() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (
                    -4,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (-3, player(1)),
                (-2, player(2)),
                (-1, snapshot()),
                (0, hit(1, 1, 2, Some(100_000))),
                (7 * SECOND, hit(2, 1, 1, Some(20_000))),
                (9 * SECOND, hit(3, 1, 1, Some(40_000))),
                (15 * SECOND, hit(4, 1, 2, Some(20_000))),
                (18 * SECOND, Body::Zone(Default::default())),
                (18 * SECOND, hit(5, 1, 2, Some(500_000))),
            ],
        );
        let mut q = single_encounter(&reader, &all, 0);
        q.limit = Some(1);
        q.range = Some(TimeRange {
            start_ns: 5 * SECOND,
            end_ns: i128::from(15 * SECOND),
        });
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.range, q.range);
        let stats = page.stats.unwrap();
        assert_eq!(stats.total.damage, Some(60_000));
        assert_eq!(stats.total.dps, Some(6_000.0));
        assert_eq!(stats.players[0].metrics.dps, Some(6_000.0));
        assert_eq!(stats.ranking.unwrap()[0].metrics.dps, Some(6_000.0));
        assert_eq!(stats.skills[0].metrics.dps, Some(6_000.0));
        q.cursor = page.next_cursor;
        assert_eq!(reader.query(q.clone()).unwrap().rows[0].ts_ns, 9 * SECOND);
        q.range = None;
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.cursor = None;
        assert_eq!(
            reader.query(q.clone()).unwrap().stats.unwrap().total.dps,
            Some(10_000.0)
        );
        for (start, end) in [(-1, 15 * SECOND), (0, 18 * SECOND + 1), (SECOND, SECOND)] {
            q.range = Some(TimeRange {
                start_ns: start,
                end_ns: end.into(),
            });
            assert!(matches!(reader.query(q.clone()), Err(ReadError::Invalid)));
        }
    }

    #[test]
    fn encounter_selection_excludes_earlier_ties_and_respects_the_idle_tail() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (T, hit(1, 1, 2, Some(1_000))),
                (T, Body::Zone(Default::default())),
                (T, hit(2, 1, 1, Some(100))),
                (T + 15 * SECOND, hit(3, 1, 2, Some(2_000))),
            ],
        );
        let mut q = single_encounter(&reader, &all, 1);
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T + 10 * SECOND),
        });
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.stats.unwrap().total.dps, Some(10.0));
        q.range = Some(TimeRange {
            start_ns: T + SECOND,
            end_ns: i128::from(T + 15 * SECOND),
        });
        let empty = reader.query(q.clone()).unwrap();
        assert_eq!(empty.total, 0);
        assert_eq!(empty.stats.unwrap().total.dps, None);
        q.range.as_mut().unwrap().end_ns += 1;
        assert!(matches!(reader.query(q), Err(ReadError::Invalid)));
    }

    #[test]
    fn active_encounter_progress_refreshes_dps_without_changing_the_version() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (
                    -3,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (-2, player(1)),
                (-1, snapshot()),
                (0, hit(1, 1, 1, Some(120_000))),
                (12 * SECOND, hit(2, 1, 1, Some(60_000))),
            ],
        );
        let mut q = single_encounter(&reader, &all, 0);
        q.limit = Some(1);
        let first = reader.query(q.clone()).unwrap();
        let version = first.source.version;
        assert_eq!(first.stats.unwrap().total.dps, Some(15_000.0));
        let mut next = q.clone();
        next.cursor = first.next_cursor;
        append(&reader, vec![(18 * SECOND, movement(Some(7)))]);
        assert_eq!(reader.current().unwrap().unwrap().version, version);
        let refreshed = reader.query(q.clone()).unwrap();
        assert_eq!(refreshed.source.version, version);
        let page = serde_json::to_value(&refreshed).unwrap();
        assert_eq!(page["observedThroughNs"], "18000000000");
        assert_eq!(page["analysis"]["endNs"], "18000000000");
        assert_eq!(page["encounters"][0]["end"], json!(null));
        let stats = refreshed.stats.unwrap();
        assert_eq!(stats.total.dps, Some(10_000.0));
        assert_eq!(stats.players[0].metrics.dps, Some(10_000.0));
        assert_eq!(stats.skills[0].metrics.dps, Some(10_000.0));
        assert_eq!(stats.ranking.unwrap()[0].metrics.dps, Some(10_000.0));
        let second = serde_json::to_value(reader.query(next.clone()).unwrap()).unwrap();
        assert_eq!(second["observedThroughNs"], "12000000000");
        assert_eq!(second["analysis"]["endNs"], "12000000000");
        let mut cursor = serde_json::to_value(next.cursor).unwrap();
        cursor["observedThroughNs"] = json!("17000000000");
        next.cursor = Some(serde_json::from_value(cursor).unwrap());
        assert!(matches!(reader.query(next), Err(ReadError::Invalid)));
        q.range = Some(TimeRange {
            start_ns: 10 * SECOND,
            end_ns: i128::from(18 * SECOND),
        });
        assert_eq!(
            reader.query(q.clone()).unwrap().stats.unwrap().total.dps,
            Some(7_500.0)
        );
        q.range.as_mut().unwrap().end_ns += 1;
        assert!(matches!(reader.query(q), Err(ReadError::Invalid)));
    }

    #[test]
    fn active_encounter_includes_casts_until_observed_progress_but_stop_is_not_a_settlement() {
        let (reader, all) = setup();
        append(
            &reader,
            vec![(0, hit(1, 1, 1, Some(150))), (10 * SECOND, cast(1, 10))],
        );
        let mut q = single_encounter(&reader, &all, 0);
        q.limit = Some(1);
        q.newest_first = true;
        let page = reader.query(q).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.encounters.len(), 1);
        assert_eq!(page.rows[0].ts_ns, 10 * SECOND);
        assert_eq!(page.stats.unwrap().total.dps, Some(15.0));
        append(&reader, vec![(12 * SECOND, movement(None))]);
        let ReadTarget::Session(key) = all.target else {
            unreachable!()
        };
        reader.meter.lock().unwrap().stop(key);
        let stopped = reader.query(single_encounter(&reader, &all, 0)).unwrap();
        assert_eq!(stopped.stats.unwrap().total.dps, None);
    }

    #[test]
    fn movement_clock_keeps_matching_progress_across_a_late_zone() {
        let zone = |generation| {
            Body::Zone(v1::Zone {
                zone_generation: generation,
                ..Default::default()
            })
        };
        for warm in [false, true] {
            for late in [false, true] {
                let (reader, q) = setup();
                if !late {
                    append(&reader, vec![(0, zone(7))]);
                }
                append(&reader, vec![(SECOND, hit(1, 1, 1, Some(150)))]);
                if warm {
                    reader.query(q.clone()).unwrap();
                }
                append(&reader, vec![(16 * SECOND, movement(Some(7)))]);
                if warm {
                    reader.query(q.clone()).unwrap();
                }
                if late {
                    append(&reader, vec![(0, zone(7))]);
                }
                // A still older boundary must not replace the latest zone.
                append(&reader, vec![(-SECOND, zone(6))]);
                let selected = single_encounter(&reader, &q, 0);
                let page = reader.query(selected).unwrap();
                assert_eq!(
                    page.stats.unwrap().total.dps,
                    Some(10.0),
                    "warm={warm}, late={late}"
                );
                assert_eq!(
                    page.encounters[0].idle_end_ns.as_deref(),
                    Some("16000000000")
                );
                assert_eq!(
                    page.source.observed_through_ns.as_deref(),
                    Some("16000000000")
                );
                assert_eq!(page.total, 1);
            }
        }
    }

    #[test]
    fn movement_clock_requires_matching_evidence_at_a_known_boundary() {
        for generation in [None, Some(0), Some(6)] {
            for late in [false, true] {
                let (reader, q) = setup();
                let zone = (
                    0,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                );
                if !late {
                    append(&reader, vec![zone.clone()]);
                }
                append(
                    &reader,
                    vec![
                        (SECOND, hit(1, 1, 1, Some(150))),
                        (16 * SECOND, movement(generation)),
                    ],
                );
                if late {
                    append(&reader, vec![zone]);
                }
                let page = reader.query(single_encounter(&reader, &q, 0)).unwrap();
                assert_eq!(
                    page.source.observed_through_ns.as_deref(),
                    Some("1000000000")
                );
                assert_eq!(page.stats.unwrap().total.dps, None);
            }
        }
    }

    fn zone_fact(zone_generation: u64) -> Body {
        Body::Zone(v1::Zone {
            zone_generation,
            ..Default::default()
        })
    }

    #[test]
    fn movement_reconciles_pending_generation_with_prior_zone_or_later_unknown() {
        for warm in [false, true] {
            for late in [false, true] {
                for previous_zone in [false, true] {
                    let (reader, q) = setup();
                    if previous_zone {
                        append(&reader, vec![(-SECOND, zone_fact(6))]);
                    }
                    if !late {
                        append(&reader, vec![(0, zone_fact(7))]);
                    }
                    append(&reader, vec![(SECOND, hit(1, 1, 1, Some(150)))]);
                    let version = reader.current().unwrap().unwrap().version;
                    if warm {
                        reader.query(q.clone()).unwrap();
                    }
                    append(&reader, vec![(16 * SECOND, movement(Some(7)))]);
                    let first = reader.current().unwrap().unwrap();
                    if previous_zone && late {
                        assert_eq!(first.observed_through_ns.as_deref(), Some("1000000000"));
                        assert_eq!(first.version, version);
                    } else {
                        assert_eq!(first.observed_through_ns.as_deref(), Some("16000000000"));
                    }
                    if !previous_zone {
                        append(&reader, vec![(17 * SECOND, movement(None))]);
                    }
                    if warm {
                        reader.query(q.clone()).unwrap();
                    }
                    if late {
                        append(&reader, vec![(0, zone_fact(7))]);
                    }
                    let page = reader.query(single_encounter(&reader, &q, 0)).unwrap();
                    assert_eq!(
                        page.stats.unwrap().total.dps,
                        Some(10.0),
                        "warm={warm}, late={late}, previous_zone={previous_zone}"
                    );
                    assert_eq!(
                        page.source.observed_through_ns.as_deref(),
                        Some("16000000000")
                    );
                    assert_eq!(
                        page.encounters[0].idle_end_ns.as_deref(),
                        Some("16000000000")
                    );
                }
            }
        }
    }

    #[test]
    fn pending_movement_is_bounded_and_recovers_after_overflow() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![(0, zone_fact(1)), (SECOND, hit(1, 1, 1, Some(150)))],
        );
        reader.query(q.clone()).unwrap();
        for generation in 2..=10 {
            append(&reader, vec![(20 * SECOND, movement(Some(generation)))]);
        }
        assert_eq!(
            reader
                .current()
                .unwrap()
                .unwrap()
                .observed_through_ns
                .as_deref(),
            Some("1000000000")
        );
        // The ninth candidate evicts generation 2. Never borrow another clock.
        append(&reader, vec![(0, zone_fact(2))]);
        let selected = || reader.query(single_encounter(&reader, &q, 0)).unwrap();
        assert_eq!(selected().stats.unwrap().total.dps, None);
        append(&reader, vec![(0, zone_fact(10))]);
        assert_eq!(selected().stats.unwrap().total.dps, Some(10.0));
        // An intervening boundary prunes timestamps older than itself.
        append(
            &reader,
            vec![
                (25 * SECOND, zone_fact(11)),
                (26 * SECOND, hit(2, 1, 1, Some(150))),
            ],
        );
        append(&reader, vec![(25 * SECOND, zone_fact(3))]);
        let next = || reader.query(single_encounter(&reader, &q, 1)).unwrap();
        assert_eq!(next().stats.unwrap().total.dps, None);
        append(
            &reader,
            vec![
                (41 * SECOND, movement(Some(12))),
                (27 * SECOND, movement(Some(12))),
            ],
        );
        append(&reader, vec![(25 * SECOND, zone_fact(12))]);
        assert_eq!(next().stats.unwrap().total.dps, Some(10.0));
    }

    #[test]
    fn pending_movement_survives_unrelated_and_older_boundaries() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (-SECOND, zone_fact(5)),
                (SECOND, hit(1, 1, 1, Some(150))),
                (16 * SECOND, movement(Some(7))),
                (40 * SECOND, movement(Some(8))),
                (0, zone_fact(6)),
                (-2 * SECOND, zone_fact(8)),
            ],
        );
        let selected = || reader.query(single_encounter(&reader, &q, 0)).unwrap();
        assert_eq!(selected().stats.unwrap().total.dps, None);
        append(&reader, vec![(0, zone_fact(7))]);
        let page = selected();
        assert_eq!(
            page.source.observed_through_ns.as_deref(),
            Some("16000000000")
        );
        assert_eq!(page.stats.unwrap().total.dps, Some(10.0));
    }

    #[test]
    fn field_recording_toggle_does_not_change_live_stats_or_cursors() {
        let dir = tempfile::tempdir().unwrap();
        let settings =
            crate::meter::field_recording::FieldRecording::load(Some(dir.path().to_owned()));
        let (reader, all) = setup();
        append(
            &reader,
            vec![
                (0, hit(1, 1, 1, Some(100))),
                (0, hit(2, 1, 1, Some(50))),
                (15 * SECOND, cast(1, 10)),
            ],
        );
        let mut q = single_encounter(&reader, &all, 0);
        q.limit = Some(1);
        let before = reader.query(q.clone()).unwrap();
        let baseline = serde_json::to_value(&before).unwrap();
        assert_eq!(baseline["stats"]["damage"], "150");
        assert_eq!(baseline["stats"]["dps"], 10.0);
        for enabled in [true, false] {
            settings.set(enabled).unwrap();
            assert_eq!(
                serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap(),
                baseline
            );
            let mut next = q.clone();
            next.cursor = before.next_cursor;
            assert_eq!(
                reader.query(next).unwrap().rows[0].body,
                Some(hit(2, 1, 1, Some(50)))
            );
        }
    }

    fn roster(change: v1::party_roster::Change) -> Body {
        Body::PartyRoster(v1::PartyRoster {
            zone_generation: 7,
            local_character_id: "excluded-1".into(),
            change: Some(change),
        })
    }

    fn snapshot() -> Body {
        roster(v1::party_roster::Change::Snapshot(v1::PartySnapshot {
            character_ids: vec!["excluded-1".into(), "excluded-2".into()],
        }))
    }

    #[test]
    fn owner_and_revision_count_once_for_the_team() {
        let (reader, q) = setup();
        let pet = |owner| {
            Body::Entity(v1::Entity {
                instance_id: 3,
                kind: EntityKind::Companion as i32,
                action: EntityAction::Upsert as i32,
                owner_instance_id: owner,
                ..Default::default()
            })
        };
        append(
            &reader,
            vec![
                (
                    T - 5,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (T - 4, player(1)),
                (T - 3, snapshot()),
                (T - 2, pet(None)),
                (T, hit(1, 1, 3, Some(1))),
                (T + 1, player(2)),
                (T + 1, pet(Some(2))),
                (T + 2, hit(2, 1, 2, Some(100))),
                (T + 3, hit(1, 2, 3, Some(20))),
                (T + 4, hit(1, 2, 3, Some(20))),
            ],
        );
        let s = reader.query(q).unwrap().stats.unwrap();
        assert_eq!(s.total.damage, Some(120));
        assert_eq!(s.players[0].metrics.damage, Some(120));
        assert_eq!(s.companions[0].metrics.damage, Some(20));
        assert_eq!(s.companions[0].party.as_ref().unwrap().damage, Some(20));
        assert_eq!(s.ranking.unwrap()[0].metrics.damage, Some(120));
    }

    #[test]
    fn late_owner_revises_the_original_selection_once() {
        let (reader, mut q) = setup();
        let pet = |id, owner| {
            Body::Entity(v1::Entity {
                instance_id: id,
                kind: EntityKind::Pet as i32,
                action: EntityAction::Upsert as i32,
                owner_instance_id: owner,
                ..Default::default()
            })
        };
        append(
            &reader,
            vec![
                (
                    T - 5,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (T - 4, player(1)),
                (T - 3, snapshot()),
                (T - 2, pet(3, None)),
                (T - 1, pet(4, None)),
                (T, hit(1, 1, 3, Some(10))),
                (T, hit(1, 1, 3, Some(10))),
                (T + 1, hit(2, 1, 4, Some(5))),
                (T + 1, pet(3, None)),
            ],
        );
        q.limit = Some(50);
        let original = reader.query(q.clone()).unwrap().stats.unwrap();
        assert!(original.players.is_empty());
        assert_eq!(original.unattributed.hits, 2);
        assert_eq!(original.companions.len(), 2);
        append(
            &reader,
            vec![
                (
                    T + 2,
                    roster(v1::party_roster::Change::Removed("excluded-2".into())),
                ),
                (T + 3, player(2)),
                (T + 3, pet(3, Some(2))),
                (T + 4, hit(1, 2, 3, Some(20))),
                (T + 5, hit(3, 1, 2, Some(100))),
            ],
        );
        let battle = reader.query(single_encounter(&reader, &q, 0)).unwrap();
        let stats = battle.stats.unwrap();
        assert_eq!(stats.total.damage, Some(125));
        assert_eq!(stats.players[0].metrics.damage, Some(120));
        assert_eq!(stats.unattributed.damage, Some(5));
        assert_eq!(stats.ranking.unwrap()[0].metrics.damage, Some(20));
        let points = serde_json::to_value(battle.analysis.unwrap()).unwrap();
        assert_eq!(points["points"][0]["playerInstanceId"], "2");
        assert_eq!(points["points"][0]["partyMember"], true);
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        let window = reader.query(q.clone()).unwrap().stats.unwrap();
        assert_eq!(window.players[0].metrics.damage, Some(20));
        assert_eq!(window.skills[0].instance_id, 2);
        assert_eq!(window.companions.len(), 1);
        assert_eq!(window.companions[0].instance_id, 3);
        append(
            &reader,
            vec![
                (T + 6, Body::Zone(Default::default())),
                (T + 7, player(2)),
                (T + 8, pet(4, Some(2))),
            ],
        );
        q.range = None;
        assert_eq!(
            reader.query(q).unwrap().stats.unwrap().unattributed.damage,
            Some(5)
        );
    }

    #[test]
    fn party_membership_uses_original_time_and_current_instance() {
        use v1::party_roster::Change;
        let (reader, mut q) = setup();
        let mut replacement = player(3);
        if let Body::Entity(e) = &mut replacement {
            e.character_id = Some("excluded-2".into());
        }
        append(
            &reader,
            vec![
                (
                    T - 4,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (T - 3, player(1)),
                (T - 2, player(2)),
                (T - 1, snapshot()),
                (T, hit(1, 1, 2, Some(40))),
                (T, roster(Change::Removed("excluded-2".into()))),
                (T, hit(2, 1, 2, Some(60))),
                (T, roster(Change::Added("excluded-2".into()))),
                (
                    T,
                    Body::Entity(v1::Entity {
                        action: EntityAction::Remove as i32,
                        instance_id: 2,
                        ..Default::default()
                    }),
                ),
                (T, replacement),
                (T, hit(3, 1, 3, Some(10))),
                (T + 1, roster(Change::Invalidated(v1::PartyInvalidated {}))),
                (T + 1, roster(Change::Added("excluded-2".into()))),
                (T + 1, hit(4, 1, 3, Some(80))),
                (T + 2, hit(1, 2, 2, Some(20))),
            ],
        );
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 2,
        });
        let page = reader.query(q.clone()).unwrap();
        let wire = serde_json::to_value(&page).unwrap();
        assert!(!wire.to_string().contains("excluded"));
        assert_eq!(page.total, 6);
        assert_eq!(wire["stats"]["players"][0]["damage"], "90");
        assert_eq!(wire["stats"]["ranking"][0]["instanceId"], "2");
        assert_eq!(wire["stats"]["ranking"][0]["damage"], "20");
        assert_eq!(wire["stats"]["ranking"][1]["instanceId"], "3");
        assert_eq!(wire["stats"]["ranking"][1]["damage"], "10");
        let mut full = q.clone();
        full.range = None;
        let battle = reader.query(single_encounter(&reader, &full, 0)).unwrap();
        let analysis = serde_json::to_value(battle).unwrap();
        let points = &analysis["analysis"]["points"];
        assert_eq!(points[0]["partyMember"], true);
        assert_eq!(points[1]["partyMember"], false);
        assert_eq!(points[2]["partyMember"], true);
        assert!(points[3]["partyMember"].is_null());
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T) + 2,
        });
        assert!(reader.query(q).unwrap().stats.unwrap().ranking.is_none());
    }

    #[test]
    fn party_requires_matching_zone_region_and_local_character() {
        for invalid in ["zone", "region", "local", "ambiguous", "switch", "valid"] {
            let (reader, q) = setup();
            let mut roster = snapshot();
            if let Body::PartyRoster(r) = &mut roster {
                if invalid == "zone" {
                    r.zone_generation = 5;
                }
                if invalid == "local" {
                    r.local_character_id = "excluded-2".into();
                }
            }
            append(
                &reader,
                vec![
                    (
                        T - 3,
                        Body::Zone(v1::Zone {
                            zone_generation: 7,
                            ..Default::default()
                        }),
                    ),
                    (T - 2, player(1)),
                    (T - 2, player(2)),
                ],
            );
            if invalid == "region" {
                reader.meter.lock().unwrap().observe(
                    PROCESS,
                    &v1::Event {
                        body: Some(v1::event::Body::Facts(v1::FactBatch {
                            facts: vec![v1::Fact {
                                region: v1::Region::Jp as i32,
                                source_generation: 1,
                                ts_ns: T - 1,
                                body: Some(roster),
                                ..Default::default()
                            }],
                        })),
                    },
                );
            } else {
                append(&reader, vec![(T - 1, roster)]);
            }
            if invalid == "ambiguous" {
                let mut extra = player(3);
                if let Body::Entity(e) = &mut extra {
                    e.character_id = Some("excluded-2".into());
                }
                append(&reader, vec![(T, extra)]);
            }
            if invalid == "switch" {
                append(
                    &reader,
                    vec![
                        (
                            T,
                            Body::Zone(v1::Zone {
                                zone_generation: 8,
                                ..Default::default()
                            }),
                        ),
                        (T, player(1)),
                        (T, player(2)),
                    ],
                );
            }
            append(&reader, vec![(T, hit(1, 1, 2, Some(40)))]);
            let stats = reader.query(q).unwrap().stats.unwrap();
            assert_eq!(stats.ranking.is_some(), invalid == "valid", "{invalid}");
        }
    }

    #[test]
    fn revision_before_original() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![
                (T + 3, hit(1, 3, 2, Some(20))),
                (T, hit(1, 1, 1, Some(40))),
                (T + 3, hit(1, 3, 2, Some(30))),
                (T + 2, hit(1, 2, 2, Some(50))),
            ],
        );
        let all = reader.query(q.clone()).unwrap();
        assert_eq!(all.total, 1);
        assert_eq!(all.rows[0].ts_ns, T);
        assert_eq!(all.rows[0].body, Some(hit(1, 3, 2, Some(20))));
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T) + 4,
        });
        assert_eq!(reader.query(q).unwrap().total, 0);
    }

    #[test]
    fn damage_requires_a_player_and_skill_casts_use_evidence_at_cast_time() {
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (T, cast(2, 20)),
                (T, hit(1, 1, 2, Some(40))),
                (T, player(2)),
                (T, player(1)),
                (T, cast(2, 20)),
                (T, hit(2, 1, 2, Some(60))),
                (T, hit(3, 1, 1, Some(60))),
                (
                    T,
                    Body::Entity(v1::Entity {
                        instance_id: 2,
                        kind: EntityKind::Monster as i32,
                        action: EntityAction::Upsert as i32,
                        ..Default::default()
                    }),
                ),
                (T, hit(4, 1, 2, Some(80))),
            ],
        );
        let page = reader.query(q).unwrap();
        let stats = page.stats.unwrap();
        assert_eq!(page.skills[0].casts, 2);
        assert_eq!(stats.players[0].instance_id, 1);
        assert_eq!(stats.players[1].instance_id, 2);
        assert_eq!(stats.players[1].metrics.damage, Some(60));
        assert_eq!(stats.skills[1].metrics.casts, 1);
        assert_eq!(stats.unattributed.damage, Some(120));
        assert!(stats.ranking.is_none());
    }

    #[test]
    fn observed_rates_replace_candidates_and_require_complete_groups() {
        let (reader, mut q) = setup();
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 2,
        });
        q.limit = Some(8);
        let observed = |id, revision, actor, evidence| {
            let Body::Hit(mut h) = hit(id, revision, actor, Some(40)) else {
                unreachable!()
            };
            h.flags.clear();
            h.observed_flags = evidence;
            if revision == 1 {
                h.source_kind = 0;
                h.source_id = None;
            }
            Body::Hit(h)
        };
        let all = Some(v1::ObservedHitFlags {
            critical: true,
            strong: true,
            rapid: true,
            killed: true,
            break_occurred: true,
        });
        let none = Some(v1::ObservedHitFlags::default());
        append(
            &reader,
            vec![
                (
                    T - 3,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (T - 2, player(1)),
                (T - 2, player(2)),
                (T - 1, snapshot()),
                (T, observed(1, 1, 1, all)),
                (T, observed(2, 1, 1, none)),
                (T + 1, observed(3, 1, 2, None)),
            ],
        );
        append(
            &reader,
            vec![
                (T + 2, observed(1, 2, 1, all)),
                (T + 3, observed(2, 2, 1, none)),
            ],
        );
        let result = reader.query(q).unwrap();
        let wire = serde_json::to_value(&result).unwrap();
        let stats = result.stats.unwrap();
        assert_eq!((stats.total.hits, stats.total.damage), (3, Some(120)));
        assert_eq!(
            (stats.total.critical, stats.total.strong, stats.total.rapid),
            (None, None, None)
        );
        for group in [
            &stats.players[0].metrics,
            &stats.skills[0].metrics,
            &stats.ranking.unwrap()[0].metrics,
        ] {
            assert_eq!((group.hits, group.damage), (2, Some(80)));
            assert_eq!(
                (group.critical, group.strong, group.rapid),
                (Some(0.5), Some(0.5), Some(0.5))
            );
            assert_eq!((group.combo, group.follow_up), (None, None));
        }
        let rows = &wire["rows"];
        assert_eq!(rows[0]["flags"], json!([]));
        assert_eq!(
            rows[0]["observedFlags"],
            json!({
                "critical":true,"strong":true,"rapid":true,"killed":true,"breakOccurred":true
            })
        );
        assert_eq!(rows[1]["observedFlags"]["critical"], false);
        assert!(rows[2]["observedFlags"].is_null());
    }

    #[test]
    fn positive_only_critical_rate_needs_full_evidence_in_each_group() {
        let (reader, mut q) = setup();
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        q.limit = Some(8);
        let flagged = |id, revision, flag: Option<HitFlag>| {
            let Body::Hit(mut h) = hit(id, revision, 1, Some(40)) else {
                unreachable!()
            };
            h.flags = flag.into_iter().map(|f| f as i32).collect();
            Body::Hit(h)
        };
        append(
            &reader,
            vec![
                (
                    T - 3,
                    Body::Zone(v1::Zone {
                        zone_generation: 7,
                        ..Default::default()
                    }),
                ),
                (T - 2, player(1)),
                (T - 2, player(2)),
                (T - 1, snapshot()),
                (T, flagged(1, 1, Some(HitFlag::Critical))),
                (T, flagged(2, 1, Some(HitFlag::Critical))),
                (T, hit(3, 1, 1, None)),
            ],
        );
        let check = |expected| {
            let stats = reader.query(q.clone()).unwrap().stats.unwrap();
            assert_eq!(stats.total.hits, 2);
            assert_eq!(stats.total.critical, expected);
            assert_eq!(stats.players[0].metrics.critical, expected);
            assert_eq!(stats.skills[0].metrics.critical, expected);
            assert_eq!(stats.ranking.unwrap()[0].metrics.critical, expected);
        };
        check(Some(1.0));
        append(&reader, vec![(T + 1, flagged(2, 2, Some(HitFlag::Kill)))]);
        check(None);
        let wire = serde_json::to_value(reader.query(q.clone()).unwrap()).unwrap();
        assert_eq!(wire["rows"][0]["flags"], json!([HitFlag::Critical as i32]));
        assert_eq!(wire["rows"][1]["flags"], json!([HitFlag::Kill as i32]));
        append(&reader, vec![(T + 2, flagged(1, 2, None))]);
        check(None);
        append(
            &reader,
            vec![(T + 3, flagged(2, 3, Some(HitFlag::Critical)))],
        );
        check(None);
        append(
            &reader,
            vec![(T + 4, flagged(1, 3, Some(HitFlag::Critical)))],
        );
        check(Some(1.0));

        // An unknown hit by a different player affects only its own groups
        // and the overall rate.
        append(&reader, vec![(T, hit(4, 1, 2, Some(60)))]);
        let stats = reader.query(q).unwrap().stats.unwrap();
        assert_eq!(stats.total.critical, None);
        let ranking = stats.ranking.unwrap();
        for (i, expected) in [Some(1.0), None].into_iter().enumerate() {
            assert_eq!(stats.players[i].metrics.critical, expected);
            assert_eq!(stats.skills[i].metrics.critical, expected);
            assert_eq!(ranking[i].metrics.critical, expected);
        }
    }

    fn enhancement(actor: u64, skill: u64, level: u32) -> Body {
        Body::SkillEnhancement(v1::SkillEnhancement {
            character_instance_id: actor,
            skill_id: skill,
            level,
        })
    }

    #[test]
    fn enhancement_uses_the_original_hit_time_and_every_selected_hit() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![
                (T - 2, player(1)),
                (T, hit(1, 1, 1, Some(40))),
                (T, enhancement(1, 10, 4)),
                (T + 1, hit(2, 1, 1, Some(30))),
                (T + 2, hit(1, 2, 1, Some(50))),
            ],
        );
        let level = |q: &Query| {
            let stats = reader.query(q.clone()).unwrap().stats.unwrap();
            serde_json::to_value(&stats.skills[0])
                .unwrap()
                .get("enhancementLevel")
                .cloned()
        };
        // The same-timestamp update arrived after the first hit, before its revision.
        assert_eq!(level(&q), None);
        append(&reader, vec![(T - 1, enhancement(1, 10, 0))]);
        assert_eq!(level(&q), None); // mixed
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        assert_eq!(level(&q), Some(json!(0)));
        q.range = Some(TimeRange {
            start_ns: T + 1,
            end_ns: i128::from(T) + 3,
        });
        assert_eq!(level(&q), Some(json!(4)));
        append(&reader, vec![(T + 2, hit(3, 1, 1, Some(10)))]);
        assert_eq!(level(&q), Some(json!(4)));
    }

    #[test]
    fn enhancement_requires_the_same_unique_local_attacker_and_skill() {
        let mut pet_hit = hit(1, 1, 2, Some(10));
        let Body::Hit(h) = &mut pet_hit else {
            unreachable!()
        };
        h.source_id = Some(10);
        let mut second = player(2);
        let Body::Entity(e) = &mut second else {
            unreachable!()
        };
        e.is_local = Some(true);
        let remove = |instance_id| {
            Body::Entity(v1::Entity {
                action: EntityAction::Remove as i32,
                instance_id,
                ..Default::default()
            })
        };
        for changes in [
            vec![Body::Zone(Default::default()), player(1)],
            vec![remove(1), player(1)],
            vec![second, remove(2)],
        ] {
            let (reader, q) = setup();
            append(&reader, vec![(T, player(1)), (T, enhancement(1, 10, 5))]);
            append(&reader, changes.into_iter().map(|body| (T, body)).collect());
            append(&reader, vec![(T, hit(1, 1, 1, Some(10)))]);
            assert_eq!(
                reader.query(q).unwrap().stats.unwrap().skills[0].enhancement_level,
                None
            );
        }
        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (T, player(1)),
                (T, player(2)),
                (T, enhancement(1, 11, 5)),
                (T, enhancement(2, 20, 6)),
                (T, hit(1, 1, 1, Some(10))),
                (T, hit(2, 1, 2, Some(20))),
            ],
        );
        let stats = reader.query(q).unwrap().stats.unwrap();
        assert_eq!(stats.skills.len(), 2);
        assert!(stats.skills.iter().all(|s| s.enhancement_level.is_none()));

        let (reader, q) = setup();
        append(
            &reader,
            vec![
                (T, player(1)),
                (T, enhancement(1, 10, 5)),
                (
                    T,
                    Body::Entity(v1::Entity {
                        instance_id: 2,
                        action: EntityAction::Upsert as i32,
                        kind: EntityKind::Companion as i32,
                        owner_instance_id: Some(1),
                        ..Default::default()
                    }),
                ),
                (T, pet_hit),
                (T, hit(2, 1, 1, Some(10))),
            ],
        );
        let stats = reader.query(q).unwrap().stats.unwrap();
        assert_eq!(stats.skills[0].metrics.hits, 2);
        assert_eq!(stats.skills[0].enhancement_level, None);
    }

    #[test]
    fn hit_replaces_full_contribution() {
        let (reader, mut q) = setup();
        append(
            &reader,
            vec![
                (T - 1, player(1)),
                (T - 1, player(2)),
                (T, cast(1, 10)),
                (T, hit(1, 1, 1, Some(40))),
                (T, hit(2, 1, 1, Some(60))),
                (T, hit(3, 1, 2, Some(80))),
                (
                    T,
                    Body::Entity(v1::Entity {
                        action: EntityAction::Remove as i32,
                        instance_id: 2,
                        ..Default::default()
                    }),
                ),
            ],
        );
        q.range = Some(TimeRange {
            start_ns: T,
            end_ns: i128::from(T) + 1,
        });
        let initial = reader.query(q.clone()).unwrap();
        let data = serde_json::to_value(&initial).unwrap();
        let stats = &data["stats"];
        assert_eq!(stats["players"][0]["damage"], "100");
        assert_eq!(stats["players"][0]["critical"], json!(null));
        assert_eq!(stats["skills"][0]["casts"], 1);
        assert_eq!(stats["skills"][0]["hits"], 2);
        assert_eq!(stats["skills"][0]["skillId"], "10");
        assert_eq!(stats["damage"], "180");
        assert_eq!(stats["dps"], json!(null));
        q.cursor = initial.next_cursor;
        let second = reader.query(q.clone()).unwrap();
        assert!(
            serde_json::to_value(&second)
                .unwrap()
                .get("stats")
                .is_none()
        );
        append(&reader, vec![(T + 1, hit(1, 2, 2, Some(20)))]);
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.cursor = None;
        let revised = reader.query(q.clone()).unwrap();
        assert_eq!(revised.total, 5);
        let mut next = q.clone();
        next.cursor = revised.next_cursor;
        let detail = reader.query(next).unwrap();
        assert_eq!(detail.rows[0].ts_ns, T);
        assert_eq!(detail.rows[0].body, Some(hit(1, 2, 2, Some(20))));
        let data = serde_json::to_value(&revised).unwrap();
        let stats = &data["stats"];
        assert_eq!(stats["players"][0]["instanceId"], "2");
        assert_eq!(stats["players"][0]["damage"], "100");
        assert_eq!(stats["players"][1]["damage"], "60");
        assert_eq!(stats["skills"][0]["skillId"], "20");
        assert_eq!(stats["skills"][0]["casts"], 0);
        assert_eq!(stats["skills"][0]["hits"], 2);
        assert_eq!(stats["critical"], json!(null));
        append(&reader, vec![(T + 2, hit(1, 3, 2, None))]);
        let data = serde_json::to_value(reader.query(q).unwrap()).unwrap();
        assert_eq!(data["stats"]["players"][0]["damage"], "80");
        assert_eq!(data["stats"]["damage"], "140");
        assert_eq!(data["stats"]["skills"][0]["hits"], 1);
    }
}
