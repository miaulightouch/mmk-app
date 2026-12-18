//! Account-scoped snapshots of reconciled encounters. Only the ingest path
//! can establish an identity. Never infer one from a prior session or a name.
use crate::meter::{
    Session, SourceKey,
    field_recording::{FieldRecording, Preferences},
    query::{
        CombatReader, EncounterEnd, Playback, Query, ReadError, ReadTarget, Settlement,
        Settlements, settlements,
    },
};
use mmk_proto::v1::{self, fact::Body};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[cfg(debug_assertions)]
pub(crate) mod fixture;
pub(crate) mod guild;
mod share;
mod storage;
pub(crate) use share::Share;
mod worker;
pub(crate) use worker::{Notifier, Worker};

pub(crate) fn production_directory(
    mode: crate::sidecar::commands::LaunchMode,
    root: Option<PathBuf>,
) -> Option<PathBuf> {
    (mode == crate::sidecar::commands::LaunchMode::Live)
        .then(|| root.map(|path| path.join("history")))
        .flatten()
}

#[derive(Clone, PartialEq, Eq)]
pub struct Scope {
    region: v1::Region,
    account_id: String,
}

#[derive(Default, Clone)]
pub(crate) struct Identity {
    eligible: bool,
    configured_region: i32,
    confirmed: Option<Scope>,
    // Only an actual Zone can start a visit. A later local appearance
    // can raise the lower bound without authorizing that visit.
    visit_floor: u64,
    pub(crate) visit: Option<u64>,
    pub(crate) field_channel: bool,
    pub(crate) through: Option<i64>,
    confirmed_at: Option<i64>,
    player: Option<(u64, String)>,
    blocked: bool,
}

impl Identity {
    pub(crate) fn new(formal: bool, region: i32) -> Self {
        Self {
            eligible: formal,
            configured_region: region,
            ..Default::default()
        }
    }

    fn valid_stamps(fact: &v1::Fact) -> bool {
        fact.source_zone != Some(0)
            && fact.personal_zone != Some(0)
            && fact
                .personal_zone
                .zip(fact.source_zone)
                .is_none_or(|(a, b)| a == b)
    }

    // Only explicit departures can publish a final prefix. Ambiguous
    // evidence can revoke trust without requesting another save.
    pub(crate) fn ends_confirmed_visit(&self, fact: &v1::Fact) -> bool {
        let (Some(visit), Some(scope), Some((instance, character))) =
            (self.visit, &self.confirmed, &self.player)
        else {
            return false;
        };
        if !self.eligible
            || self.blocked
            || fact.region != scope.region as i32
            || !Self::valid_stamps(fact)
            || fact.personal_zone.is_some() && fact.source_zone.is_none()
        {
            return false;
        }
        match &fact.body {
            Some(Body::Zone(z)) => {
                fact.source_zone == Some(z.zone_generation)
                    && z.zone_generation > visit
                    && z.zone_id.unwrap_or(0) != 0
                    && fact.account_id.is_none()
            }
            Some(Body::Entity(e)) => {
                e.action() == v1::EntityAction::Remove
                    && e.is_local == Some(true)
                    && e.kind() == v1::EntityKind::Player
                    && e.instance_id == *instance
                    && e.character_id.as_ref() == Some(character)
                    && fact.source_zone.is_none_or(|z| z == visit)
                    && fact
                        .account_id
                        .as_ref()
                        .is_none_or(|id| id == &scope.account_id)
            }
            _ => false,
        }
    }

    pub(crate) fn observe(&mut self, fact: &v1::Fact) {
        if !self.eligible {
            return;
        }
        let region = fact.region();
        if !matches!(region, v1::Region::Tw | v1::Region::Jp)
            || (self.configured_region != 0 && fact.region != self.configured_region)
            || matches!(fact.body, Some(Body::Synthetic(_)))
        {
            self.eligible = false;
            return;
        }
        let local = match &fact.body {
            Some(Body::Entity(e)) if e.is_local == Some(true) => Some(e),
            _ => None,
        };
        let same_instance =
            local.is_some_and(|e| self.player.as_ref().is_some_and(|p| p.0 == e.instance_id));
        if !Self::valid_stamps(fact) {
            if self.visit.is_none() || self.visit == fact.source_zone || same_instance {
                self.blocked = true;
            }
            return;
        }
        let stamp = fact.personal_zone.or(fact.source_zone);
        if stamp.is_some_and(|zone| zone < self.visit_floor) {
            return;
        }
        if let Some(Body::Zone(z)) = &fact.body
            && fact.source_zone == Some(z.zone_generation)
            && z.zone_generation > self.visit.unwrap_or(0)
        {
            self.visit_floor = z.zone_generation;
            self.visit = fact.source_zone;
            self.field_channel = z.field_channel;
            self.through = None;
            self.confirmed_at = None;
            self.player = None;
            self.confirmed = None;
            self.blocked = fact.account_id.is_some() || z.zone_id.unwrap_or(0) == 0;
            return;
        }
        // A marker can be dropped independently of the player. Track
        // later evidence even while blocked, e.g. after a loss report.
        if let (Some(zone), Some(e)) = (stamp, local)
            && zone > self.visit_floor
            && (self.visit_floor > 0 || fact.personal_zone.is_some())
            && e.action() == v1::EntityAction::Upsert
            && e.kind() == v1::EntityKind::Player
            && e.instance_id != 0
            && e.character_id.as_ref().is_some_and(|id| {
                id.parse::<i64>()
                    .is_ok_and(|n| n > 0 && n.to_string() == *id)
            })
        {
            self.visit_floor = zone;
            self.blocked = true;
        }
        if self.blocked {
            return;
        }
        if self.visit.is_some() && matches!(fact.body, Some(Body::Zone(_))) {
            self.blocked = true;
            return;
        }
        let account = fact.account_id.as_ref().filter(|v| !v.trim().is_empty());
        // Only entirely untagged legacy streams can confirm without a Zone.
        if self.visit.is_none() && stamp.is_some() {
            self.blocked = true;
            return;
        }
        if self.visit.is_some() {
            if self.visit != fact.source_zone {
                // Retirements may be unscoped after connection loss. Foreign
                // traffic never authorizes or enters this visit's archive.
                if same_instance {
                    self.blocked = true;
                }
                return;
            }
            if let Some(e) = local {
                let Some(id) = e.character_id.as_ref().filter(|v| !v.is_empty()) else {
                    self.blocked = true;
                    return;
                };
                let player = (e.instance_id, id.clone());
                if e.instance_id == 0
                    || e.kind() != v1::EntityKind::Player
                    || e.action() != v1::EntityAction::Upsert
                    || self.player.as_ref().is_some_and(|p| *p != player)
                    || (self.player.is_none() && account.is_some())
                {
                    self.blocked = true;
                    return;
                }
                self.player = Some(player);
            }
            if self.confirmed.is_none() {
                if account.is_none() {
                    return;
                }
                if local.is_none() {
                    self.blocked = true;
                    return;
                }
            }
        }
        let Some(account) = account else {
            self.blocked = true;
            return;
        };
        if self
            .confirmed
            .as_ref()
            .is_some_and(|s| s.region != region || s.account_id != *account)
        {
            self.blocked = true;
        } else if self.confirmed.is_none() {
            self.confirmed_at = Some(fact.ts_ns);
            self.confirmed = Some(Scope {
                region,
                account_id: account.clone(),
            });
        }
        if self.visit.is_some()
            && !self.blocked
            && !matches!(&fact.body, Some(Body::CharacterPosition(p)) if p.zone_generation != self.visit)
        {
            self.through = self.through.max(Some(fact.ts_ns));
        }
    }
    pub(crate) fn matches(&self, f: &v1::Fact) -> bool {
        Self::valid_stamps(f)
            && self.confirmed_at.is_some_and(|at| f.ts_ns >= at)
            && self.confirmed.as_ref().is_some_and(|scope| {
                f.account_id.as_ref() == Some(&scope.account_id) && f.region == scope.region as i32
            })
    }
    pub(crate) fn is_confirmed(&self) -> bool {
        self.eligible && !self.blocked && self.confirmed.is_some()
    }
    pub(crate) fn scope(&self) -> Option<Scope> {
        if self.is_confirmed() {
            self.confirmed.clone()
        } else {
            None
        }
    }
}

#[derive(Debug)]
pub enum HistoryError {
    Io,
    Database,
    Invalid,
    Unavailable,
}
impl From<std::io::Error> for HistoryError {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}
impl From<rusqlite::Error> for HistoryError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Database
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub saved_ns: i64,
    pub first_ns: i64,
    pub end_ns: i64,
    pub through_ns: i64,
    pub damage: u128,
    pub complete: bool,
    #[serde(default)]
    pub protocol_version_state: crate::meter::ProtocolVersionState,
    pub version: u64,
    pub(crate) source: SourceKey,
    pub(crate) eof: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    id: String,
    saved_ns: String,
    first_ns: String,
    end_ns: String,
    through_ns: String,
    damage: String,
    dps: Option<f64>,
    complete: bool,
    protocol_version_state: crate::meter::ProtocolVersionState,
    version: String,
}

impl From<Entry> for Summary {
    fn from(entry: Entry) -> Self {
        Self {
            id: entry.id.to_string(),
            saved_ns: entry.saved_ns.to_string(),
            first_ns: entry.first_ns.to_string(),
            end_ns: entry.end_ns.to_string(),
            through_ns: entry.through_ns.to_string(),
            damage: entry.damage.to_string(),
            dps: crate::meter::stats::dps(
                entry.damage,
                Some(entry.end_ns.abs_diff(entry.first_ns)),
            ),
            complete: entry.complete,
            protocol_version_state: entry.protocol_version_state,
            version: entry.version.to_string(),
        }
    }
}

type Authorization = (SourceKey, Scope);

fn csv_line(number: usize, damage: Option<u128>, dps: Option<f64>) -> String {
    format!(
        "{number},{},{}",
        damage.map(|v| v.to_string()).unwrap_or_default(),
        dps.map(|v| v.to_string()).unwrap_or_default()
    )
}

impl History {
    pub(crate) fn entries(
        &self,
        reader: &CombatReader,
        auth: &Authorization,
    ) -> Result<Vec<Summary>, HistoryError> {
        let rows = self.list(&auth.1)?.into_iter().map(Summary::from).collect();
        if reader.scope().ok().as_ref() != Some(auth) {
            return Err(HistoryError::Unavailable);
        }
        Ok(rows)
    }

    pub(crate) fn delete_current(
        &self,
        reader: &CombatReader,
        auth: &Authorization,
        id: i64,
        version: u64,
    ) -> Result<bool, HistoryError> {
        self.delete_if(&auth.1, id, |entry| {
            entry.version == version && reader.scope().ok().as_ref() == Some(auth)
        })
    }

