//! One transaction in a private temporary file. No WAL, external catalogue
//! or retained connection is required to copy, read or delete an encounter.
use super::*;
use prost::Message;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    collections::{BTreeMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    io::ErrorKind,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

// The live meter admits 256 MiB of encoded facts. Allow SQLite page and
// index overhead on disk, but never accept more payload than the live budget.
const MAX_FILE: u64 = 512 * 1024 * 1024;
const MAX_PAYLOAD: usize = 256 * 1024 * 1024;
const SCHEMA: i32 = 1;
const RULES: i32 = 1;

pub(super) struct Archive {
    facts: Vec<(u64, i64)>,
    through: i64,
    pub(super) fingerprint: u64,
}

// Replay the same evidence rules as a query. Before the first archived
// event only active entities, local skill levels, the latest valid roster
// and its outstanding deltas matter. Keep late arrivals intact when a
// playback prefix can still distinguish their predecessors.
#[derive(Default)]
struct LeadIn {
    consumed: usize,
    latest_order: u64,
    evidence: crate::meter::stats::Context,
    zone: Option<(u64, i64)>,
    entities: BTreeMap<u64, (u64, i64)>,
    enhancement_owner: Option<(u64, i64)>,
    enhancements: BTreeMap<u64, (u64, i64)>,
    roster: Option<(u64, i64)>,
    initial_members: BTreeSet<String>,
    deltas: BTreeMap<String, (u64, i64)>,
}
impl LeadIn {
    // Returning to the snapshot cancels the delta. A duplicate notification
    // must not move the effective transition past another member's change:
    // every nonempty intermediate roster needs to include the local player.
    fn membership(&mut self, id: String, present: bool, row: (u64, i64)) {
        if self.initial_members.contains(&id) == present {
            self.deltas.remove(&id);
        } else {
            self.deltas.entry(id).or_insert(row);
        }
    }

    fn observe(&mut self, s: &Session, order: u64, clock: i64) {
        use v1::party_roster::Change;
        self.consumed += 1;
        self.latest_order = self.latest_order.max(order);
        let body = s.fact_at(order).body;
        self.evidence.update(&body, true);
        let row = (order, clock);
        match body {
            Some(Body::Zone(_)) => {
                self.entities.clear();
                self.zone = Some(row);
            }
            Some(Body::Entity(e)) => {
                if e.instance_id != 0
                    && matches!(
                        e.kind(),
                        v1::EntityKind::Player | v1::EntityKind::Pet | v1::EntityKind::Companion
                    )
                    && e.action() == v1::EntityAction::Upsert
                {
                    self.entities.insert(e.instance_id, row);
                } else {
                    self.entities.remove(&e.instance_id);
                }
            }
            Some(Body::SkillEnhancement(e))
                if self
                    .evidence
                    .enhancement(e.character_instance_id, e.skill_id)
                    == Some(e.level) =>
            {
                // A later refresh may move the only retained local upsert
                // past the level facts. Keep the original evidence as well.
                self.enhancement_owner
                    .get_or_insert(self.entities[&e.character_instance_id]);
                self.enhancements.insert(e.skill_id, row);
            }
            Some(Body::PartyRoster(r)) => match r.change {
                Some(Change::Snapshot(snapshot)) => {
                    self.roster = Some(row);
                    self.initial_members = snapshot.character_ids.into_iter().collect();
                    self.deltas.clear();
                }
                Some(Change::Added(id)) => self.membership(id, true, row),
                Some(Change::Removed(id)) => self.membership(id, false, row),
                _ => {}
            },
            _ => {}
        }
        if !self.evidence.has_enhancements() {
            self.enhancement_owner = None;
            self.enhancements.clear();
        }
        if !self.evidence.has_roster() {
            self.roster = None;
            self.initial_members.clear();
            self.deltas.clear();
        }
    }

    fn append(&self, facts: &mut Vec<(u64, i64)>) {
        facts.extend(self.zone);
        facts.extend(self.entities.values().copied());
        facts.extend(self.enhancement_owner);
        facts.extend(self.enhancements.values().copied());
        facts.extend(self.roster);
        facts.extend(self.deltas.values().copied());
    }
}

type Receipt = ((i64, u64), i64);

#[derive(Default)]
struct Lifecycles {
    actors: BTreeMap<u64, Vec<Receipt>>,
    out_of_order: BTreeSet<u64>,
    zones: Vec<Receipt>,
}

impl Lifecycles {
    // A later hit revision can replace the attacker. Keep the original
    // confirmation and any late cancellation for every playback prefix.
    fn append(
        &self,
        s: &Session,
        span: &Settlement,
        id: u64,
        last_hit: (i64, u64),
        facts: &mut Vec<(u64, i64)>,
    ) {
        let Some(rows) = self.actors.get(&id) else {
            return;
        };
        let split = rows.partition_point(|&(p, _)| span.contains(p));
        let future = &rows[split..];
        if future.is_empty() {
            return;
        }
        let ordered = !self.out_of_order.contains(&id);
        let mut prior = match span.end {
            EncounterEnd::Zone { ingest_order, .. } => ingest_order,
            _ => u64::MAX,
        };
        // Only a receipt that was once the last known state at settlement
        // can be a pending appearance. A late removal may now hide it.
        for &((time, loc), _) in rows[..split].iter().rev() {
            if Some((time, loc)) < span.context_start {
                break;
            }
            if loc >= prior {
                continue;
            }
            if let Some(Body::Entity(e)) = s.fact_at(loc).body
                && matches!(e.kind(), v1::EntityKind::Pet | v1::EntityKind::Companion)
                && e.action() == v1::EntityAction::Upsert
                && e.owner_instance_id.is_none()
            {
                // Reuse of an instance after its last hit does not extend
                // this encounter. Repeated unknown upserts are continuous.
                if ordered && (time, loc) > last_hit {
                    let at = rows.partition_point(|&(p, _)| p <= last_hit);
                    if at == 0 || rows[at-1..split].iter().any(|&((_, order),_)| {
                        !matches!(s.fact_at(order).body, Some(Body::Entity(state))
                            if state.kind() == e.kind() && state.action() == v1::EntityAction::Upsert
                                && state.owner_instance_id.is_none())
                    }) { break; }
                }
                self.confirmations(s, span, future, &e, prior, facts);
            }
            if ordered {
                break;
            }
            prior = loc;
        }
    }

    fn confirmations(
        &self,
        s: &Session,
        span: &Settlement,
        future: &[Receipt],
        before: &v1::Entity,
        mut barrier: u64,
        facts: &mut Vec<(u64, i64)>,
    ) {
        let id = before.instance_id;
        let zones = &self.zones[self.zones.partition_point(|&(p, _)| span.contains(p))..];
        let mut zone_count = 0;
        for (i, &((ts, order), _)) in future.iter().enumerate() {
            // Only receipts older than an intervening retirement could have
            // confirmed this appearance before the retirement arrived.
            while let Some(&((time, zone), _)) = zones.get(zone_count)
                && (time, zone) < (ts, order)
            {
                barrier = barrier.min(zone);
                zone_count += 1;
            }
            if order >= barrier {
                if !self.out_of_order.contains(&id) {
                    break;
                }
                continue;
            }
            let Some(Body::Entity(e)) = s.fact_at(order).body else {
                continue;
            };
            if e.kind() != before.kind() || e.action() != v1::EntityAction::Upsert {
                barrier = order;
                continue;
            }
            let Some(owner) = e.owner_instance_id else {
                continue;
            };
            barrier = order;
            if owner == 0 || owner == id {
                continue;
            }
            let Some(players) = self.actors.get(&owner) else {
                continue;
            };
            let from = players.partition_point(|&(p, _)| span.contains(p));
            let to = players.partition_point(|&(p, _)| p < (ts, order));
            for &((_, loc), clock) in future[..=i]
                .iter()
                .chain(&zones[..zone_count])
                .chain(&players[from..to])
            {
                facts.push((loc, clock));
            }
        }
    }
}

/// Partition once per snapshot, not once per encounter. Keep only locators.
/// A zone, entity, skill level or roster update can supply earlier context for
/// several encounters, so share the context index until publication.
pub(super) fn archives(
    s: &Session,
    spans: Vec<Settlement>,
) -> impl Iterator<Item = (Settlement, Archive)> {
    let mut groups = vec![(Vec::new(), BTreeMap::<u64, (i64, u64)>::new()); spans.len()];
    let mut evidence = Lifecycles::default();
    let mut context = Vec::new();
    if !spans.is_empty() {
        let owners: BTreeMap<_, _> = spans
            .iter()
            .enumerate()
            .flat_map(|(i, span)| span.hits.iter().map(move |id| (*id, i)))
            .collect();
        for (order, clock, f) in s.timed_facts() {
            // Even pre-fight context must be confirmed when received.
            if !s.history_allows(order, &f) {
                continue;
            }
            let point = (f.ts_ns, order);
            let owner = match f.body {
                Some(Body::Hit(h)) => {
                    let i = owners.get(&h.hit_id).copied();
                    if let (Some(i), Some(id)) = (i, h.attacker_instance_id) {
                        let last = groups[i].1.entry(id).or_insert(point);
                        *last = (*last).max(point);
                    }
                    i
                }
                body => {
                    let row = (point, clock);
                    match body {
                        Some(Body::Entity(e)) => {
                            let events = evidence.actors.entry(e.instance_id).or_default();
                            if events.last().is_some_and(|&(last, _)| last > point) {
                                evidence.out_of_order.insert(e.instance_id);
                            }
                            events.push(row);
                            context.push(row);
                        }
                        Some(Body::Zone(_)) => {
                            evidence.zones.push(row);
                            context.push(row);
                        }
                        Some(Body::PartyRoster(_) | Body::SkillEnhancement(_)) => context.push(row),
                        _ => {}
                    }
                    spans
                        .partition_point(|span| span.first <= point)
                        .checked_sub(1)
                        .filter(|&i| spans[i].contains(point))
                }
            };
            if let Some(i) = owner {
                groups[i].0.push((order, clock));
            }
        }
        context.sort_unstable();
        evidence.zones.sort_unstable();
        for id in &evidence.out_of_order {
            evidence.actors.get_mut(id).unwrap().sort_unstable();
        }
    }
    let mut lead = LeadIn::default();
    spans.into_iter().zip(groups).map(move |(span, group)| {
        let (mut facts, attackers) = group;
        let from = context.partition_point(|&(p, _)| Some(p) < span.context_start);
        let to = context.partition_point(|&(p, _)| p < span.first);
        for &((_, order), clock) in &context[lead.consumed..to] {
            lead.observe(s, order, clock);
        }
        if facts
            .first()
            .is_some_and(|&(order, _)| order > lead.latest_order)
        {
            lead.append(&mut facts);
        } else {
            facts.extend(
                context[from..to]
                    .iter()
                    .map(|&((_, order), clock)| (order, clock)),
            );
        }
        for (actor, last) in attackers {
            evidence.append(s, &span, actor, last, &mut facts);
        }
        facts.sort_unstable();
        facts.dedup();
        // Only movement can regress when a late zone revokes its clock.
        // Cap earlier receipts at the corrected clock in this archive.
        // Fact progress never regresses, so this cannot precede event time
        // or change delayed revisions within a zone.
        let mut clock = i64::MAX;
        for (_, observed) in facts.iter_mut().rev() {
            clock = clock.min(*observed);
            *observed = clock;
        }
        // Before truncation each locator identifies immutable bytes within
        // this source. Decode and encode only when a file actually changes.
        let mut digest = DefaultHasher::new();
        (
            s.complete(),
            s.protocol_version_state,
            span.first,
            span.stop(),
            matches!(span.end, EncounterEnd::RecordingEof { .. }),
            &facts,
        )
            .hash(&mut digest);
        let through = facts
            .last()
            .map_or(span.stop(), |&(_, clock)| span.stop().max(clock));
        (
            span,
            Archive {
                facts,
                through,
                fingerprint: digest.finish(),
            },
        )
    })
}

impl History {
    pub(super) fn path(&self, id: i64) -> PathBuf {
        self.directory.join(format!("{id}.sqlite"))
    }
    fn connection(&self, id: i64) -> Result<Option<Connection>, HistoryError> {
        if id <= 0 {
            return Ok(None);
        }
        let path = self.path(id);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.len() > MAX_FILE => return Err(HistoryError::Invalid),
            Ok(m) if m.is_file() => {}
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        Ok(Some(db))
    }

    pub(super) fn publish(
        &self,
        scope: &Scope,
        s: &Session,
        span: Settlement,
        archive: Archive,
        old: Option<&Published>,
    ) -> Result<Published, HistoryError> {
        fs::create_dir_all(&self.directory)?;
        let (id, saved_ns) = if let Some(old) = old {
            (old.id, old.saved_ns)
        } else {
            let id = getrandom::u64().map_err(|_| HistoryError::Unavailable)? as i64 & i64::MAX;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| HistoryError::Unavailable)?;
            (
                id.max(1),
                i64::try_from(now.as_nanos()).map_err(|_| HistoryError::Unavailable)?,
            )
        };
        let entry = Entry {
            id,
            saved_ns,
            first_ns: span.first.0,
            end_ns: span.stop(),
            through_ns: archive.through,
            damage: span.damage,
            complete: s.complete(),
            protocol_version_state: s.protocol_version_state,
            source: s.key,
            version: s.version,
            eof: matches!(span.end, EncounterEnd::RecordingEof { .. }),
        };
        let tmp = NamedTempFile::new_in(&self.directory)?.into_temp_path();
        let mut db = Connection::open(&tmp)?;
        db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")?;
        let tx = db.transaction()?;
        tx.execute_batch("CREATE TABLE encounter(
                id INTEGER PRIMARY KEY,region INTEGER NOT NULL,account TEXT NOT NULL,
                schema_version INTEGER NOT NULL,rules_version INTEGER NOT NULL,summary TEXT NOT NULL
            ) STRICT;
            CREATE TABLE facts(ingest_order INTEGER PRIMARY KEY,clock INTEGER NOT NULL,fact BLOB NOT NULL) STRICT;")?;
        let summary = serde_json::to_string(&entry).map_err(|_| HistoryError::Invalid)?;
        tx.execute(
            "INSERT INTO encounter VALUES(?,?,?,?,?,?)",
            params![
                id,
                scope.region as i32,
                scope.account_id,
                SCHEMA,
                RULES,
                summary
            ],
        )?;
        {
            let mut insert = tx.prepare("INSERT INTO facts VALUES(?,?,?)")?;
            for (order, time) in archive.facts {
                let fact = s.fact_at(order).encode_to_vec();
                insert.execute(params![
                    i64::try_from(order).map_err(|_| HistoryError::Invalid)?,
                    time,
                    fact
                ])?;
            }
        }
        tx.commit()?;
        db.close().map_err(|_| HistoryError::Database)?;
        if fs::metadata(&tmp)?.len() > MAX_FILE {
            return Err(HistoryError::Invalid);
        }
        if old.is_some() {
            if self.entry(scope, id)?.is_none() {
                return Err(HistoryError::Unavailable);
            }
            tmp.persist(self.path(id)).map_err(|_| HistoryError::Io)?;
        } else {
            tmp.persist_noclobber(self.path(id))
                .map_err(|_| HistoryError::Io)?;
        }
        Ok(Published {
            id,
            saved_ns,
            hits: span.hits,
            fingerprint: archive.fingerprint,
            eof: entry.eof,
        })
    }

    fn summary(db: &Connection, scope: &Scope, id: i64) -> Result<Option<Entry>, HistoryError> {
        let json: Option<String> = db
            .query_row(
                "SELECT summary FROM encounter
             WHERE id=? AND region=? AND account=? AND schema_version=? AND rules_version=?",
                params![id, scope.region as i32, scope.account_id, SCHEMA, RULES],
                |row| row.get(0),
            )
            .optional()?;
        let Some(json) = json else { return Ok(None) };
        Self::parse_summary(&json, id).map(Some)
    }

    fn parse_summary(json: &str, id: i64) -> Result<Entry, HistoryError> {
        let entry: Entry = serde_json::from_str(json).map_err(|_| HistoryError::Invalid)?;
        if entry.id != id || entry.first_ns > entry.end_ns || entry.end_ns > entry.through_ns {
            return Err(HistoryError::Invalid);
        }
        Ok(entry)
    }

    pub(crate) fn entry(&self, scope: &Scope, id: i64) -> Result<Option<Entry>, HistoryError> {
        let Some(db) = self.connection(id)? else {
            return Ok(None);
        };
        Self::summary(&db, scope, id)
    }

    pub(crate) fn header(&self, id: i64) -> Result<Option<(Scope, Entry)>, HistoryError> {
        let Some(db) = self.connection(id)? else {
            return Ok(None);
        };
        let row = db
            .query_row(
                "SELECT region, account, summary FROM encounter
             WHERE id=? AND schema_version=? AND rules_version=?",
                params![id, SCHEMA, RULES],
                |row| {
                    Ok((
                        row.get::<_, i32>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((region, account_id, json)) = row else {
            return Ok(None);
        };
        let Ok(region @ (v1::Region::Tw | v1::Region::Jp)) = v1::Region::try_from(region) else {
            return Err(HistoryError::Invalid);
        };
        if account_id.trim().is_empty() {
            return Err(HistoryError::Invalid);
        }
        let scope = Scope { region, account_id };
        Ok(Some((scope, Self::parse_summary(&json, id)?)))
    }

    pub fn list(&self, scope: &Scope) -> Result<Vec<Entry>, HistoryError> {
        let mut entries = self.scan(|id| self.entry(scope, id))?;
        entries.sort_by_key(|e| std::cmp::Reverse((e.saved_ns, e.id)));
        Ok(entries)
    }

    pub(super) fn scan<T>(
        &self,
        read: impl Fn(i64) -> Result<Option<T>, HistoryError>,
    ) -> Result<Vec<T>, HistoryError> {
        let mut entries = Vec::new();
        let files = match fs::read_dir(&self.directory) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(entries),
            Err(e) => return Err(e.into()),
        };
        for file in files {
            let path = file?.path();
            let Some(id) = path
                .file_stem()
                .and_then(|name| name.to_str())
                .and_then(|s| s.parse().ok())
            else {
                continue;
            };
            if path != self.path(id) {
                continue;
            }
            match read(id) {
                Ok(Some(entry)) => entries.push(entry),
                Ok(None) => {}
                Err(e) => log::warn!("Could not read encounter summary ({e:?})"),
            }
        }
        Ok(entries)
    }

    pub(super) fn remove(&self, scope: &Scope, id: i64) -> Result<bool, HistoryError> {
        if self.entry(scope, id)?.is_none() {
            return Ok(false);
        }
        fs::remove_file(self.path(id))?;
        Ok(true)
    }

    pub(crate) fn read(
        &self,
        scope: &Scope,
        id: i64,
        playback: Playback,
    ) -> Result<Option<Session>, HistoryError> {
        let Some(mut db) = self.connection(id)? else {
            return Ok(None);
        };
        let tx = db.transaction()?;
        let Some(meta) = Self::summary(&tx, scope, id)? else {
            return Ok(None);
        };
        let mut stmt =
            tx.prepare("SELECT ingest_order,clock,fact FROM facts ORDER BY ingest_order")?;
        let mut rows = stmt.query([])?;
        let mut facts = crate::meter::ReplayFacts::default();
        let mut remaining = MAX_PAYLOAD;
        let mut previous = None;
        let mut cut = false;
        while let Some(row) = rows.next()? {
            let order = u64::try_from(row.get::<_, i64>(0)?).map_err(|_| HistoryError::Invalid)?;
            let clock: i64 = row.get(1)?;
            if playback.through_order.is_some_and(|last| order > last)
                || playback.playhead_ns.is_some_and(|last| clock > last)
            {
                cut = true;
                break;
            }
            let encoded = row
                .get_ref(2)?
                .as_blob()
                .map_err(|_| HistoryError::Invalid)?;
            // Charge at least the length prefix and source clock per event.
            remaining = remaining
                .checked_sub(encoded.len() + 9)
                .ok_or(HistoryError::Invalid)?;
            let f = v1::Fact::decode(encoded).map_err(|_| HistoryError::Invalid)?;
            if f.account_id.as_ref() != Some(&scope.account_id)
                || f.region != scope.region as i32
                || f.source_generation != meta.source.source
                || matches!(
                    f.body,
                    Some(Body::Synthetic(_) | Body::CharacterPosition(_))
                )
                || clock < f.ts_ns
                || previous.is_some_and(|t| clock < t)
                || clock > meta.through_ns
            {
                return Err(HistoryError::Invalid);
            }
            previous = Some(clock);
            facts.push(order, encoded)?;
        }
        // The last persisted fact may precede idle/EOF. An order-only
        // prefix cannot assert clock evidence that has no fact of its own.
        let progress = if playback.through_order.is_some() {
            previous
        } else {
            Some(
                playback
                    .playhead_ns
                    .unwrap_or(meta.through_ns)
                    .min(meta.through_ns),
            )
        };
        let ended = playback.through_order.is_none() && !cut && progress == Some(meta.through_ns);
        Ok(Some(Session::replay(
            &meta,
            scope.region as i32,
            progress,
            ended,
            facts,
        )))
    }
}