    pub(crate) fn export(
        &self,
        reader: &CombatReader,
        auth: &Authorization,
        id: i64,
        version: u64,
        choose: impl FnOnce() -> Result<Option<PathBuf>, HistoryError>,
    ) -> Result<bool, HistoryError> {
        use std::io::Write;
        let authorized = || reader.scope().ok().as_ref() == Some(auth);
        let Some(entry) = self.entry(&auth.1, id)? else {
            return Ok(false);
        };
        if entry.version != version || !authorized() {
            return Ok(false);
        }
        let Some(path) = choose()? else {
            return Ok(false);
        };
        if !authorized()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
        {
            return Ok(false);
        }
        let request = Query {
            target: ReadTarget::Saved(id),
            version: Some(entry.version),
            limit: Some(1),
            encounter: None,
            range: None,
            playback: Playback::default(),
            through_playhead: false,
            newest_first: false,
            cursor: None,
        };
        let stats = match reader.query(request) {
            Ok(page) => page.stats.ok_or(HistoryError::Invalid)?,
            Err(ReadError::NotFound | ReadError::Stale) => return Ok(false),
            Err(_) => return Err(HistoryError::Unavailable),
        };
        // Anonymous number zero is the party total, including unattributed damage.
        let mut csv = String::from("number,damage,dps\r\n");
        for (i, row) in std::iter::once(&stats.total)
            .chain(stats.players.iter().map(|p| &p.metrics))
            .enumerate()
        {
            csv.push_str(&csv_line(i, row.damage, row.dps));
            csv.push_str("\r\n");
        }
        if !authorized() {
            return Ok(false);
        }
        let mut output =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(HistoryError::Invalid)?)?;
        output.write_all(csv.as_bytes())?;
        output.as_file().sync_all()?;
        // Serialize only the final identity check and publication with deletes and revisions.
        let _guard = self.writer.lock().map_err(|_| HistoryError::Unavailable)?;
        if self.entry(&auth.1, id)?.as_ref() != Some(&entry) || !authorized() {
            return Ok(false);
        }
        output.persist(path).map_err(|_| HistoryError::Io)?;
        Ok(true)
    }
}

#[derive(Clone)]
pub struct History {
    directory: PathBuf,
    settings: Arc<FieldRecording>,
    writer: Arc<Mutex<Journal>>,
}

// This only tracks the currently observed source. Files stand alone after
// restart. Match by hit identity even when a late revision moves the first
// hit, merges adjacent encounters, or splits one into several.
#[derive(Default)]
struct Journal {
    source: Option<(SourceKey, Scope, Option<u64>)>,
    published: Vec<Published>,
    deleted: BTreeSet<u64>,
    frozen: BTreeSet<u64>,
}
struct Published {
    id: i64,
    saved_ns: i64,
    hits: BTreeSet<u64>,
    fingerprint: u64,
    eof: bool,
}

impl History {
    pub(crate) fn new(directory: PathBuf, settings: Arc<FieldRecording>) -> Self {
        Self {
            directory,
            settings,
            writer: Default::default(),
        }
    }

    pub fn save(&mut self, s: &Session) -> Result<Option<i64>, HistoryError> {
        self.reconcile(s, self.settings.snapshot(), settlements(s))
    }

    fn reconcile(
        &mut self,
        s: &Session,
        prefs: Preferences,
        spans: Settlements,
    ) -> Result<Option<i64>, HistoryError> {
        let Some(scope) = s.scope() else {
            return Ok(None);
        };
        let mut journal = self.writer.lock().map_err(|_| HistoryError::Unavailable)?;
        let source = Some((s.key, scope.clone(), s.identity_visit()));
        if journal.source != source {
            *journal = Journal {
                source,
                ..Default::default()
            };
        }
        // Loss makes boundaries uncertain. Do not interpret truncation as
        // evidence that a previously settled encounter has disappeared.
        if s.incomplete {
            // A final drop counter can revoke the tentative recording EOF.
            for p in journal.published.iter().filter(|p| p.eof) {
                self.remove(&scope, p.id)?;
            }
            journal.published.retain(|p| !p.eof);
            return Ok(None);
        }
        let owners: std::collections::BTreeMap<_, _> = journal
            .published
            .iter()
            .enumerate()
            .flat_map(|(i, p)| p.hits.iter().map(move |id| (*id, i)))
            .collect();
        let mut keep = BTreeSet::new();
        let mut result = None;
        for (span, archive) in storage::archives(s, spans.closed) {
            let previous: BTreeSet<_> = span
                .hits
                .iter()
                .filter_map(|hit| owners.get(hit).copied())
                .collect();
            // A denied change may merge two existing files, or be a new
            // revision of an already published hit. Preserve the originals
            // without ever backfilling the denied state on later notifications.
            // A merge across a deleted encounter must also freeze the
            // overlap. Never propagate a tombstone to a surviving file.
            if !prefs.allows_history(&span.encounter).unwrap_or(false)
                || !journal.deleted.is_disjoint(&span.hits)
                || !journal.frozen.is_disjoint(&span.hits)
            {
                let unchanged = previous.len() == 1
                    && journal.published[*previous.first().unwrap()].fingerprint
                        == archive.fingerprint;
                if !unchanged {
                    journal.frozen.extend(span.hits);
                }
                for i in previous {
                    keep.insert(journal.published[i].id);
                }
                continue;
            }
            let previous = previous
                .into_iter()
                .find(|&i| !keep.contains(&journal.published[i].id));
            let old = previous.map(|i| &journal.published[i]);

            if let Some(old) = old {
                if archive.fingerprint == old.fingerprint {
                    keep.insert(old.id);
                    continue;
                }
                if self.entry(&scope, old.id)?.is_none() {
                    journal.deleted.extend(span.hits);
                    continue;
                }
            }
            let published = self.publish(&scope, s, span, archive, old)?;
            keep.insert(published.id);
            result = Some(published.id);
            if let Some(i) = previous {
                journal.published[i] = published;
            } else {
                journal.published.push(published);
            }
        }
        // Retractions can leave no new span at all. A denied retraction
        // must never remove the existing file on this or a later pass.
        for i in 0..journal.published.len() {
            let old = &journal.published[i];
            if keep.contains(&old.id) {
                continue;
            }
            if !prefs.automatic_allowed() || !journal.frozen.is_disjoint(&old.hits) {
                let (id, hits) = (old.id, old.hits.clone());
                journal.frozen.extend(hits);
                keep.insert(id);
            } else if !spans.open_hits.is_disjoint(&old.hits) {
                keep.insert(old.id);
            } else {
                self.remove(&scope, old.id)?;
            }
        }
        journal.published.retain(|old| keep.contains(&old.id));
        Ok(result)
    }

    pub fn delete(&mut self, scope: &Scope, id: i64) -> Result<bool, HistoryError> {
        self.delete_if(scope, id, |_| true)
    }

    fn delete_if(
        &self,
        scope: &Scope,
        id: i64,
        authorized: impl FnOnce(&Entry) -> bool,
    ) -> Result<bool, HistoryError> {
        let mut journal = self.writer.lock().map_err(|_| HistoryError::Unavailable)?;
        // A late revision can merge two encounters and reuse the first ID.
        // Compare the version on disk while holding the publication lock.
        if !self.entry(scope, id)?.as_ref().is_some_and(authorized) {
            return Ok(false);
        }
        std::fs::remove_file(self.path(id))?;
        if journal.source.as_ref().is_some_and(|(_, s, _)| s == scope)
            && let Some(i) = journal.published.iter().position(|p| p.id == id)
        {
            let old = journal.published.remove(i);
            journal.deleted.extend(old.hits);
        }
        Ok(true)
    }
}

impl Settlement {
    fn stop(&self) -> i64 {
        match self.end {
            EncounterEnd::Idle { ts_ns }
            | EncounterEnd::Zone { ts_ns, .. }
            | EncounterEnd::Boss { ts_ns, .. }
            | EncounterEnd::RecordingEof { ts_ns } => ts_ns,
        }
    }

    fn contains(&self, point: (i64, u64)) -> bool {
        match self.end {
            EncounterEnd::Idle { ts_ns } => point.0 < ts_ns,
            EncounterEnd::Boss {
                ts_ns,
                ingest_order,
            }
            | EncounterEnd::Zone {
                ts_ns,
                ingest_order,
            } => point <= (ts_ns, ingest_order),
            EncounterEnd::RecordingEof { ts_ns } => point.0 <= ts_ns,
        }
    }
}

#[cfg(test)]
impl History {
    fn open(path: &std::path::Path) -> Self {
        Self::new(
            path.to_owned(),
            Arc::new(FieldRecording::load(Some(path.to_owned()))),
        )
    }
}
#[cfg(test)]
mod tests {
    mod batch;
    use super::*;
    use crate::meter::{
        Meter,
        query::{CombatReader, Query, ReadError, ReadTarget},
    };
    use mmk_proto::v1::{
        self,
        Region::{Jp, Tw},
        event::Body as Event,
        fact::Body,
    };
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;

    const T: i64 = 9_007_199_254_740_993;
    const S: i64 = 1_000_000_000;
    const ACCOUNT: &str = "account-alpha";

    fn event(m: &mut Meter, body: Event) {
        m.observe(1, &v1::Event { body: Some(body) });
    }
    fn start(m: &mut Meter, source: u64, region: v1::Region, demo: bool) {
        use v1::configure::Source;
        m.configured(
            1,
            &v1::Configure {
                source: Some(if demo {
                    Source::Synthetic(Default::default())
                } else {
                    Source::Live(Default::default())
                }),
                client: Some(v1::Client {
                    region: region as i32,
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        if !demo {
            m.allow_fixture_eof(1);
        }
        event(
            m,
            Event::SourceStarted(v1::SourceStarted {
                live_capture: None,
                source_generation: source,
            }),
        );
    }
    fn fact(time: i64, body: Body) -> v1::Fact {
        v1::Fact {
            ts_ns: T + time * S,
            region: Tw as i32,
            source_generation: 1,
            source_zone: None,
            personal_zone: None,
            account_id: Some(ACCOUNT.into()),
            body: Some(body),
        }
    }
    fn hit(time: i64, id: u64, rev: u32, damage: u64) -> v1::Fact {
        fact(
            time,
            Body::Hit(v1::Hit {
                hit_id: id,
                revision: rev,
                attacker_instance_id: Some(7),
                damage: Some(damage),
                countable: true,
                ..Default::default()
            }),
        )
    }
    fn actor() -> v1::Fact {
        fact(
            -1,
            Body::Entity(v1::Entity {
                instance_id: 7,
                action: v1::EntityAction::Upsert as i32,
                kind: v1::EntityKind::Player as i32,
                is_local: Some(true),
                character_id: Some("same-character".into()),
                ..Default::default()
            }),
        )
    }
    fn movement(time: i64) -> v1::Fact {
        fact(time, Body::CharacterPosition(Default::default()))
    }
    fn append(m: &mut Meter, facts: Vec<v1::Fact>) {
        event(m, Event::Facts(v1::FactBatch { facts }));
    }
    fn fixture(account: Option<&str>, region: v1::Region) -> Meter {
        fixture_damage(account, region, 100)
    }
    fn fixture_damage(account: Option<&str>, region: v1::Region, damage: u64) -> Meter {
        let mut m = Meter::default();
        start(&mut m, 1, region, false);
        let mut facts = vec![
            actor(),
            hit(0, 11, 1, damage),
            hit(4, 11, 2, 120),
            movement(15),
        ];
        for f in &mut facts {
            f.account_id = account.map(str::to_owned);
            f.region = region as i32;
        }
        append(&mut m, facts);
        m
    }
    fn current(m: &Meter) -> &Session {
        m.session(m.current().unwrap()).unwrap()
    }
    fn query(target: ReadTarget) -> Query {
        serde_json::from_value(serde_json::json!({"target":target})).unwrap()
    }

    #[test]
    fn export_preserves_unknowns() {
        let line = csv_line(1, Some(100), None);
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields, ["1", "100", ""]);
    }

    #[test]
    fn history_operations_are_scoped_after_dialog_and_waits() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let m = fixture(Some(ACCOUNT), Tw);
        let id = db.save(current(&m))?.unwrap();
        let meter = Arc::new(Mutex::new(m));
        let reader = CombatReader::with_history(meter.clone(), db.clone());
        let auth = reader.scope().unwrap();
        let list = db.entries(&reader, &auth)?;
        assert_eq!(list.len(), 1);
        let row = serde_json::to_value(&list[0]).unwrap();
        assert_eq!(row["damage"], "120");
        assert_eq!(row["firstNs"], T.to_string());
        assert_eq!(row["dps"], 8.0);
        assert_eq!(row["id"], id.to_string());
        assert!(row.get("source").is_none());
        assert!(row.get("accountId").is_none());
        let version = list[0].version.parse().unwrap();
        let output = dir.path().join("numbers.csv");
        assert!(!db.export(&reader, &auth, id, version, || Ok(None))?);
        assert!(!output.exists());
        assert!(db.export(&reader, &auth, id, version, || Ok(Some(output.clone())))?);
        let data = std::fs::read_to_string(&output)?;
        assert_eq!(
            data.lines().collect::<Vec<_>>(),
            ["number,damage,dps", "0,120,8", "1,120,8"]
        );
        std::fs::write(&output, "keep")?;
        assert!(!db.export(&reader, &auth, id, version, || {
            *meter.lock().unwrap() = fixture(Some("another"), Tw);
            Ok(Some(output.clone()))
        })?);
        assert!(!db.delete_current(&reader, &auth, id, version)?);
        assert!(db.entries(&reader, &auth).is_err());
        let other = reader.scope().unwrap();
        assert!(db.entries(&reader, &other)?.is_empty());
        assert!(!db.delete_current(&reader, &other, id, version)?);
        assert!(!db.export(&reader, &other, id, version, || panic!("wrong account"))?);
        *meter.lock().unwrap() = fixture(Some(ACCOUNT), Tw);
        assert!(!db.export(&reader, &auth, id, version, || {
            assert!(db.delete_current(&reader, &auth, id, version)?);
            Ok(Some(output.clone()))
        })?);
        assert!(!db.export(&reader, &auth, id, version, || panic!("deleted"))?);
        assert_eq!(std::fs::read_to_string(&output)?, "keep");
        assert!(db.entries(&reader, &auth)?.is_empty());
        Ok(())
    }

    #[test]
    fn late_confirmation_rejects_reordered_earlier_hits() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let mut facts = vec![
            fact(
                -4,
                Body::Zone(v1::Zone {
                    zone_generation: 1,
                    zone_id: Some(4),
                    field_channel: false,
                }),
            ),
            actor(),
            actor(),
            hit(5, 1, 1, 7),
            fact(25, Body::Entity(Default::default())),
        ];
        facts[2].ts_ns = T + 10 * S;
        for (i, f) in facts.iter_mut().enumerate() {
            f.source_zone = Some(1);
            if i < 2 {
                f.account_id = None;
            }
        }
        append(&mut m, facts);
        assert!(db.save(current(&m))?.is_none());
        Ok(())
    }
    #[test]
    fn late_confirmation_does_not_authorize_previous_session() {
        let mut m = Meter::default();
        let mut previous = None;
        for n in 1..=2 {
            start(&mut m, n, Tw, false);
            let mut facts = vec![
                fact(
                    -4,
                    Body::Zone(v1::Zone {
                        zone_generation: 2,
                        zone_id: Some(4),
                        field_channel: false,
                    }),
                ),
                actor(),
                hit(0, 1, 1, 7),
                actor(),
                hit(19, 2, 1, 9),
            ];
            facts[3].ts_ns = T + 18 * S;
            for (i, f) in facts.iter_mut().enumerate() {
                f.source_generation = n;
                f.source_zone = Some(2);
                if i < 3 {
                    f.account_id = None;
                }
            }
            append(&mut m, facts);
            assert!(current(&m).scope().is_some());
            previous.get_or_insert(m.current().unwrap());
        }
        let key = previous.unwrap();
        let reader = CombatReader::new(Arc::new(Mutex::new(m)));
        assert!(matches!(
            reader.query(query(ReadTarget::Session(key))),
            Err(ReadError::NotFound)
        ));
    }
    #[test]
    fn foreign_visit_cannot_split_or_settle_history() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let mut facts = vec![
            fact(
                -4,
                Body::Zone(v1::Zone {
                    zone_generation: 2,
                    zone_id: Some(4),
                    field_channel: false,
                }),
            ),
            actor(),
            actor(),
            hit(0, 1, 1, 7),
            fact(
                1,
                Body::Entity(v1::Entity {
                    instance_id: 12,
                    action: v1::EntityAction::Upsert.into(),
                    kind: v1::EntityKind::Monster.into(),
                    boss_appearance: true,
                    ..Default::default()
                }),
            ),
            hit(2, 2, 1, 9),
            fact(20, Body::Entity(Default::default())),
        ];
        for (i, f) in facts.iter_mut().enumerate() {
            f.source_zone = Some(if i == 4 || i == 6 { 1 } else { 2 });
            if i < 2 || i == 4 || i == 6 {
                f.account_id = None;
            }
        }
        append(&mut m, facts);
        assert!(db.save(current(&m))?.is_none());
        let mut progress = fact(21, Body::Entity(Default::default()));
        progress.source_zone = Some(2);
        append(&mut m, vec![progress]);
        assert!(db.save(current(&m))?.is_some());
        let rows = db.list(&current(&m).scope().unwrap())?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].damage, 16);
        Ok(())
    }

    #[test]
    fn scoped_history_worker_requires_live_matching_identity() -> Result<(), HistoryError> {
        use v1::configure::Source;
        for case in [
            "recording",
            "field-default",
            "field-enabled",
            "field-auto-off",
            "field-boss",
            "field-boss-before-confirmation",
            "field-boss-consumed",
            "field-boss-mixed",
            "field-boss-foreign",
            "wrong-player",
            "wrong-account",
            "retired",
            "live",
        ] {
            let dir = tempdir()?;
            let db = History::open(dir.path());
            if matches!(case, "field-enabled" | "field-auto-off") {
                apply_preferences(&db.settings, case != "field-auto-off", true);
            }
            let mut m = Meter::default();
            m.observed = true;
            m.configured(
                1,
                &v1::Configure {
                    source: Some(if case == "recording" {
                        Source::Recording(Default::default())
                    } else {
                        Source::Live(Default::default())
                    }),
                    client: Some(v1::Client {
                        region: Tw as i32,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            let worker = db.attach(&mut m)?;
            event(
                &mut m,
                Event::SourceStarted(v1::SourceStarted {
                    live_capture: None,
                    source_generation: 1,
                }),
            );
            let mut facts = vec![
                fact(
                    -4,
                    Body::Zone(v1::Zone {
                        zone_generation: 1,
                        zone_id: Some(4),
                        field_channel: false,
                    }),
                ),
                actor(),
                actor(),
                fact(2, Body::DamageFloaterObserved(v1::DamageFloaterObserved {
                    observation_id: 8,
                    attacker_instance_id: Some(7),
                    target_instance_id: Some(9),
                    damage: 25,
                    ..Default::default()
                })),
                fact(18, Body::Entity(Default::default())),
            ];
            if let Some(Body::Zone(zone)) = &mut facts[0].body {
                zone.field_channel = case != "live";
            }
            if case == "field-boss" {
                facts.insert(3, fact(0, crate::meter::encounters::boss_fixture()));
            }
            if let Some(Body::Entity(e)) = &mut facts[2].body {
                match case {
                    "wrong-player" => e.character_id = Some("different".into()),
                    "retired" => e.action = v1::EntityAction::Remove.into(),
                    _ => (),
                }
            }
            for (i, f) in facts.iter_mut().enumerate() {
                f.source_zone = Some(1);
                if i < 2 {
                    f.account_id = None;
                }
                if i == 3 && case == "wrong-account" {
                    f.account_id = Some("another".into());
                }
            }
            if case.starts_with("field-boss-") {
                let mut boss = fact(-2, crate::meter::encounters::boss_fixture());
                boss.account_id = None;
                boss.source_zone = Some(if case == "field-boss-foreign" { 2 } else { 1 });
                if matches!(case, "field-boss-consumed" | "field-boss-mixed") {
                    let mut prior = facts[3].clone();
                    prior.account_id = None;
                    if let Some(Body::DamageFloaterObserved(d)) = &mut prior.body {
                        d.observation_id = 7;
                    }
                    if case == "field-boss-consumed" {
                        facts[0].ts_ns = T - 24 * S;
                        boss.ts_ns = T - 22 * S;
                        prior.ts_ns = T - 20 * S;
                    } else {
                        // A concealed hit just before the boss must still veto the span.
                        prior.ts_ns = T - 3 * S;
                    }
                    facts.insert(1, prior);
                }
                facts.insert(1, boss);
            }
            append(&mut m, facts);
            worker.flush();
            let scope = current(&m).scope();
            assert_eq!(scope.is_some(), case == "live" || case.starts_with("field-"));
            if let Some(scope) = scope {
                let entries = History::open(dir.path()).list(&scope)?;
                let saved = matches!(
                    case,
                    "live" | "field-enabled" | "field-boss" | "field-boss-before-confirmation"
                );
                assert_eq!(entries.len(), usize::from(saved), "{case}");
                if saved {
                    assert_eq!(entries[0].damage, 25);
                    let saved = db.read(&scope, entries[0].id, Playback::default())?.unwrap();
                    assert!(saved.facts().all(|f| f.source_zone == Some(1)
                        && f.account_id.as_deref() == Some(ACCOUNT)
                        && !matches!(f.body, Some(Body::Zone(_)))));
                    if case == "field-boss-before-confirmation" {
                        assert!(saved.facts().all(|f|
                            !matches!(f.body, Some(Body::Entity(e)) if e.boss_appearance)));
                    }
                }
            } else {
                assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
            }
            worker.shutdown();
        }
        Ok(())
    }

    #[test]
    fn mixed_confirmation_never_saves_a_partial_encounter() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        for foreign in [false, true] {
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            let mut facts = vec![
                fact(
                    -4,
                    Body::Zone(v1::Zone {
                        zone_generation: 1,
                        zone_id: Some(1),
                        field_channel: false,
                    }),
                ),
                actor(),
                hit(0, 7, 1, 15),
                actor(),
                hit(3, 8, 1, 25),
                fact(23, Body::Entity(Default::default())),
            ];
            facts[3].ts_ns = T + 2 * S;
            for (i, f) in facts.iter_mut().enumerate() {
                f.source_zone = Some(if foreign && i == 2 { 2 } else { 1 });
                if i < 3 {
                    f.account_id = None;
                }
            }
            append(&mut m, facts);
            assert!(current(&m).scope().is_some());
            assert!(db.save(current(&m))?.is_none());
        }
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn late_confirmation_saves_only_matching_zone_and_account() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let mut prior = None;
        for zone in 1..=3 {
            let id = if zone == 1 { ACCOUNT } else { "second" };
            let time = zone as i64 * 50;
            let mut person = actor();
            person.ts_ns = T + time * S;
            if let Some(Body::Entity(e)) = &mut person.body {
                e.instance_id = zone;
                e.character_id = Some(format!("player-{zone}"));
            }
            let tagged = |mut f: v1::Fact, known: bool| {
                if let Some(Body::CharacterPosition(p)) = &mut f.body {
                    p.zone_generation = Some(zone);
                }
                f.account_id = known.then(|| id.to_owned());
                f.source_zone = Some(zone);
                f
            };
            append(
                &mut m,
                vec![
                    tagged(
                        fact(
                            time,
                            Body::Zone(v1::Zone {
                                zone_generation: zone,
                                zone_id: Some(42),
                                field_channel: false,
                            }),
                        ),
                        false,
                    ),
                    tagged(person.clone(), false),
                    tagged(hit(time + 1, 100 + zone, 1, 99), false),
                    tagged(movement(time + 17), false),
                ],
            );
            assert!(current(&m).scope().is_none());
            assert!(db.save(current(&m))?.is_none());
            person.ts_ns = T + (time + 18) * S;
            append(
                &mut m,
                vec![
                    tagged(person, true),
                    tagged(hit(time + 20, zone, 1, zone * 10), true),
                    tagged(movement(time + 36), true),
                ],
            );
            let s = current(&m);
            let scope = s.scope().expect("confirmed late");
            let saved = db.save(s)?.expect("settled");
            let reopened = History::open(dir.path());
            let rows = reopened.list(&scope)?;
            assert_eq!(rows.len(), if zone == 3 { 2 } else { 1 });
            assert_eq!(
                rows.iter().find(|r| r.id == saved).unwrap().damage,
                (zone * 10) as u128
            );
            let replay = reopened.read(&scope, saved, Playback::default())?.unwrap();
            assert!(replay.facts().all(|f| f.source_zone == Some(zone)
                && f.account_id.as_deref() == Some(id)
                && !matches!(f.body,Some(Body::Hit(h)) if h.hit_id != zone)));
            if let Some(previous) = &prior {
                assert_eq!(reopened.list(previous)?.len(), 1);
            } else {
                prior = Some(scope);
            }
            append(&mut m, vec![tagged(movement(time + 37), false)]);
            assert!(current(&m).scope().is_none());
        }
        Ok(())
    }

    #[test]
    fn account_and_region_are_mandatory() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        for m in [
            fixture(None, Tw),
            fixture(Some(""), Tw),
            fixture(Some("   "), Tw),
            fixture(Some(ACCOUNT), v1::Region::Unspecified),
        ] {
            assert_eq!(db.save(current(&m))?, None);
        }
        for extra in [
            v1::Fact {
                account_id: None,
                ..movement(16)
            },
            v1::Fact {
                account_id: Some("other".into()),
                ..movement(16)
            },
            v1::Fact {
                region: Jp as i32,
                ..movement(16)
            },
            v1::Fact {
                account_id: Some("other".into()),
                ..actor()
            },
            fact(16, Body::Synthetic(Default::default())),
        ] {
            let mut m = fixture(Some(ACCOUNT), Tw);
            append(&mut m, vec![extra]);
            assert_eq!(db.save(current(&m))?, None);
            assert!(current(&m).scope().is_none());
        }
        let mut demo = Meter::default();
        start(&mut demo, 1, Tw, true);
        append(&mut demo, vec![hit(0, 11, 1, 100), movement(15)]);
        assert_eq!(db.save(current(&demo))?, None);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn one_file_per_encounter() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut m = fixture(Some(ACCOUNT), Tw);
        append(&mut m, vec![hit(15, 22, 1, 30), movement(30)]);
        let session = current(&m);
        let scope = session.scope().unwrap();
        let other = fixture(Some("another"), Tw);
        let mut db = History::open(dir.path());
        db.save(session)?.unwrap();
        assert_eq!(db.list(&scope)?.len(), 2);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 2);
        let mut totals = Vec::new();
        for path in std::fs::read_dir(dir.path())? {
            let path = path?;
            let filename = path.file_name();
            assert!(!filename.to_string_lossy().contains(ACCOUNT));
            assert!(!filename.to_string_lossy().contains("same-character"));
            let dest = tempdir()?;
            std::fs::rename(path.path(), dest.path().join(filename))?;
            let moved = History::open(dest.path());
            let entries = moved.list(&scope)?;
            assert_eq!(entries.len(), 1);
            assert!(moved.list(&current(&other).scope().unwrap())?.is_empty());
            let saved = moved
                .read(&scope, entries[0].id, Default::default())?
                .unwrap();
            let ids: Vec<_> = saved
                .facts()
                .filter_map(|f| {
                    if let Some(Body::Hit(h)) = f.body {
                        Some(h.hit_id)
                    } else {
                        None
                    }
                })
                .collect();
            assert!(ids == [11, 11] || ids == [22]);
            assert!(
                !saved
                    .facts()
                    .any(|f| matches!(f.body, Some(Body::CharacterPosition(_))))
            );
            totals.push(entries[0].damage);
        }
        totals.sort();
        assert_eq!(totals, [30, 120]);
        Ok(())
    }

    #[test]
    fn boss_archive_reopens_with_boundary_but_without_next_hit() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(
            &mut m,
            vec![
                hit(0, 11, 1, 120),
                fact(6, crate::meter::encounters::boss_fixture()),
                hit(6, 12, 1, 30),
            ],
        );
        let boundary = current(&m).timed_facts().nth(1).unwrap().0;
        let id = History::open(dir.path())
            .save(current(&m))?
            .expect("settled");
        let saved = History::open(dir.path());
        let scope = current(&m).scope().unwrap();
        let archive = saved.read(&scope, id, Default::default())?.unwrap();
        assert_eq!(archive.facts().count(), 2);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), saved);
        let mut q = query(ReadTarget::Saved(id));
        let full = reader.query(q.clone()).unwrap();
        let total = full.stats.unwrap().total;
        assert_eq!(total.damage, Some(120));
        assert_eq!(total.dps, Some(20.));
        assert_eq!(
            serde_json::to_value(&full.encounters[0]).unwrap()["end"],
            serde_json::json!({"reason":"boss","tsNs":(T+6*S).to_string(),"ingestOrder":boundary.to_string()})
        );
        q.playback.playhead_ns = Some(T + 3 * S);
        let early = reader.query(q).unwrap();
        assert_eq!(early.encounters[0].end, None);
        assert_eq!(early.stats.unwrap().total.dps, Some(40.));
        Ok(())
    }

    #[test]
    fn decode_version_survives_reopen_and_replay_with_reused_source_key() -> Result<(), HistoryError>
    {
        let dir = tempdir()?;
        let session = |state: v1::VersionState| {
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            event(
                &mut m,
                Event::Version(v1::VersionStatus {
                    source_generation: 1,
                    state: state.into(),
                    ..Default::default()
                }),
            );
            append(&mut m, vec![actor(), hit(0, 11, 1, 100), movement(15)]);
            m
        };
        let old = session(v1::VersionState::Compatible);
        let id = History::open(dir.path()).save(current(&old))?.unwrap();
        let live = session(v1::VersionState::Verified);
        let db = History::open(dir.path());
        let reader = CombatReader::with_history(Arc::new(Mutex::new(live)), db.clone());
        let auth = reader.scope().unwrap();
        let list = db.entries(&reader, &auth)?;
        let mut json = serde_json::to_value(db.list(&auth.1)?.remove(0)).unwrap();
        json.as_object_mut()
            .unwrap()
            .remove("protocol_version_state")
            .unwrap();
        let missing = serde_json::from_value::<Entry>(json).unwrap();
        assert_eq!(
            missing.protocol_version_state,
            crate::meter::ProtocolVersionState::Unknown
        );
        let state = |row: serde_json::Value| row["protocolVersionState"].clone();
        assert_eq!(state(serde_json::to_value(&list[0]).unwrap()), "compatible");
        assert_eq!(
            state(serde_json::to_value(reader.current().unwrap().unwrap()).unwrap()),
            "verified"
        );
        let mut q = query(ReadTarget::Saved(id));
        let replay = reader.query(q.clone()).unwrap();
        assert_eq!(
            state(serde_json::to_value(replay.source).unwrap()),
            "compatible"
        );
        q.playback.through_order = Some(replay.rows[0].ingest_order);
        assert_eq!(
            state(serde_json::to_value(reader.query(q).unwrap().source).unwrap()),
            "compatible"
        );
        Ok(())
    }

    #[test]
    fn shared_guild_and_combat_reuse_aliases_but_keep_separate_lists() -> Result<(), HistoryError> {
        use serde_json::{from_value, json, to_value};
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        db.save(current(&m))?;
        db.append_guild(&[guild::Message {
            scope: scope.clone(),
            line: guild::Line { ms: 1, text: String::new() },
        }])?;
        for chat_first in [true, false] {
            let share = Share::default();
            let request = || from_value(json!({"region":1,"alias":1,"search":""})).unwrap();
            if chat_first {
                share.guild_accounts(&db)?;
                assert!(!share.matches(&scope, 1, 1));
            } else {
                share.entries(&db)?;
                assert!(share.guild_page(&db, request()).is_err());
            }
            let chat = to_value(share.guild_accounts(&db)?).unwrap();
            let battles = to_value(share.entries(&db)?).unwrap();
            assert!(chat == json!([{"region":1,"alias":1}]));
            assert_eq!(battles[0]["alias"], 1);
            assert!(share.matches(&scope, 1, 1));
            assert_eq!(share.guild_page(&db, request())?.rows.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn shared_archives_require_remote_authorization() {
        let request = serde_json::json!({"target":{"shared":{"saved":"11","region":1,"alias":1}}});
        let parsed = serde_json::from_value::<Query>(request);
        assert!(parsed.is_ok(), "remote shared target must parse");
        let reader = CombatReader::new(Default::default());
        assert!(matches!(
            reader.query(parsed.unwrap()),
            Err(ReadError::NotFound)
        ));
    }

    #[test]
    fn shared_archives_bind_each_page_and_hit_to_the_listed_scope() -> Result<(), HistoryError> {
        use serde_json::{json, to_value};
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let save = |account, region, damage| {
            let meter = fixture_damage(Some(account), region, damage);
            History::open(dir.path())
                .save(current(&meter))
                .unwrap()
                .unwrap()
        };
        let tw = save(ACCOUNT, Tw, 100);
        let second = save(ACCOUNT, Tw, 101);
        let other = save("another-account", Tw, 102);
        let jp = save(ACCOUNT, Jp, 103);
        let share = Share::default();
        let rows = to_value(share.entries(&db)?).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 4);
        for private in [
            ACCOUNT,
            "another-account",
            &current(&fixture(Some(ACCOUNT), Tw))
                .scope()
                .unwrap()
                .account_tag(),
        ] {
            assert!(!rows.to_string().contains(private));
        }
        let row = |id: i64| {
            rows.as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id.to_string())
                .unwrap()
        };
        assert_eq!(row(tw)["alias"], row(second)["alias"]);
        assert_ne!(row(tw)["alias"], row(other)["alias"]);
        assert_ne!(row(tw)["alias"], row(jp)["alias"]);
        let reader = CombatReader::with_history(Default::default(), db.clone());
        let target = |id: i64, owner| {
            serde_json::from_value(json!({"shared":{
                "saved":id.to_string(), "alias":row(owner)["alias"], "region":row(owner)["region"]
            }}))
            .unwrap()
        };
        for (id, expected) in [(tw, 100), (jp, 103), (other, 102), (second, 101), (tw, 100)] {
            let t = target(id, id);
            let mut q = query(t);
            let read = |q| reader.query_in(q, Some(&share));
            assert!(reader.query(q.clone()).is_err());
            assert!(reader.query_in(q.clone(), Some(&Share::default())).is_err());
            let page = read(q.clone()).unwrap();
            let version = page.source.version;
            assert_eq!(page.source.target, t);
            assert_eq!(row(id)["region"], page.source.region);
            assert!(!to_value(page).unwrap().to_string().contains(ACCOUNT));
            q.playback.playhead_ns = Some(T + 2 * S);
            assert_eq!(
                read(q.clone()).unwrap().stats.unwrap().total.damage,
                Some(expected)
            );
            let hit = |t| reader.hit_in(t, 11, version, q.playback, Some(&share));
            let detail = to_value(hit(t).unwrap()).unwrap();
            assert_eq!(detail["revisions"].as_array().unwrap().len(), 1);
            assert_eq!(detail["current"]["damage"], expected.to_string());
            assert!(reader.hit_at(t, 11, version, q.playback).is_err());
            assert!(hit(ReadTarget::Saved(id)).is_err());
            for owner in [tw, other, jp] {
                if row(owner)["alias"] == row(id)["alias"] {
                    continue;
                }
                assert!(read(query(target(id, owner))).is_err());
                assert!(hit(target(id, owner)).is_err());
            }
        }
        // Recheck the same playback and hit even with a warm cache.
        let mut cached = query(target(tw, tw));
        cached.playback.playhead_ns = Some(T + 2 * S);
        let version = reader.query_in(cached.clone(), Some(&share)).unwrap().source.version;
        let ReadTarget::Shared { alias, .. } = cached.target else { unreachable!() };
        let foreign = ReadTarget::Shared { saved: tw, alias, region: Jp as i32 };
        assert!(reader.query_in(query(foreign), Some(&share)).is_err());
        let change = |account| {
            rusqlite::Connection::open(db.path(tw))?
                .execute("UPDATE encounter SET account=?", [account])
        };
        change("  ")?;
        assert_eq!(share.entries(&db)?.len(), 3);
        assert!(reader.query_in(cached.clone(), Some(&share)).is_err());
        assert!(reader.hit_in(cached.target, 11, version, cached.playback, Some(&share)).is_err());
        change("another-account")?;
        assert!(reader.query_in(cached.clone(), Some(&share)).is_err());
        assert!(reader.query_in(query(target(tw, other)), Some(&share)).is_err());
        change(ACCOUNT)?;
        assert!(reader.query_in(cached, Some(&share)).is_ok());
        assert!(
            History::open(dir.path())
                .delete(&current(&fixture(Some(ACCOUNT), Tw)).scope().unwrap(), tw)?
        );
        assert!(
            reader
                .query_in(query(target(tw, tw)), Some(&share))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn reopen_and_replay() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let id = History::open(dir.path()).save(current(&m))?.unwrap();
        let target = ReadTarget::Saved(id);
        let mut db = History::open(dir.path());
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db.clone());
        let mut live = query(reader.current().unwrap().unwrap().target);
        live.encounter = reader.query(live.clone()).unwrap().latest_encounter;
        let original = reader.query(live).unwrap();
        let replayed = reader.query(query(target)).unwrap();
        assert_eq!(replayed.stats, original.stats);
        assert_eq!(replayed.stats.as_ref().unwrap().total.dps, Some(8.));
        let version = replayed.source.version;
        let order = replayed.rows[0].ingest_order;
        let mut q = query(target);
        q.playback.through_order = Some(order);
        let prefix = reader.query(q.clone()).unwrap();
        assert_eq!(prefix.stats.unwrap().total.damage, Some(100));
        assert_eq!(
            reader
                .hit_at(target, 11, version, q.playback)
                .unwrap()
                .revisions
                .len(),
            1
        );
        q.playback.through_order = None;
        q.playback.playhead_ns = Some(T + 2 * S);
        let early = reader.query(q.clone()).unwrap();
        assert_eq!(early.stats.unwrap().total.dps, Some(50.));
        assert_eq!(
            reader
                .hit_at(target, 11, version, q.playback)
                .unwrap()
                .revisions
                .len(),
            1
        );
        q.playback.playhead_ns = Some(T + 4 * S);
        assert_eq!(reader.query(q).unwrap().stats.unwrap().total.dps, Some(30.));
        assert_eq!(reader.query(query(target)).unwrap().stats, original.stats);
        let other = fixture(Some(ACCOUNT), Jp);
        let other_id = db.save(current(&other))?.unwrap();
        assert!(db.delete(&scope, id)?);
        let reopened = History::open(dir.path());
        assert!(reopened.list(&scope)?.is_empty());
        assert_eq!(
            reopened.list(&current(&other).scope().unwrap())?[0].id,
            other_id
        );
        assert!(matches!(
            reader.query(query(target)),
            Err(ReadError::NotFound)
        ));
        Ok(())
    }

    #[cfg(debug_assertions)]
    #[test]
    fn settings_modes_are_isolated() -> std::io::Result<()> {
        use crate::meter::field_recording::SettingError;
        use crate::sidecar::commands::LaunchMode::*;
        let root = tempdir()?;
        let config = root.path().join("config");
        let local = root.path().join("data");
        let storage = |mode, id, fixture| {
            crate::storage(
                mode,
                Some(config.clone()),
                Some(local.clone()),
                root.path(),
                id,
                fixture,
            )
        };
        let live = storage(Live, None, false)?;
        live.settings.set_automatic(false).unwrap();
        let history = live.history.unwrap();
        assert_eq!(history.directory, local.join("history"));
        assert!(Arc::ptr_eq(&live.settings, &history.settings));
        assert!(config.join("settings.json").is_file());
        let id = "0123456789abcdef0123456789abcdef";
        let recording = storage(Recording, Some(id), false)?;
        let folder = root.path().join(format!("mmk-history-{id}"));
        assert_eq!(recording.history.unwrap().directory, folder);
        recording.settings.set(true).unwrap();
        let fixture = storage(Recording, Some(id), true)?;
        let db = fixture.history.unwrap();
        assert!(fixture.fixture);
        assert_eq!(db.directory, folder.join("fixture"));
        assert!(db.directory.is_dir());
        assert!(Arc::ptr_eq(&fixture.settings, &db.settings));
        assert_eq!(db.settings.enabled(), Ok(true));
        assert_eq!(db.settings.automatic(), Ok(true));
        assert!(storage(Recording, Some(id), true).is_err());
        for id in [
            None,
            Some("../bad"),
            Some("x123456789abcdef0123456789abcdef"),
        ] {
            let isolated = storage(Recording, id, false)?;
            let db = isolated.history.unwrap();
            assert!(Arc::ptr_eq(&isolated.settings, &db.settings));
            assert_eq!(db.settings.automatic(), Ok(true));
            assert_eq!(db.settings.enabled(), Ok(false));
            isolated.settings.set(true).unwrap();
            assert!(db.directory.join("settings.json").is_file());
            drop(isolated.temporary);
            assert!(!db.directory.exists());
        }
        for mode in [Stress, Unknown] {
            let disabled = storage(mode, Some(id), true)?;
            assert!(disabled.history.is_none());
            assert_eq!(disabled.settings.set(true), Err(SettingError::Unavailable));
        }
        let live = storage(Live, None, false)?;
        assert_eq!(live.settings.automatic(), Ok(false));
        assert_eq!(live.settings.enabled(), Ok(false));
        Ok(())
    }

    fn apply_preferences(settings: &FieldRecording, automatic: bool, field: bool) {
        use crate::meter::field_recording::{Locale, SettingsValues};
        settings
            .apply_settings(
                SettingsValues {
                    desktop: Default::default(),
                    locale: Some(Locale::Japanese),
                    automatic,
                    field,
                },
                serde_json::json!(settings.read_settings()),
            )
            .unwrap();
    }

    #[test]
    fn master_and_field_preferences() -> Result<(), HistoryError> {
        use crate::meter::encounters::{Encounter, Kind};
        let dir = tempdir()?;
        let load = || FieldRecording::load(Some(dir.path().to_owned()));
        assert_eq!(load().automatic(), Ok(true));
        assert_eq!(load().enabled(), Ok(false));
        for enabled in [true, false] {
            for include_field in [false, true] {
                load().set_automatic(enabled).unwrap();
                load().set(include_field).unwrap();
                let settings = load();
                let grouped = FieldRecording::load(Some(dir.path().join("grouped")));
                apply_preferences(&grouped, enabled, include_field);
                for kind in [None, Some(Kind::Boss), Some(Kind::Field)] {
                    let confirmed_field = kind == Some(Kind::Field);
                    let e = Encounter {
                        first: 0,
                        last: 0,
                        hits: 1,
                        end: None,
                        kind,
                    };
                    let allowed = settings.allows_history(&e).unwrap();
                    assert_eq!(grouped.allows_history(&e), Ok(allowed));
                    assert_eq!(allowed, enabled && (!confirmed_field || include_field));
                }
            }
        }
        let m = fixture(Some(ACCOUNT), Tw);
        let mut db = History::new(dir.path().join("history"), Arc::new(load()));
        assert_eq!(db.save(current(&m))?, None);
        Ok(())
    }

    #[test]
    fn preferences_are_frozen_at_settlement_without_retroactive_saves() -> Result<(), HistoryError>
    {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let mut m = Meter::default();
        let worker = db.attach(&mut m)?;
        start(&mut m, 1, Tw, false);
        // Hold back disk work across all three settlements. The receiver
        // must neither wait on the writer nor inherit a later preference.
        let busy = db.writer.lock().unwrap();
        append(&mut m, vec![hit(0, 1, 1, 10), movement(15)]);
        apply_preferences(&db.settings, false, true);
        append(&mut m, vec![hit(20, 2, 1, 20), movement(35)]);
        apply_preferences(&db.settings, true, false);
        append(&mut m, vec![hit(40, 3, 1, 30), movement(55)]);
        drop(busy);
        worker.flush();
        let scope = current(&m).scope().unwrap();
        let entries = db.list(&scope)?;
        let mut damage: Vec<_> = entries.iter().map(|e| e.damage).collect();
        damage.sort();
        assert_eq!(damage, [10, 30]);
        Ok(())
    }

    #[test]
    fn late_loss_revokes_unconfirmed_eof() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(&mut m, vec![hit(0, 11, 1, 40)]);
        event(
            &mut m,
            Event::CaptureEnded(v1::CaptureEnded {
                source_generation: 1,
                recording_eof_ns: Some(T + 5 * S),
            }),
        );
        let scope = current(&m).scope().unwrap();
        db.save(current(&m))?;
        assert_eq!(db.list(&scope)?.len(), 1);
        m.pong(
            1,
            &v1::Status {
                facts_dropped: 1,
                ..Default::default()
            },
        );
        db.save(current(&m))?;
        assert!(db.list(&scope)?.is_empty());
        Ok(())
    }

    #[test]
    fn worker_overflow_cannot_backfill_an_unobserved_preference_change() -> Result<(), HistoryError>
    {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let mut m = Meter::default();
        let worker = db.attach(&mut m)?;
        let busy = db.writer.lock().unwrap();
        for source in 1..=12 {
            start(&mut m, source, Tw, false);
            db.settings.set_automatic(source < 12).unwrap();
            append(
                &mut m,
                vec![
                    v1::Fact {
                        source_generation: source,
                        ..hit(0, source, 1, source)
                    },
                    v1::Fact {
                        source_generation: source,
                        ..movement(15)
                    },
                ],
            );
        }
        drop(busy);
        worker.flush();
        db.settings.set_automatic(true).unwrap();
        append(
            &mut m,
            vec![
                v1::Fact {
                    source_generation: 12,
                    ..hit(20, 13, 1, 100)
                },
                v1::Fact {
                    source_generation: 12,
                    ..movement(35)
                },
            ],
        );
        worker.flush();
        let scope = current(&m).scope().unwrap();
        let entries = db.list(&scope)?;
        assert!(entries.iter().any(|e| e.damage == 1));
        assert!(entries.iter().all(|e| e.damage < 12));
        start(&mut m, 13, Tw, false);
        append(
            &mut m,
            vec![
                v1::Fact {
                    source_generation: 13,
                    ..hit(0, 1, 1, 200)
                },
                v1::Fact {
                    source_generation: 13,
                    ..movement(15)
                },
            ],
        );
        worker.flush();
        assert!(db.list(&scope)?.iter().any(|e| e.damage == 200));
        Ok(())
    }

    #[test]
    fn retained_session_requires_current_scope_for_pages_and_details() {
        let meter = Arc::new(Mutex::new(fixture(Some(ACCOUNT), Tw)));
        let reader = CombatReader::new(meter.clone());
        let old = reader.current().unwrap().unwrap().target;
        reader.query(query(old)).unwrap();
        let first = SourceKey {
            process: 1,
            source: 1,
        };
        for (generation, account, region) in [
            (2, Some("other"), Tw),
            (3, None, Tw),
            (4, Some(ACCOUNT), Jp),
            (5, Some(ACCOUNT), Tw),
        ] {
            let mut m = meter.lock().unwrap();
            start(&mut m, generation, region, false);
            append(
                &mut m,
                vec![v1::Fact {
                    source_generation: generation,
                    account_id: account.map(str::to_owned),
                    region: region as i32,
                    ..hit(3, 11, 1, 9)
                }],
            );
            let version = m.session(first).unwrap().version;
            drop(m);
            let now = reader.current().unwrap().unwrap();
            assert_eq!(
                reader
                    .query(query(now.target))
                    .unwrap()
                    .stats
                    .unwrap()
                    .total
                    .damage,
                Some(9)
            );
            assert!(reader.hit(now.target, 11, now.version).is_ok());
            if generation == 5 {
                assert_eq!(
                    reader
                        .query(query(old))
                        .unwrap()
                        .stats
                        .unwrap()
                        .total
                        .damage,
                    Some(120)
                );
                assert_eq!(reader.hit(old, 11, version).unwrap().revisions.len(), 2);
            } else {
                assert!(matches!(reader.query(query(old)), Err(ReadError::NotFound)));
                assert!(matches!(
                    reader.hit(old, 11, version),
                    Err(ReadError::NotFound)
                ));
            }
        }
    }

    #[test]
    fn boss_appearance_and_damage_survive_history_reopen() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(
            &mut m,
            vec![
                actor(),
                hit(0, 1, 1, 150),
                hit(6, 2, 1, 30),
                fact(6, crate::meter::encounters::boss_fixture()),
                hit(6, 3, 1, 60),
                movement(21),
            ],
        );
        let scope = current(&m).scope().unwrap();
        db.save(current(&m))?;
        let entries = db.list(&scope)?;
        assert_eq!(entries.len(), 2);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db);
        let mut results = vec![];
        for entry in entries {
            let full = reader.query(query(ReadTarget::Saved(entry.id))).unwrap();
            assert_eq!(full.encounters.len(), 1);
            let total = full.stats.unwrap().total;
            results.push((total.damage, total.dps, full.encounters[0].end));
        }
        results.sort_by_key(|row| row.0);
        assert_eq!((results[0].0, results[0].1), (Some(60), Some(4.)));
        assert_eq!((results[1].0, results[1].1), (Some(180), Some(30.)));
        assert!(matches!(results[1].2, Some(EncounterEnd::Boss{ ts_ns, .. }) if ts_ns == T+6*S));
        Ok(())
    }

    #[test]
    fn final_fact_prefix_does_not_include_later_settlement() -> Result<(), HistoryError> {
        for eof in [false, true] {
            let dir = tempdir()?;
            let mut db = History::open(dir.path());
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            append(&mut m, vec![hit(0, 1, 1, 150)]);
            if eof {
                event(
                    &mut m,
                    Event::CaptureEnded(v1::CaptureEnded {
                        source_generation: 1,
                        recording_eof_ns: Some(T + 5 * S),
                    }),
                );
            } else {
                append(&mut m, vec![movement(15)]);
            }
            let target = ReadTarget::Saved(db.save(current(&m))?.unwrap());
            let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db);
            let mut q = query(target);
            let full = reader.query(q.clone()).unwrap();
            assert_eq!(
                full.stats.unwrap().total.dps,
                Some(if eof { 30. } else { 10. })
            );
            q.playback.through_order = Some(full.rows[0].ingest_order);
            let prefix = reader.query(q).unwrap();
            assert_eq!(prefix.source.observed_through_ns, Some(T.to_string()));
            assert!(!prefix.source.ended);
            assert_eq!(prefix.encounters[0].end, None);
            assert_eq!(prefix.stats.unwrap().total.dps, None);
        }
        Ok(())
    }

    #[test]
    fn denied_changes_cannot_modify_or_merge_existing_files() -> Result<(), HistoryError> {
        for case in ["late", "correction", "merge"] {
            let dir = tempdir()?;
            let mut db = History::open(dir.path());
            let mut m = fixture(Some(ACCOUNT), Tw);
            if case == "merge" {
                append(&mut m, vec![hit(20, 2, 1, 20), movement(35)]);
            }
            let scope = current(&m).scope().unwrap();
            db.save(current(&m))?;
            let before = db.list(&scope)?;
            db.settings.set_automatic(false).unwrap();
            let update = if case == "correction" {
                hit(10, 11, 3, 500)
            } else {
                hit(10, 3, 1, 80)
            };
            append(&mut m, vec![update, movement(35)]);
            assert_eq!(db.save(current(&m))?, None);
            db.settings.set_automatic(true).unwrap();
            append(&mut m, vec![movement(36)]);
            assert_eq!(db.save(current(&m))?, None);
            append(&mut m, vec![hit(40, 4, 1, 40), movement(55)]);
            db.save(current(&m))?;
            let after = db.list(&scope)?;
            assert_eq!(after.len(), before.len() + 1);
            for e in before {
                assert!(
                    after
                        .iter()
                        .any(|v| v.id == e.id && v.damage == e.damage && v.version == e.version)
                );
            }
        }
        Ok(())
    }

    fn roster_fact(time: i64, change: v1::party_roster::Change) -> v1::Fact {
        fact(
            time,
            Body::PartyRoster(v1::PartyRoster {
                zone_generation: 1,
                local_character_id: "same-character".into(),
                change: Some(change),
            }),
        )
    }

    fn with_roster(character_ids: Vec<String>) -> Meter {
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(
            &mut m,
            vec![
                fact(
                    -3,
                    Body::Zone(v1::Zone {
                        zone_generation: 1,
                        ..Default::default()
                    }),
                ),
                v1::Fact {
                    ts_ns: T - 2 * S,
                    ..actor()
                },
                roster_fact(
                    -2,
                    v1::party_roster::Change::Snapshot(v1::PartySnapshot { character_ids }),
                ),
            ],
        );
        m
    }

    #[test]
    fn roster_churn_since_one_snapshot_does_not_accumulate() -> Result<(), HistoryError> {
        use v1::party_roster::Change;
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = with_roster(vec!["same-character".into()]);
        for i in 0..32 {
            let guest = format!("guest-{i}");
            let time = i * 20;
            append(
                &mut m,
                vec![
                    roster_fact(time - 1, Change::Added(guest.clone())),
                    roster_fact(time - 1, Change::Removed(guest)),
                    hit(time, i as u64 + 1, 1, 60),
                    fact(time + 15, Body::SkillCast(Default::default())),
                ],
            );
        }
        let scope = current(&m).scope().unwrap();
        db.save(current(&m))?;
        let entries = db.list(&scope)?;
        assert_eq!(entries.len(), 32);
        for entry in entries {
            let s = db.read(&scope, entry.id, Default::default())?.unwrap();
            let changes: Vec<_> = s
                .facts()
                .filter_map(|f| match f.body {
                    Some(Body::PartyRoster(r)) => r.change,
                    _ => None,
                })
                .collect();
            assert!(matches!(changes.as_slice(), [Change::Snapshot(_)]));
        }
        Ok(())
    }

    #[test]
    fn roster_duplicate_notifications_preserve_live_ranking() -> Result<(), HistoryError> {
        use v1::party_roster::Change;
        let local = "same-character".to_owned();
        let guest = "guest".to_owned();
        for (initial, changes, expected) in [
            (
                vec![],
                vec![
                    Change::Added(local.clone()),
                    Change::Added(guest.clone()),
                    Change::Added(local.clone()),
                ],
                vec![8, 7],
            ),
            (
                vec![local.clone(), guest.clone()],
                vec![
                    Change::Removed(guest.clone()),
                    Change::Removed(local.clone()),
                    Change::Removed(guest.clone()),
                ],
                vec![],
            ),
            (
                vec![local.clone(), guest.clone()],
                vec![
                    Change::Removed(guest.clone()),
                    Change::Added(guest.clone()),
                    Change::Removed(guest.clone()),
                ],
                vec![7],
            ),
        ] {
            let dir = tempdir()?;
            let mut db = History::open(dir.path());
            let mut m = with_roster(initial);
            let teammate = fact(
                -1,
                Body::Entity(v1::Entity {
                    instance_id: 8,
                    action: v1::EntityAction::Upsert as i32,
                    kind: v1::EntityKind::Player as i32,
                    character_id: Some(guest.clone()),
                    ..Default::default()
                }),
            );
            append(&mut m, vec![teammate]);
            append(
                &mut m,
                changes
                    .into_iter()
                    .map(|change| roster_fact(-1, change))
                    .collect(),
            );
            let mut other = hit(0, 2, 1, 90);
            if let Some(Body::Hit(h)) = &mut other.body {
                h.attacker_instance_id = Some(8);
            }
            append(
                &mut m,
                vec![
                    hit(0, 1, 1, 60),
                    other,
                    fact(15, Body::SkillCast(Default::default())),
                ],
            );
            let id = db.save(current(&m))?.unwrap();
            let mut live = query(ReadTarget::Session(m.current().unwrap()));
            let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db);
            live.encounter = reader.query(live.clone()).unwrap().latest_encounter;
            let ranking = reader.query(live).unwrap().stats.unwrap().ranking;
            assert_eq!(
                ranking
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(|p| p.instance_id)
                    .collect::<Vec<_>>(),
                expected
            );
            let saved = reader.query(query(ReadTarget::Saved(id))).unwrap();
            assert_eq!(saved.stats.unwrap().ranking, ranking);
        }
        Ok(())
    }

    #[test]
    fn same_zone_retains_only_effective_roster_and_entity_evidence() -> Result<(), HistoryError> {
        use v1::party_roster::Change;
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(
            &mut m,
            vec![fact(
                -3,
                Body::Zone(v1::Zone {
                    zone_generation: 1,
                    ..Default::default()
                }),
            )],
        );
        for i in 0..32 {
            let roster = |change| roster_fact(i * 20 - 1, change);
            append(
                &mut m,
                vec![
                    v1::Fact {
                        ts_ns: T + (i * 20 - 2) * S,
                        ..actor()
                    },
                    roster(Change::Snapshot(v1::PartySnapshot {
                        character_ids: vec!["same-character".into()],
                    })),
                    roster(Change::Added("other".into())),
                    roster(Change::Removed("other".into())),
                    hit(i * 20, i as u64 + 1, 1, 60),
                    fact(i * 20 + 15, Body::SkillCast(Default::default())),
                ],
            );
        }
        let scope = current(&m).scope().unwrap();
        db.save(current(&m))?;
        let entries = db.list(&scope)?;
        assert_eq!(entries.len(), 32);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db.clone());
        for e in entries {
            let s = db.read(&scope, e.id, Default::default())?.unwrap();
            assert!(s.facts().count() <= 6);
            let page = reader.query(query(ReadTarget::Saved(e.id))).unwrap();
            assert_eq!(
                page.stats.unwrap().ranking.unwrap()[0].metrics.damage,
                Some(60)
            );
        }
        Ok(())
    }

    #[test]
    fn oversized_history_is_rejected_before_reading_facts() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let id = db.save(current(&m))?.unwrap();
        db.read(&scope, id, Default::default())?.unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(dir.path().join(format!("{id}.sqlite")))?
            .set_len(512 * 1024 * 1024 + 1)?;
        assert!(db.read(&scope, id, Default::default()).is_err());
        Ok(())
    }

    #[test]
    fn denied_retraction_preserves_published_file() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let id = db.save(current(&m))?.unwrap();
        db.settings.set_automatic(false).unwrap();
        let mut revoke = hit(16, 11, 3, 0);
        if let Some(Body::Hit(h)) = &mut revoke.body {
            h.countable = false;
        }
        append(&mut m, vec![revoke]);
        db.save(current(&m))?;
        db.settings.set_automatic(true).unwrap();
        append(&mut m, vec![movement(20)]);
        db.save(current(&m))?;
        assert_eq!(db.entry(&scope, id)?.unwrap().damage, 120);
        Ok(())
    }
    fn companion(time: i64, kind: v1::EntityKind, owner: Option<u64>) -> v1::Fact {
        fact(
            time,
            Body::Entity(v1::Entity {
                instance_id: 7,
                action: v1::EntityAction::Upsert as i32,
                kind: kind as i32,
                owner_instance_id: owner,
                ..Default::default()
            }),
        )
    }

    fn owner(time: i64) -> v1::Fact {
        fact(
            time,
            Body::Entity(v1::Entity {
                instance_id: 8,
                action: v1::EntityAction::Upsert as i32,
                kind: v1::EntityKind::Player as i32,
                ..Default::default()
            }),
        )
    }

    #[test]
    fn reopened_encounters_retain_precombat_skill_enhancement() -> Result<(), HistoryError> {
        for late in [false, true] {
            let dir = tempdir()?;
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            let level = |level| {
                fact(
                    -1,
                    Body::SkillEnhancement(v1::SkillEnhancement {
                        character_instance_id: 7,
                        skill_id: 12,
                        level,
                    }),
                )
            };
            let strike = |time, id| {
                let mut f = hit(time, id, 1, 100);
                if let Some(Body::Hit(h)) = &mut f.body {
                    h.source_kind = v1::HitSourceKind::Skill as i32;
                    h.source_id = Some(12);
                }
                f
            };
            let mut facts = vec![actor(), level(1), level(0), actor(), strike(0, 1)];
            if late {
                facts.swap(2, 4);
            }
            facts.extend([strike(20, 2), movement(35)]);
            append(&mut m, facts);
            let scope = current(&m).scope().unwrap();
            History::open(dir.path()).save(current(&m))?;
            let db = History::open(dir.path());
            let entries = db.list(&scope)?;
            assert_eq!(entries.len(), 2);
            let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db.clone());
            for entry in entries {
                let page = reader.query(query(ReadTarget::Saved(entry.id))).unwrap();
                assert_eq!(page.stats.unwrap().skills[0].enhancement_level, Some(0));
                if !late {
                    let saved = db.read(&scope, entry.id, Default::default())?.unwrap();
                    assert_eq!(
                        saved
                            .facts()
                            .filter(|f| matches!(f.body, Some(Body::SkillEnhancement(_))))
                            .count(),
                        1
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn reopened_encounter_preserves_precombat_companions() -> Result<(), HistoryError> {
        for kind in [v1::EntityKind::Pet, v1::EntityKind::Companion] {
            let dir = tempdir()?;
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            append(
                &mut m,
                vec![
                    owner(-2),
                    companion(-1, kind, Some(8)),
                    hit(0, 11, 1, 100),
                    movement(15),
                ],
            );
            let id = History::open(dir.path()).save(current(&m))?.unwrap();
            let reader =
                CombatReader::with_history(Arc::new(Mutex::new(m)), History::open(dir.path()));
            let stats = reader
                .query(query(ReadTarget::Saved(id)))
                .unwrap()
                .stats
                .unwrap();
            assert_eq!(stats.unattributed.hits, 0);
            assert_eq!(stats.players[0].metrics.damage, Some(100));
            assert_eq!(stats.companions[0].metrics.damage, Some(100));
        }
        Ok(())
    }

    #[test]
    fn reopened_encounter_applies_only_its_late_owner_evidence() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let mut m = Meter::default();
        let worker = db.attach(&mut m)?;
        start(&mut m, 1, Tw, false);
        let kind = v1::EntityKind::Companion;
        append(
            &mut m,
            vec![companion(-1, kind, None), hit(0, 11, 1, 100), movement(15)],
        );
        worker.flush();
        let scope = current(&m).scope().unwrap();
        let id = db.list(&scope)?[0].id;
        append(
            &mut m,
            vec![
                companion(16, kind, None),
                owner(17),
                hit(18, 22, 1, 50),
                companion(19, kind, Some(8)),
                movement(33),
            ],
        );
        worker.shutdown();
        assert_eq!(db.list(&scope)?.len(), 2);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), History::open(dir.path()));
        let mut q = query(ReadTarget::Saved(id));
        let full = reader.query(q.clone()).unwrap();
        let stats = full.stats.unwrap();
        assert_eq!(full.encounters.len(), 1);
        assert_eq!(stats.total.damage, Some(100));
        assert_eq!(stats.unattributed.hits, 0);
        assert_eq!(stats.players[0].metrics.damage, Some(100));
        assert_eq!(stats.companions[0].owner_instance_id.as_deref(), Some("8"));
        q.playback.playhead_ns = Some(T + 18 * S);
        let before = reader.query(q).unwrap().stats.unwrap();
        assert_eq!(before.unattributed.hits, 1);
        assert_eq!(before.companions[0].owner_instance_id, None);
        Ok(())
    }

    #[test]
    fn owner_evidence_survives_later_revisions_and_out_of_order_retirement()
    -> Result<(), HistoryError> {
        for (revise, removal) in [(true, 17), (false, 17), (false, 14), (false, 10)] {
            let dir = tempdir()?;
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            let kind = v1::EntityKind::Pet;
            let change = if revise {
                let mut revision = hit(20, 11, 2, 150);
                if let Some(Body::Hit(h)) = &mut revision.body {
                    h.attacker_instance_id = Some(9);
                }
                revision
            } else if removal == 10 {
                fact(removal, Body::Zone(Default::default()))
            } else {
                fact(
                    removal,
                    Body::Entity(v1::Entity {
                        instance_id: 7,
                        action: v1::EntityAction::Remove as i32,
                        ..Default::default()
                    }),
                )
            };
            append(
                &mut m,
                vec![
                    companion(-1, kind, None),
                    hit(0, 11, 1, 100),
                    movement(15),
                    owner(16),
                    companion(18, kind, Some(8)),
                    movement(19),
                    owner(17),
                    // A late zone revokes movement progress. Use a durable
                    // event clock so the prefix ends before its receipt.
                    fact(20, Body::SkillCast(Default::default())),
                    change,
                ],
            );
            let id = History::open(dir.path()).save(current(&m))?.unwrap();
            let reader =
                CombatReader::with_history(Arc::new(Mutex::new(m)), History::open(dir.path()));
            let mut q = query(ReadTarget::Saved(id));
            let full = reader.query(q.clone()).unwrap().stats.unwrap();
            assert_eq!(full.unattributed.hits, 1);
            q.playback.playhead_ns = Some(T + 18 * S);
            let before = reader.query(q).unwrap().stats.unwrap();
            assert_eq!(
                before.unattributed.hits, 0,
                "revise={revise}, removal={removal}"
            );
            assert_eq!(before.players[0].metrics.damage, Some(100));
        }
        Ok(())
    }

    #[test]
    fn reused_attacker_cannot_extend_unrelated_history() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let kind = v1::EntityKind::Companion;
        append(
            &mut m,
            vec![
                companion(-1, kind, None),
                hit(0, 11, 1, 100),
                fact(
                    1,
                    Body::Entity(v1::Entity {
                        instance_id: 7,
                        action: v1::EntityAction::Remove as i32,
                        ..Default::default()
                    }),
                ),
                companion(2, kind, None),
                movement(15),
                owner(17),
                companion(19, kind, Some(8)),
            ],
        );
        let db = History::open(dir.path());
        let scope = current(&m).scope().unwrap();
        let id = db.clone().save(current(&m))?.unwrap();
        assert_eq!(db.entry(&scope, id)?.unwrap().through_ns, T + 15 * S);
        Ok(())
    }

    #[test]
    fn automatic_history_per_encounter() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        let worker = db.attach(&mut m)?;
        start(&mut m, 1, Tw, false);
        append(&mut m, vec![actor(), hit(0, 11, 1, 100), movement(14)]);
        worker.flush();
        let scope = current(&m).scope().unwrap();
        assert!(db.list(&scope)?.is_empty());
        append(&mut m, vec![movement(15)]);
        worker.flush();
        let id = db.list(&scope)?[0].id;
        append(&mut m, vec![hit(17, 22, 1, 50)]);
        worker.flush();
        assert_eq!(db.list(&scope)?.len(), 1);
        append(&mut m, vec![hit(18, 11, 2, 130), movement(32)]);
        worker.flush();
        let entries = db.list(&scope)?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries.iter().find(|e| e.id == id).unwrap().damage, 130);
        assert!(db.delete(&scope, id)?);
        append(&mut m, vec![hit(33, 11, 3, 190), movement(34)]);
        start(&mut m, 2, Tw, false);
        append(
            &mut m,
            vec![
                v1::Fact {
                    source_generation: 2,
                    account_id: None,
                    ..hit(0, 11, 1, 99)
                },
                v1::Fact {
                    source_generation: 2,
                    account_id: None,
                    ..movement(15)
                },
            ],
        );
        worker.flush();
        let remaining = db.list(&scope)?;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].damage, 50);
        worker.shutdown();
        Ok(())
    }

    #[test]
    fn deleted_encounter_cannot_take_its_neighbor_on_merge_or_split() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let first = db.save(current(&m))?.unwrap();
        append(&mut m, vec![hit(18, 22, 1, 10), movement(33)]);
        let second = db.save(current(&m))?.unwrap();
        let saved = db.entry(&scope, second)?.unwrap();
        assert!(db.delete(&scope, first)?);
        let mut retract = hit(34, 33, 2, 0);
        if let Some(Body::Hit(h)) = &mut retract.body {
            h.countable = false;
        }
        for change in [hit(9, 33, 1, 5), retract] {
            append(&mut m, vec![change]);
            db.save(current(&m))?;
            assert!(db.list(&scope)? == std::slice::from_ref(&saved));
        }
        Ok(())
    }

    #[test]
    fn reopening_retains_the_last_publication_until_resettlement() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let id = db.save(current(&m))?.unwrap();
        let saved = db.entry(&scope, id)?.unwrap();
        append(&mut m, vec![hit(10, 22, 1, 10)]);
        db.save(current(&m))?;
        assert!(db.entry(&scope, id)?.as_ref() == Some(&saved));
        append(&mut m, vec![movement(25)]);
        assert_eq!(db.save(current(&m))?, Some(id));
        let updated = db.entry(&scope, id)?.unwrap();
        assert_eq!(
            (updated.saved_ns, updated.damage, updated.end_ns),
            (saved.saved_ns, 130, T + 25 * S)
        );
        Ok(())
    }

    #[test]
    fn movement_clock_does_not_cross_a_late_zone_boundary_in_replay() -> Result<(), HistoryError> {
        for hit_before_zone in [false, true] {
            let dir = tempdir()?;
            let mut db = History::open(dir.path());
            let mut m = Meter::default();
            start(&mut m, 1, Tw, false);
            let zone = |time, zone_generation| {
                fact(
                    time,
                    Body::Zone(v1::Zone {
                        zone_generation,
                        ..Default::default()
                    }),
                )
            };
            let position = |time, generation| {
                fact(
                    time,
                    Body::CharacterPosition(v1::CharacterPosition {
                        zone_generation: Some(generation),
                        ..Default::default()
                    }),
                )
            };
            let cast = v1::Fact {
                ts_ns: T + S / 2,
                ..fact(0, Body::SkillCast(Default::default()))
            };
            let mut facts = vec![
                zone(0, 1),
                position(50, 1),
                cast,
                zone(1, 2),
                hit(2, 11, 1, 150),
                position(17, 2),
            ];
            if hit_before_zone {
                facts.swap(3, 4);
            }
            append(&mut m, facts);
            let scope = current(&m).scope().unwrap();
            let id = db.save(current(&m))?.unwrap();
            let saved = db.entry(&scope, id)?.unwrap();
            assert_eq!(saved.end_ns, T + 17 * S);
            assert_eq!(saved.through_ns, T + 17 * S);
            let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db);
            let mut replay = query(ReadTarget::Saved(id));
            replay.playback.playhead_ns = Some(T + 17 * S);
            assert_eq!(
                reader.query(replay).unwrap().stats.unwrap().total.dps,
                Some(10.)
            );
        }
        Ok(())
    }

    #[test]
    fn position_only_retry_after_a_failed_write() -> Result<(), HistoryError> {
        for (recover, automatic) in [(true, true), (false, true), (true, false)] {
            let dir = tempdir()?;
            let path = dir.path().join("history");
            let db = History::new(
                path.clone(),
                Arc::new(FieldRecording::load(Some(dir.path().to_owned()))),
            );
            let mut m = Meter::default();
            let worker = db.attach(&mut m)?;
            start(&mut m, 1, Tw, false);
            // A regular file blocks creation of the archive directory.
            std::fs::write(&path, [])?;
            append(&mut m, vec![actor(), hit(0, 11, 1, 100), movement(15)]);
            worker.flush();
            let scope = current(&m).scope().unwrap();
            let version = current(&m).version;
            assert!(db.writer.lock().unwrap().published.is_empty());
            if !recover {
                // A persistent error must not turn each movement into a write.
                append(&mut m, vec![movement(16)]);
                worker.flush();
            }
            std::fs::rename(&path, dir.path().join("blocker"))?;
            apply_preferences(&db.settings, automatic, false);
            append(&mut m, vec![movement(17)]);
            worker.flush();
            assert_eq!(current(&m).version, version);
            assert_eq!(db.list(&scope)?.len(), usize::from(recover && automatic));
            db.settings.set_automatic(true).unwrap();
            append(&mut m, vec![hit(18, 22, 1, 50), movement(33)]);
            worker.flush();
            assert_eq!(db.list(&scope)?.len(), if automatic { 2 } else { 1 });
        }
        Ok(())
    }

    #[test]
    fn movement_without_an_idle_deadline_cannot_fill_the_worker_queue() -> Result<(), HistoryError>
    {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let mut m = Meter::default();
        let worker = db.attach(&mut m)?;
        start(&mut m, 1, Tw, false);
        append(&mut m, vec![hit(0, 11, 1, 100)]);
        worker.flush();
        let scope = current(&m).scope().unwrap();
        for start in [0, 15] {
            let lock = db.writer.lock().unwrap();
            for t in 1..=14 {
                db.settings.set_automatic(t % 2 == 0).unwrap();
                append(&mut m, vec![movement(start + t)]);
            }
            drop(lock);
            append(
                &mut m,
                if start == 0 {
                    vec![movement(15)]
                } else {
                    vec![hit(31, 22, 1, 50), movement(46)]
                },
            );
            worker.flush();
            assert_eq!(db.list(&scope)?.len(), if start == 0 { 1 } else { 2 });
        }
        Ok(())
    }

    #[test]
    fn old_menu_cannot_export_or_delete_a_merged_encounter() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = fixture(Some(ACCOUNT), Tw);
        let first = db.save(current(&m))?.unwrap();
        append(&mut m, vec![hit(18, 22, 1, 10), movement(33)]);
        db.save(current(&m))?;
        let scope = current(&m).scope().unwrap();
        let old = db.entry(&scope, first)?.unwrap();
        append(&mut m, vec![hit(9, 33, 1, 5)]);
        db.save(current(&m))?;
        let merged = db.entry(&scope, first)?.unwrap();
        assert_ne!(merged.version, old.version);
        assert_eq!(merged.damage, 135);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db.clone());
        let auth = reader.scope().unwrap();
        assert!(!db.export(&reader, &auth, first, old.version, || panic!(
            "stale dialog"
        ))?);
        assert!(!db.delete_current(&reader, &auth, first, old.version)?);
        assert_eq!(db.list(&scope)?.len(), 1);
        assert!(db.writer.lock().unwrap().deleted.is_empty());
        assert_eq!(db.entry(&scope, first)?.unwrap().damage, 135);
        assert!(db.delete_current(&reader, &auth, first, merged.version)?);
        Ok(())
    }

    #[test]
    fn revised_boundary_merges_without_duplicate_or_resurrection() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let first = db.save(current(&m))?.unwrap();
        append(&mut m, vec![hit(18, 22, 1, 10), movement(33)]);
        db.save(current(&m))?;
        assert_eq!(db.list(&scope)?.len(), 2);
        append(&mut m, vec![hit(9, 33, 1, 5)]);
        db.save(current(&m))?;
        let merged = db.list(&scope)?;
        assert_eq!(merged.len(), 1);
        assert_eq!((merged[0].id, merged[0].damage), (first, 135));
        assert!(db.delete(&scope, first)?);
        let mut retract = hit(34, 33, 2, 0);
        if let Some(Body::Hit(h)) = &mut retract.body {
            h.countable = false;
        }
        append(&mut m, vec![retract]);
        db.save(current(&m))?;
        assert!(db.list(&scope)?.is_empty());
        Ok(())
    }

    #[test]
    fn desktop_test_modes_cannot_open_production_history() -> Result<(), HistoryError> {
        use crate::sidecar::commands::LaunchMode;
        let dir = tempdir()?;
        for mode in [
            LaunchMode::Stress,
            LaunchMode::Recording,
            LaunchMode::Unknown,
        ] {
            assert!(production_directory(mode, Some(dir.path().to_owned())).is_none());
        }
        assert_eq!(
            production_directory(LaunchMode::Live, Some(dir.path().to_owned())),
            Some(dir.path().join("history"))
        );
        Ok(())
    }

    #[test]
    fn playback_uses_receipt_clock_and_invalidates_cursor() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(
            &mut m,
            vec![
                actor(),
                hit(0, 11, 1, 100),
                hit(1, 22, 1, 10),
                movement(8),
                hit(0, 11, 2, 200),
                movement(16),
            ],
        );
        let target = ReadTarget::Saved(db.save(current(&m))?.unwrap());
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db);
        let mut q: Query = serde_json::from_value(
            serde_json::json!({"target":target,"playheadNs":(T+7*S).to_string(),"limit":1}),
        )
        .unwrap();
        let page = reader.query(q.clone()).unwrap();
        assert_eq!(page.stats.unwrap().total.damage, Some(110));
        q.cursor = Some(page.next_cursor.unwrap());
        assert_eq!(reader.query(q.clone()).unwrap().rows[0].ts_ns, T + S);
        q.playback.playhead_ns = Some(T + 8 * S);
        assert!(matches!(reader.query(q.clone()), Err(ReadError::Stale)));
        q.cursor = None;
        assert_eq!(
            reader.query(q).unwrap().stats.unwrap().total.damage,
            Some(210)
        );
        Ok(())
    }

    #[test]
    fn write_failure_preserves_live_stats() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let file = dir.path().join("unavailable");
        std::fs::write(&file, b"untouched")?;
        let mut db = History::new(
            file.clone(),
            Arc::new(FieldRecording::load(Some(dir.path().to_owned()))),
        );
        let m = fixture(Some(ACCOUNT), Tw);
        let target = ReadTarget::Session(m.current().unwrap());
        assert!(db.save(current(&m)).is_err());
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), db);
        assert_eq!(
            reader
                .query(query(target))
                .unwrap()
                .stats
                .unwrap()
                .total
                .damage,
            Some(120)
        );
        assert_eq!(std::fs::read(file)?, b"untouched");
        Ok(())
    }

    #[test]
    fn zone_and_eof_ties_are_scoped_and_replay_after_reopen() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        append(
            &mut m,
            vec![
                actor(),
                hit(0, 11, 1, 50),
                hit(5, 12, 1, 25),
                fact(
                    5,
                    Body::Zone(v1::Zone {
                        zone_generation: 1,
                        ..Default::default()
                    }),
                ),
                hit(5, 21, 1, 100),
                hit(10, 22, 1, 200),
            ],
        );
        event(
            &mut m,
            Event::CaptureEnded(v1::CaptureEnded {
                source_generation: 1,
                recording_eof_ns: Some(T + 10 * S),
            }),
        );
        m.pong(1, &v1::Status::default());
        let scope = current(&m).scope().unwrap();
        db.save(current(&m))?;
        let entries = db.list(&scope)?;
        assert_eq!(entries.len(), 2);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), History::open(dir.path()));
        for amount in [75, 300, 75] {
            let e = entries.iter().find(|e| e.damage == amount).unwrap();
            assert!(e.complete);
            let page = reader.query(query(ReadTarget::Saved(e.id))).unwrap();
            assert_eq!(page.rows.len(), 2);
            let stats = page.stats.unwrap();
            assert_eq!(stats.total.dps, Some(amount as f64 / 5.));
            assert_eq!(stats.players.is_empty(), amount == 300);
        }
        Ok(())
    }

    #[test]
    fn same_name_different_scopes() -> Result<(), HistoryError> {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let m = fixture(Some(ACCOUNT), Tw);
        let scope = current(&m).scope().unwrap();
        let id = db.save(current(&m))?.unwrap();
        let live = ReadTarget::Session(m.current().unwrap());
        let saved = ReadTarget::Saved(id);
        assert_eq!(
            serde_json::to_value(saved).unwrap(),
            serde_json::json!({"saved":id.to_string()})
        );
        let meter = Arc::new(Mutex::new(m));
        let reader = CombatReader::with_history(meter.clone(), db.clone());
        let mut q = query(live);
        q.encounter = reader.query(q.clone()).unwrap().latest_encounter;
        let live_page = reader.query(q).unwrap();
        let saved_page = reader.query(query(saved)).unwrap();
        assert_eq!(saved_page.rows, live_page.rows);
        assert_eq!(saved_page.stats, live_page.stats);
        assert_eq!(saved_page.source.target, saved);
        assert_eq!(saved_page.latest_encounter.unwrap().target, saved);
        let version = saved_page.source.version;
        assert_eq!(reader.hit(saved, 11, version).unwrap().revisions.len(), 2);
        for m in [
            fixture(Some("other"), Tw),
            fixture(Some(ACCOUNT), Jp),
            fixture(None, Tw),
        ] {
            if let Some(other) = current(&m).scope() {
                assert!(db.list(&other)?.is_empty());
                assert!(!db.delete(&other, id)?);
            }
            *meter.lock().unwrap() = m;
            assert!(matches!(
                reader.query(query(saved)),
                Err(ReadError::NotFound)
            ));
            assert!(matches!(
                reader.hit(saved, 11, version),
                Err(ReadError::NotFound)
            ));
        }
        assert_eq!(db.list(&scope)?.len(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod guild_tests;
