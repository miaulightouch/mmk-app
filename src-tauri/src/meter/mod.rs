//! Ordered public facts, independent of the lossy diagnostics queue.
//! Clone a Session under the reader lock and decode its shared chunks outside it.
use crate::history::{Identity, Notifier, Scope};
use std::collections::VecDeque;
use std::sync::Arc;

use mmk_proto::v1::{self, event};
use prost::Message;

pub mod encounters;
pub mod field_recording;
pub mod hits;
pub(crate) mod minimap;
mod observations;
pub mod query;
pub mod stats;
pub(crate) mod work;

const CHUNK: usize = 64 * 1024;
const MAX_SESSIONS: usize = 8;
// Charge the Arc, Vec and queue entry in addition to the buffer capacity.
const OVERHEAD: usize = 64;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct SourceKey {
    #[serde(with = "query::decimal")]
    pub process: u64,
    #[serde(with = "query::decimal")]
    pub source: u64,
}

#[derive(Clone, Default)]
struct MovementClock {
    zone: Option<(i64, u64)>,
    through: Option<i64>,
    // At most one timestamp per generation awaiting a matching boundary.
    pending: VecDeque<(u64, i64)>,
}

impl MovementClock {
    const MAX_PENDING: usize = 8;

    fn observe(&mut self, time: i64, generation: Option<u64>) {
        let generation = generation.filter(|&g| g != 0);
        if let Some((start, active)) = self.zone {
            if time < start {
                return;
            }
            if generation == Some(active) {
                self.through = self.through.max(Some(time));
                return;
            }
        } else {
            // Before any boundary, all scoped movement proves source progress.
            // Retain explicit evidence separately in case the zone arrives late.
            self.through = self.through.max(Some(time));
        }
        let Some(generation) = generation else { return };
        if let Some((_, latest)) = self.pending.iter_mut().find(|(g, _)| *g == generation) {
            *latest = (*latest).max(time);
            return;
        }
        // FIFO overflow can lose evidence for the oldest candidate. Never
        // infer its progress from another zone, or block a new generation.
        if self.pending.len() == Self::MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back((generation, time));
    }

    fn enter_zone(&mut self, start: i64, generation: u64) {
        if self.zone.is_some_and(|(time, _)| time > start) {
            return;
        }
        self.through = self.through.filter(|&time| {
            time >= start && self.zone.is_some_and(|(_, active)| active == generation)
        });
        self.zone = Some((start, generation));
        self.pending.retain(|&(_, time)| time >= start);
        if let Some(i) = self.pending.iter().position(|&(g, _)| g == generation) {
            let (_, time) = self.pending.remove(i).unwrap();
            self.through = self.through.max(Some(time));
        }
    }
}

// A saved file has sparse original locators. Keep one compact encoded
// buffer with offsets instead of a tree of fully decoded messages.
#[derive(Default)]
pub(crate) struct ReplayFacts {
    saved_ns: i64,
    bytes: Vec<u8>,
    offsets: Vec<(u64, usize)>,
}

impl ReplayFacts {
    pub(crate) fn push(
        &mut self,
        order: u64,
        encoded: &[u8],
    ) -> Result<(), crate::history::HistoryError> {
        if self.offsets.last().is_some_and(|&(prev, _)| prev >= order) {
            return Err(crate::history::HistoryError::Invalid);
        }
        self.offsets.push((order, self.bytes.len()));
        self.bytes.extend_from_slice(encoded);
        Ok(())
    }
    fn decode(&self, i: usize) -> v1::Fact {
        let start = self.offsets[i].1;
        let end = self.offsets.get(i + 1).map_or(self.bytes.len(), |v| v.1);
        v1::Fact::decode(&self.bytes[start..end]).expect("validated saved fact")
    }
    fn located(&self) -> impl Iterator<Item = (u64, v1::Fact)> + '_ {
        self.offsets
            .iter()
            .enumerate()
            .map(|(i, &(order, _))| (order, self.decode(i)))
    }
}

/// Verification of the version used to decode this source, independent of
/// capture completeness and of the recording's original client.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum ProtocolVersionState {
    #[default]
    Unknown,
    Verified,
    Compatible,
    ProtocolDisabled,
}

#[derive(Clone)]
pub struct Session {
    pub key: SourceKey,
    pub region: i32,
    pub protocol_version_state: ProtocolVersionState,
    awaiting_version: bool,
    pub version: u64,
    pub ended: bool,
    pub incomplete: bool,
    final_sample: bool,
    ambiguous: bool,
    accepts_recording_eof: bool,
    recording_eof_ns: Option<i64>,
    fact_through: Option<i64>,
    movement: MovementClock,
    pending_idle_ns: Option<i64>,
    bytes: usize,
    chunks: VecDeque<Arc<Vec<u8>>>,
    identity: Identity,
    history_start: u64,
    observations: observations::Observations,
    has_hit: bool,
    timed: bool,
    archive: Option<Arc<ReplayFacts>>,
}

impl Session {
    pub(crate) fn scope(&self) -> Option<Scope> {
        self.identity.scope()
    }

    pub(crate) fn identity_visit(&self) -> Option<u64> {
        self.identity.visit
    }

    pub(crate) fn history_through(&self) -> Option<i64> {
        if self.identity.visit.is_some() {
            self.identity.through
        } else {
            self.observed_through()
        }
    }

    pub(crate) fn history_allows(&self, order: u64, f: &v1::Fact) -> bool {
        self.identity.visit.is_none_or(|z| {
            order >= self.history_start && f.source_zone == Some(z) && self.identity.matches(f)
        })
    }

    fn observe_identity(&mut self, fact: &v1::Fact) {
        let confirmed = self.identity.is_confirmed();
        self.identity.observe(fact);
        if !confirmed && self.identity.is_confirmed() && self.identity.visit.is_some() {
            // Exclude every earlier receipt, even when timestamps tie or run
            // backwards. The confirmation itself may start a new chunk.
            self.history_start = self.chunks.back().map_or(0, |tail| {
                ((self.chunks.len() as u64 - 1) << 32) | tail.len() as u64
            });
        }
    }

    pub(crate) fn replay(
        entry: &crate::history::Entry,
        region: i32,
        progress: Option<i64>,
        ended: bool,
        mut facts: ReplayFacts,
    ) -> Self {
        facts.saved_ns = entry.saved_ns;
        Self {
            key: entry.source,
            region,
            protocol_version_state: entry.protocol_version_state,
            awaiting_version: false,
            version: entry.version,
            ended,
            incomplete: false,
            final_sample: entry.complete,
            ambiguous: false,
            accepts_recording_eof: false,
            recording_eof_ns: (ended && entry.eof).then_some(entry.end_ns),
            fact_through: progress,
            movement: Default::default(),
            pending_idle_ns: None,
            bytes: 0,
            chunks: Default::default(),
            history_start: 0,
            identity: Identity::default(),
            observations: Default::default(),
            has_hit: false,
            timed: false,
            archive: Some(Arc::new(facts)),
        }
    }

    /// Neither complete nor incomplete means the final counters are unknown.
    pub fn complete(&self) -> bool {
        self.final_sample && !self.ambiguous && !self.incomplete
    }

    pub fn facts(&self) -> impl Iterator<Item = v1::Fact> + '_ {
        self.located().map(|(_, fact)| fact)
    }

    // Chunk and byte offset together give an ordered, snapshot-local locator.
    fn located(&self) -> impl Iterator<Item = (u64, v1::Fact)> + '_ {
        self.timed_facts()
            .map(|(order, _, fact)| (order, fact))
            .chain(self.archive.iter().flat_map(|facts| facts.located()))
    }

    // A correction can carry an old event time. Keep the observed source
    // clock when received (including movement), charged to the same budget.
    pub(crate) fn timed_facts(&self) -> impl Iterator<Item = (u64, i64, v1::Fact)> + '_ {
        self.chunks
            .iter()
            .enumerate()
            .flat_map(move |(index, chunk)| {
                let mut bytes = chunk.as_slice();
                std::iter::from_fn(move || {
                    (!bytes.is_empty()).then(|| {
                        let clock = self.timed.then(|| {
                            let (head, tail) = bytes.split_at(8);
                            bytes = tail;
                            i64::from_le_bytes(head.try_into().unwrap())
                        });
                        let location = ((index as u64) << 32) | (chunk.len() - bytes.len()) as u64;
                        let fact = v1::Fact::decode_length_delimited(&mut bytes)
                            .expect("meter encoded a whole fact");
                        (location, clock.unwrap_or(fact.ts_ns), fact)
                    })
                })
            })
    }

    pub(crate) fn fact_at(&self, location: u64) -> v1::Fact {
        if let Some(archive) = &self.archive {
            let i = archive
                .offsets
                .binary_search_by_key(&location, |v| v.0)
                .expect("locator from the same archive");
            return archive.decode(i);
        }
        let chunk = &self.chunks[(location >> 32) as usize];
        v1::Fact::decode_length_delimited(&chunk[location as u32 as usize..])
            .expect("location from the same snapshot")
    }

    // Position payloads stay outside the combat snapshot. An already published
    // query only changes once, when this source clock reaches its idle deadline.
    fn position(&mut self, fact: &v1::Fact, generation: Option<u64>) {
        if self.region == fact.region
            && matches!(
                v1::Region::try_from(fact.region),
                Ok(v1::Region::Tw | v1::Region::Jp)
            )
        {
            self.movement.observe(fact.ts_ns, generation);
        }
    }

    pub(crate) fn observed_through(&self) -> Option<i64> {
        self.fact_through
            .max(self.movement.through)
            .max(self.recording_eof_ns)
    }

    fn finish(&mut self, recording_eof_ns: Option<i64>) {
        if self.accepts_recording_eof && !self.incomplete {
            self.recording_eof_ns = recording_eof_ns
                .filter(|&time| self.observed_through().is_none_or(|known| time >= known));
        }
        self.ended = true;
        self.version += 1;
    }

    fn invalidate_settled(&mut self) -> bool {
        if let Some(deadline) = self.pending_idle_ns
            && self.movement.through.is_some_and(|time| time >= deadline)
        {
            self.pending_idle_ns = None;
            self.version += 1;
            return true;
        }
        false
    }

    fn mark_loss(&mut self) {
        if !self.incomplete {
            self.incomplete = true;
            self.recording_eof_ns = None;
            self.pending_idle_ns = None;
            self.version += 1;
        }
    }

    fn append(&mut self, fact: &v1::Fact, budget: usize) {
        let len = fact.encoded_len();
        let clock = self
            .timed
            .then(|| self.history_through().unwrap_or(fact.ts_ns).max(fact.ts_ns));
        let needed =
            usize::from(self.timed) * 8 + len + prost::encoding::encoded_len_varint(len as u64);
        if needed + OVERHEAD > budget {
            self.mark_loss();
            return;
        }
        // Each chunk starts on a fact boundary. Large facts get their own.
        if self
            .chunks
            .back()
            .is_none_or(|buf| buf.capacity() - buf.len() < needed)
        {
            let buf = Vec::with_capacity(CHUNK.max(needed).min(budget - OVERHEAD));
            self.bytes += buf.capacity() + OVERHEAD;
            self.chunks.push_back(Arc::new(buf));
        }
        let tail = self.chunks.back_mut().unwrap();
        // A reader holding a snapshot should not waste the free tail space.
        // Only the last partial chunk can require a copy, at most 64 KiB.
        if Arc::get_mut(tail).is_none() {
            let mut copy = Vec::with_capacity(tail.capacity());
            copy.extend_from_slice(tail);
            *tail = Arc::new(copy);
        }
        let buffer = Arc::get_mut(tail).unwrap();
        if let Some(time) = clock {
            buffer.extend_from_slice(&time.to_le_bytes());
        }
        fact.encode_length_delimited(buffer)
            .expect("growable buffer");
        while self.bytes > budget {
            let chunk = self.chunks.pop_front().unwrap();
            self.bytes -= chunk.capacity() + OVERHEAD;
            self.history_start = self.history_start.saturating_sub(1 << 32);
            self.mark_loss();
        }
    }
}

pub struct Meter {
    minimap: minimap::Map,
    work: work::Work,
    guild: Identity,
    pub observed: bool,
    pub(crate) history: Option<Notifier>,
    formal: bool,
    recording: bool,
    sessions: VecDeque<Session>,
    budget: usize,
    closed_through: u64,
    current: Option<SourceKey>,
    region: i32,
    counts: [u64; 2],
    pcap_dropped: u64,
    stream_loss: [u64; 2],
    counts_process: u64,
    waiting_for_start: bool,
    // Only the first tagged source after an acknowledged recording configure
    // may report EOF. A reset or stop can arrive before that first start.
    pending_recording: Option<u64>,
    // A boundary without a final sample can straddle two sources.
    shared_interval: bool,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            observed: false,
            minimap: Default::default(),
            work: Default::default(),
            guild: Default::default(),
            history: None,
            formal: false,
            recording: false,
            sessions: VecDeque::new(),
            // Keep recent sessions within one shared budget. Evict old
            // sessions first, then truncate a long run with explicit loss.
            budget: 256 * 1024 * 1024,
            closed_through: 0,
            current: None,
            region: 0,
            counts: [0; 2],
            pcap_dropped: 0,
            stream_loss: [0; 2],
            counts_process: 0,
            waiting_for_start: false,
            pending_recording: None,
            shared_interval: false,
        }
    }
}

impl Meter {
    pub(crate) fn guild_scope(&self, key: SourceKey, visit: u64) -> Option<Scope> {
        if self.current != Some(key) || self.session(key)?.ended {
            return None;
        }
        self.guild.guild_scope(visit)
    }

    pub(crate) fn reminders(&mut self) -> &mut work::Work { &mut self.work }

    pub fn current(&self) -> Option<SourceKey> {
        self.current
    }

    pub fn session(&self, key: SourceKey) -> Option<&Session> {
        self.sessions.iter().find(|s| s.key == key)
    }

    fn active(&mut self, key: SourceKey) -> Option<&mut Session> {
        self.sessions
            .back_mut()
            .filter(|s| s.key == key && !s.ended)
    }

    fn cancel_pending_recording(&mut self, process: u64) {
        if self.pending_recording == Some(process) {
            self.pending_recording = None;
        }
    }

    pub fn stop(&mut self, key: SourceKey) {
        self.cancel_pending_recording(key.process);
        if let Some(s) = self.active(key) {
            s.finish(None);
            self.work.start(None);
            self.minimap = Default::default();
        }
    }

    pub fn lost(&mut self, key: SourceKey) {
        if let Some(s) = self.active(key) {
            s.mark_loss();
            self.guild.invalidate_guild();
            self.work.invalidate();
            self.minimap = Default::default();
        }
    }

    pub(crate) fn process_ended(&mut self, process: u64) {
        self.closed_through = self.closed_through.max(process);
        if let Some(key) = self.current.filter(|key| key.process == process) {
            self.stop(key);
        }
        self.formal = false;
        self.region = 0;
        self.waiting_for_start = false;
        self.pending_recording = None;
        self.shared_interval = false;
    }

    // History fixtures require a saveable live scope plus a deterministic end clock.
    #[cfg(test)]
    pub(crate) fn allow_fixture_eof(&mut self, process: u64) {
        assert!(!self.recording);
        self.pending_recording = Some(process);
    }

    pub(crate) fn configured(&mut self, process: u64, cfg: &v1::Configure) {
        if let Some(key) = self.current.take() {
            self.stop(key);
        }
        // Consecutive Configures without a start can include an untagged run.
        self.shared_interval |= self.waiting_for_start;
        self.waiting_for_start = true;
        self.formal = matches!(
            cfg.source,
            Some(v1::configure::Source::Recording(_) | v1::configure::Source::Live(_))
        );
        self.recording = matches!(cfg.source, Some(v1::configure::Source::Recording(_)));
        self.region = cfg.client.as_ref().map_or(0, |client| client.region);
        self.pending_recording =
            matches!(cfg.source, Some(v1::configure::Source::Recording(_))).then_some(process);
    }

    fn start(&mut self, key: SourceKey, live: bool) {
        if key.source == 0 || self.sessions.back().is_some_and(|s| s.key >= key) {
            return;
        }
        if let Some(old) = self.current {
            self.stop(old);
        }
        let previous = self
            .sessions
            .back()
            .filter(|s| s.key.process == key.process);
        self.shared_interval |= previous.is_some_and(|s| !s.final_sample);
        self.waiting_for_start = false;
        if self.counts_process != key.process {
            self.counts_process = key.process;
            self.counts = [0; 2];
            self.pcap_dropped = 0;
            self.stream_loss = [0; 2];
        }
        self.current = Some(key);
        self.guild = Identity::new(self.formal && !self.recording, self.region);
        self.work.start((self.formal && !self.recording).then_some(key));
        if live { self.work.restock_live(self.region); }
        if self.sessions.len() == MAX_SESSIONS {
            self.sessions.pop_front();
        }
        self.sessions.push_back(Session {
            key,
            region: self.region,
            protocol_version_state: ProtocolVersionState::Unknown,
            awaiting_version: self.formal,
            version: 1,
            ended: false,
            incomplete: false,
            final_sample: false,
            ambiguous: false,
            accepts_recording_eof: self.pending_recording.take() == Some(key.process),
            recording_eof_ns: None,
            fact_through: None,
            movement: MovementClock::default(),
            pending_idle_ns: None,
            bytes: 0,
            chunks: VecDeque::new(),
            history_start: 0,
            identity: Identity::new(self.formal && !self.recording, self.region),
            timed: self.formal,
            observations: Default::default(),
            has_hit: false,
            archive: None,
        });
    }

    pub fn observe(&mut self, process: u64, ev: &v1::Event) {
        self.observe_for_forwarding(process, ev);
    }

    /// Return false for stale version reports so diagnostics cannot forward them.
    pub(crate) fn observe_for_forwarding(&mut self, process: u64, ev: &v1::Event) -> bool {
        if process <= self.closed_through {
            return false;
        }
        match &ev.body {
            Some(event::Body::SourceStarted(start)) => self.start(SourceKey {
                process,
                source: start.source_generation,
            }, start.live_capture == Some(true)),
            Some(event::Body::Version(status)) => {
                let key = SourceKey {
                    process,
                    source: status.source_generation,
                };
                let Some(s) = self.active(key).filter(|s| s.awaiting_version) else {
                    return false;
                };
                s.protocol_version_state = match status.state() {
                    v1::VersionState::Verified => ProtocolVersionState::Verified,
                    v1::VersionState::Compatible => ProtocolVersionState::Compatible,
                    v1::VersionState::ProtocolDisabled => ProtocolVersionState::ProtocolDisabled,
                    v1::VersionState::Unspecified => return false,
                };
                s.awaiting_version = false;
                s.version += 1;
            }
            Some(event::Body::CaptureEnded(end)) => {
                let key = SourceKey {
                    process,
                    source: end.source_generation,
                };
                if let Some(s) = self.active(key) {
                    s.finish(end.recording_eof_ns);
                    self.work.start(None);
                    self.minimap = Default::default();
                    self.notify();
                }
            }
            Some(event::Body::CoreReset(_)) => {
                self.cancel_pending_recording(process);
                if let Some(key) = self.current.filter(|k| k.process == process)
                    && let Some(s) = self.active(key)
                {
                    s.accepts_recording_eof = false;
                    self.guild.invalidate_guild();
                    self.work.invalidate();
                    self.minimap = Default::default();
                }
            }
            Some(event::Body::Facts(batch)) => {
                let Some(key) = self.current.filter(|k| k.process == process) else {
                    return true;
                };
                let self_observed = self.observed;
                let budget = self.budget;
                let Some(s) = self.sessions.back_mut().filter(|s| s.key == key && !s.ended) else {
                    return true;
                };
                let mut changed = false;
                self.work.restock_batch();
                for (index, fact) in batch.facts.iter().enumerate() {
                    if fact.source_generation != key.source {
                        continue;
                    }
                    s.awaiting_version = false;
                    if s.protocol_version_state != ProtocolVersionState::ProtocolDisabled {
                        if let Some(message) = self.guild.observe_guild(fact)
                            && let Some(writer) = &self.history
                        {
                            writer.guild(message);
                        }
                        self.work.observe(fact, s.region, index as u32);
                        if self.formal && !self.recording {
                            self.minimap.observe(fact, s.region);
                        }
                    }
                    if matches!(fact.body, Some(v1::fact::Body::Inventory(_) | v1::fact::Body::MapSighting(_) | v1::fact::Body::VisibleTitles(_))) {
                        continue;
                    }
                    let projected;
                    let fact = if self_observed {
                        projected = s.observations.project(fact);
                        let Some(ref row) = projected else { continue };
                        row
                    } else {
                        fact
                    };
                    // Give the worker the last trusted prefix before the boundary
                    // can revoke its identity or advance either clock. Positions
                    // alone use the worker's idle deadline, just like a batch end.
                    if let Some(notifier) = &self.history
                        && s.has_hit
                        && s.identity.ends_confirmed_visit(fact)
                    {
                        if changed {
                            s.version += 1;
                        }
                        notifier.schedule(s);
                    }
                    s.observe_identity(fact);
                    s.has_hit |= matches!(fact.body, Some(v1::fact::Body::Hit(_)));
                    if let Some(v1::fact::Body::CharacterPosition(position)) = &fact.body {
                        s.position(fact, position.zone_generation);
                        continue;
                    }
                    if s.region == 0 {
                        s.region = fact.region;
                    }
                    if let Some(v1::fact::Body::Zone(zone)) = &fact.body
                        && s.region == fact.region
                    {
                        s.movement.enter_zone(fact.ts_ns, zone.zone_generation);
                    }
                    s.fact_through = s.fact_through.max(Some(fact.ts_ns));
                    s.append(fact, budget);
                    changed = true;
                }
                if !changed {
                    s.invalidate_settled();
                } else {
                    s.pending_idle_ns = None;
                    s.version += 1;
                    let mut total: usize = self.sessions.iter().map(|s| s.bytes).sum();
                    while total > budget {
                        total -= self.sessions.pop_front().unwrap().bytes;
                    }
                }
            }
            _ => {}
        }
        if matches!(ev.body, Some(event::Body::Facts(_))) {
            self.notify();
        }
        true
    }

    fn notify(&self) {
        if let Some(notifier) = &self.history
            && let Some(s) = self.sessions.back()
            && s.has_hit
            && s.scope().is_some()
        {
            notifier.schedule(s);
        }
    }

    /// Called in reader order, only for pings issued after the last boundary.
    pub(crate) fn pong(&mut self, process: u64, status: &v1::Status) {
        if process <= self.closed_through {
            return;
        }
        if process < self.counts_process {
            return;
        }
        let failed = status.state == v1::CaptureState::Error as i32 || !status.error.is_empty();
        if failed {
            self.cancel_pending_recording(process);
        }
        if self.current.is_none_or(|k| k.process != process) {
            // Establish a baseline even for idle or generation-zero traffic.
            self.counts_process = process;
            self.counts = [status.facts_dropped, status.pending_dropped];
            self.pcap_dropped = status.pcap_dropped;
            self.stream_loss = [status.gaps, status.resyncs];
            return;
        }
        let s = self.sessions.back_mut().unwrap();
        if s.final_sample {
            return;
        }
        if failed {
            s.accepts_recording_eof = false;
            s.recording_eof_ns = None;
        }
        let next = [status.facts_dropped, status.pending_dropped];
        let interrupted =
            failed || status.state() != v1::CaptureState::Running || self.counts != next;
        // Match the character view's loss boundary, including capture-side drops.
        if interrupted || self.pcap_dropped != status.pcap_dropped {
            self.guild.invalidate_guild();
        }
        let stream_loss = [status.gaps, status.resyncs];
        if interrupted || status.pcap_dropped > self.pcap_dropped {
            self.work.invalidate();
        } else if self.stream_loss != stream_loss {
            self.work.restock_lost();
        }
        self.stream_loss = stream_loss;
        self.pcap_dropped = status.pcap_dropped;
        if interrupted {
            self.minimap = Default::default();
        }
        if self.counts != next {
            if self.shared_interval || next[0] < self.counts[0] || next[1] < self.counts[1] {
                s.ambiguous = true;
            } else {
                s.mark_loss();
            }
        }
        self.counts = next;
        self.shared_interval = false;
        if s.ended {
            s.final_sample = true;
            s.version += 1;
            self.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use v1::event::Body;

    fn event(body: Body) -> v1::Event {
        v1::Event { body: Some(body) }
    }
    fn start(source_generation: u64) -> v1::Event {
        event(Body::SourceStarted(v1::SourceStarted { source_generation, live_capture: None }))
    }
    fn end(source_generation: u64) -> v1::Event {
        event(Body::CaptureEnded(v1::CaptureEnded {
            source_generation,
            recording_eof_ns: None,
        }))
    }
    fn facts(generations: &[u64], ts_ns: i64) -> v1::Event {
        event(Body::Facts(v1::FactBatch {
            facts: generations
                .iter()
                .map(|&source_generation| v1::Fact {
                    ts_ns,
                    source_generation,
                    region: v1::Region::Tw as i32,
                    body: Some(v1::fact::Body::SkillCast(Default::default())),
                    ..Default::default()
                })
                .collect(),
        }))
    }

    #[test]
    fn recording_is_not_a_history_source() {
        let mut meter = Meter::default();
        meter.configured(
            1,
            &v1::Configure {
                source: Some(v1::configure::Source::Recording(Default::default())),
                ..Default::default()
            },
        );
        meter.observe(1, &start(1));
        let mut fact = v1::Fact {
            source_generation: 1,
            region: 1,
            account_id: Some("fixture".into()),
            ..Default::default()
        };
        fact.body = Some(v1::fact::Body::Entity(Default::default()));
        meter
            .active(meter.current().unwrap())
            .unwrap()
            .identity
            .observe(&fact);
        assert!(
            meter
                .session(meter.current().unwrap())
                .unwrap()
                .scope()
                .is_none()
        );
    }

    #[test]
    fn evicting_the_confirmation_cannot_make_the_remaining_hit_saveable() {
        use v1::fact::Body as Fact;
        let mut meter = Meter {
            budget: 512,
            ..Default::default()
        };
        meter.configured(
            1,
            &v1::Configure {
                source: Some(v1::configure::Source::Live(Default::default())),
                ..Default::default()
            },
        );
        meter.observe(1, &start(1));
        let player = Fact::Entity(v1::Entity {
            instance_id: 7,
            character_id: Some("7".into()),
            action: v1::EntityAction::Upsert.into(),
            kind: v1::EntityKind::Player.into(),
            is_local: Some(true),
            ..Default::default()
        });
        let row = |ts_ns, body, confirmed: bool| v1::Fact {
            ts_ns,
            source_generation: 1,
            region: v1::Region::Tw.into(),
            source_zone: Some(1),
            account_id: confirmed.then(|| "first".into()),
            body: Some(body),
            ..Default::default()
        };
        let mut batch = vec![
            row(
                1,
                Fact::Zone(v1::Zone {
                    zone_generation: 1,
                    zone_id: Some(2),
                    field_channel: false,
                }),
                false,
            ),
            row(2, player.clone(), false),
            row(2, player, true),
        ];
        batch.extend(vec![row(3, Fact::SkillCast(Default::default()), true); 40]);
        batch.push(row(
            4,
            Fact::Hit(v1::Hit {
                hit_id: 1,
                revision: 1,
                damage: Some(25),
                countable: true,
                ..Default::default()
            }),
            true,
        ));
        batch.push(row(
            16_000_000_004,
            Fact::CharacterPosition(v1::CharacterPosition {
                zone_generation: Some(1),
                ..Default::default()
            }),
            true,
        ));
        meter.observe(1, &event(Body::Facts(v1::FactBatch { facts: batch })));
        let session = meter.session(meter.current().unwrap()).unwrap();
        assert!(session.scope().is_some() && session.incomplete);
        assert!(
            !session
                .facts()
                .any(|f| matches!(f.body, Some(Fact::Entity(_))))
        );
        assert!(
            session
                .facts()
                .any(|f| matches!(f.body, Some(Fact::Hit(_))))
        );
        let dir = tempfile::tempdir().unwrap();
        let settings = field_recording::FieldRecording::load(Some(dir.path().to_owned()));
        assert_eq!(settings.automatic(), Ok(true));
        let mut db = crate::history::History::new(dir.path().to_owned(), Arc::new(settings));
        assert!(db.save(session).unwrap().is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn conflicting_history_identity_survives_chunk_eviction() {
        let mut meter = Meter {
            budget: 128,
            ..Default::default()
        };
        meter.configured(
            1,
            &v1::Configure {
                source: Some(v1::configure::Source::Live(Default::default())),
                ..Default::default()
            },
        );
        meter.observe(1, &start(1));
        for account in ["first", "other", "other", "other"] {
            let mut sample = facts(&[1], 1);
            if let Some(Body::Facts(batch)) = &mut sample.body {
                batch.facts[0].account_id = Some(account.into());
            }
            meter.observe(1, &sample);
        }
        let s = meter.session(meter.current().unwrap()).unwrap();
        assert!(s.incomplete);
        assert!(s.facts().all(|f| f.account_id.as_deref() == Some("other")));
        assert!(s.scope().is_none());
    }

    #[test]
    fn decode_version_only_applies_to_its_open_formal_source_before_facts() {
        use v1::VersionState::*;
        let mut m = Meter::default();
        let config = v1::Configure {
            source: Some(v1::configure::Source::Live(Default::default())),
            ..Default::default()
        };
        let report = |source_generation, state: v1::VersionState| {
            event(Body::Version(v1::VersionStatus {
                source_generation,
                state: state.into(),
                ..Default::default()
            }))
        };
        let summary = |m: &Meter| {
            let session = m.session(m.current().unwrap()).unwrap();
            let row = serde_json::to_value(query::SourceSummary::from(session)).unwrap();
            (
                row["protocolVersionState"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                session.version,
            )
        };
        m.configured(1, &config);
        m.observe(1, &start(1));
        m.observe(1, &report(1, Verified));
        assert_eq!(summary(&m), ("verified".into(), 2));
        m.observe(1, &start(2));
        for old in [0, 1, 3] {
            m.observe(1, &report(old, Verified));
        }
        m.observe(1, &report(2, Unspecified));
        m.observe(1, &facts(&[1], 42));
        assert_eq!(summary(&m), ("unknown".into(), 1));
        m.observe(1, &report(2, Compatible));
        m.observe(1, &report(2, Verified));
        assert_eq!(summary(&m), ("compatible".into(), 2));
        m.observe(1, &start(3));
        m.observe(1, &end(3));
        m.observe(1, &report(3, Verified));
        assert_eq!(summary(&m).0, "unknown");
        m.observe(1, &start(4));
        m.observe(1, &facts(&[4], 44));
        m.observe(1, &report(4, Verified));
        assert_eq!(summary(&m).0, "unknown");
        m.process_ended(1);
        m.configured(2, &config);
        m.observe(2, &start(1));
        m.observe(1, &report(1, Verified));
        m.observe(2, &report(1, ProtocolDisabled));
        assert_eq!(summary(&m), ("protocolDisabled".into(), 2));
        m.configured(
            2,
            &v1::Configure {
                source: Some(v1::configure::Source::Synthetic(Default::default())),
                ..Default::default()
            },
        );
        m.observe(2, &start(2));
        m.observe(2, &report(2, Verified));
        assert_eq!(summary(&m).0, "unknown");
    }

    #[test]
    fn meter_rejects_stale_end_after_restart() {
        let mut meter = Meter::default();
        meter.observe(1, &start(0));
        assert_eq!(meter.current(), None);
        meter.observe(1, &start(1));
        let first = meter.current().unwrap();
        meter.observe(1, &facts(&[1], 10));
        meter.observe(1, &start(2));
        meter.observe(1, &facts(&[1, 0, 2], 11));
        meter.observe(1, &end(1));
        meter.stop(first);
        let second = meter.current().unwrap();
        assert_eq!(
            second,
            SourceKey {
                process: 1,
                source: 2
            }
        );
        assert!(!meter.session(second).unwrap().ended);
        assert_eq!(meter.session(second).unwrap().facts().count(), 1);
        meter.process_ended(1);
        meter.observe(1, &start(3));
        assert_eq!(meter.current(), Some(second));
        assert!(meter.session(second).unwrap().ended);
        meter.observe(2, &start(1));
        let new_key = SourceKey {
            process: 2,
            source: 1,
        };
        meter.observe(2, &facts(&[1], 12));
        meter.observe(1, &start(4));
        meter.observe(1, &facts(&[1], 13));
        meter.observe(1, &end(1));
        meter.observe(2, &end(0));
        meter.observe(2, &start(1));
        meter.stop(second);
        meter.lost(first);
        assert_eq!(meter.current(), Some(new_key));
        let current = meter.session(new_key).unwrap();
        assert!(!current.ended);
        assert!(!current.incomplete);
        assert_eq!(current.region, v1::Region::Tw as i32);
        assert_eq!(current.facts().map(|f| f.ts_ns).collect::<Vec<_>>(), [12]);
        meter.observe(2, &end(1));
        meter.observe(2, &facts(&[1], 14));
        assert_eq!(meter.session(new_key).unwrap().facts().count(), 1);
    }

    #[test]
    fn meter_readers_do_not_force_early_eviction() {
        let mut meter = Meter {
            budget: 1024,
            ..Default::default()
        };
        meter.observe(1, &start(1));
        let key = meter.current().unwrap();
        meter.observe(1, &facts(&[1], 1));
        let snapshot = meter.session(key).unwrap().clone();
        meter.observe(1, &facts(&[1], 2));
        assert_eq!(snapshot.facts().count(), 1);
        let live = meter.session(key).unwrap();
        assert!(!live.incomplete);
        assert_eq!(live.facts().count(), 2);
    }

    #[test]
    fn meter_bounds_live_memory_and_preserves_snapshots() {
        let mut meter = Meter {
            budget: 76,
            ..Default::default()
        };
        meter.observe(1, &start(1));
        let key = meter.current().unwrap();
        meter.observe(1, &facts(&[1], 1));
        let before = meter.session(key).unwrap().clone();
        meter.observe(1, &facts(&[1], 2));
        let current = meter.session(key).unwrap();
        assert!(current.incomplete);
        assert!(before.version < current.version);
        assert_eq!(before.facts().next().unwrap().ts_ns, 1);
        assert_eq!(current.facts().map(|f| f.ts_ns).collect::<Vec<_>>(), [2]);
        meter.observe(1, &start(2));
        meter.observe(1, &facts(&[2], 3));
        assert!(meter.session(key).is_none());
        assert!(!meter.session(meter.current().unwrap()).unwrap().incomplete);
    }

    #[test]
    fn meter_does_not_assign_untagged_loss_to_the_next_source() {
        let mut meter = Meter::default();
        meter.configured(1, &v1::Configure::default());
        meter.pong(
            1,
            &v1::Status {
                facts_dropped: 5,
                ..Default::default()
            },
        );
        meter.configured(1, &v1::Configure::default());
        meter.observe(1, &start(1));
        meter.observe(1, &end(1));
        meter.pong(
            1,
            &v1::Status {
                facts_dropped: 5,
                ..Default::default()
            },
        );
        let key = meter.current().unwrap();
        assert!(meter.session(key).unwrap().complete());
    }

    #[test]
    fn meter_requires_attributable_final_status() {
        let mut meter = Meter::default();
        meter.observe(1, &start(1));
        let first = meter.current().unwrap();
        meter.observe(1, &end(1));
        meter.observe(1, &start(2));
        let second = meter.current().unwrap();
        let mut status = v1::Status {
            facts_dropped: 3,
            ..Default::default()
        };
        meter.pong(1, &status);
        assert!(!meter.session(first).unwrap().complete());
        assert!(!meter.session(second).unwrap().incomplete);
        status.pending_dropped = 1;
        meter.pong(1, &status);
        assert!(meter.session(second).unwrap().incomplete);
        meter.stop(second);
        meter.pong(1, &status);
        meter.observe(1, &start(3));
        let third = meter.current().unwrap();
        meter.stop(third);
        meter.pong(1, &status);
        assert!(meter.session(third).unwrap().complete());
        meter.observe(1, &start(4));
        let fourth = meter.current().unwrap();
        status.facts_dropped += 1;
        meter.pong(1, &status);
        assert!(meter.session(fourth).unwrap().incomplete);
    }

    #[test]
    fn meter_crosses_a_full_chunk_without_losing_order() {
        let mut meter = Meter::default();
        meter.observe(1, &start(1));
        let key = meter.current().unwrap();
        for t in 1..=8192 {
            meter.observe(1, &facts(&[1], t));
        }
        let current = meter.session(key).unwrap();
        assert_eq!(current.chunks.len(), 2);
        assert!(current.chunks.iter().all(|c| c.capacity() == 65536));
        assert!(current.facts().map(|f| f.ts_ns).eq(1..=8192));
        assert!(!current.incomplete);
    }

    #[test]
    fn meter_evicts_the_oldest_source_on_the_ninth_start() {
        let mut meter = Meter::default();
        for source in 1..=9 {
            meter.observe(1, &start(source));
        }
        assert!(
            meter
                .session(SourceKey {
                    process: 1,
                    source: 1
                })
                .is_none()
        );
        for source in 2..=9 {
            assert_eq!(
                meter
                    .session(SourceKey { process: 1, source })
                    .unwrap()
                    .ended,
                source != 9
            );
        }
    }

    #[test]
    fn meter_shared_budget_evicts_old_sources_before_live_facts() {
        let mut meter = Meter {
            budget: 2 * (65536 + OVERHEAD),
            ..Default::default()
        };
        let key = |source| SourceKey { process: 1, source };
        for source in 1..=3 {
            meter.observe(1, &start(source));
            meter.observe(1, &facts(&[source], 1));
        }
        assert!(meter.session(key(1)).is_none());
        assert!(meter.session(key(2)).unwrap().ended);
        meter.observe(1, &facts(&[3; 8192], 2));
        assert!(meter.session(key(2)).is_none());
        let current = meter.session(key(3)).unwrap();
        assert!(!current.incomplete);
        assert_eq!(current.facts().count(), 8193);
    }

    #[test]
    fn meter_accepts_facts_larger_than_a_chunk() {
        let mut meter = Meter::default();
        meter.observe(1, &start(1));
        let key = meter.current().unwrap();
        let mut big = facts(&[1], 1);
        if let Some(Body::Facts(batch)) = &mut big.body {
            batch.facts[0].account_id = Some("a".repeat(100_000));
        }
        meter.observe(1, &big);
        meter.observe(1, &facts(&[1], 2));
        assert_eq!(
            meter
                .session(key)
                .unwrap()
                .facts()
                .map(|f| f.ts_ns)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        let mut meter = Meter {
            budget: 200,
            ..Default::default()
        };
        meter.observe(1, &start(1));
        meter.observe(1, &big);
        meter.observe(1, &facts(&[1], 3));
        let session = meter.session(key).unwrap();
        assert!(session.incomplete);
        assert_eq!(session.facts().last().unwrap().ts_ns, 3);
    }

    #[test]
    #[ignore = "large synthetic retention measurement"]
    fn meter_large_stream() {
        let mut meter = Meter::default();
        meter.observe(1, &start(1));
        let key = meter.current().unwrap();
        let mut batch = facts(&[1; 1000], 9_007_199_254_740_993);
        if let Some(Body::Facts(b)) = &mut batch.body {
            for (i, fact) in b.facts.iter_mut().enumerate() {
                fact.account_id = Some("synthetic-account".to_string());
                fact.body = Some(v1::fact::Body::SkillCast(v1::SkillCast {
                    caster_instance_id: 1 << 40,
                    skill_id: i as u64,
                    target_instance_id: Some(1 << 41),
                }));
            }
        }
        for _ in 0..2980 {
            meter.observe(1, &batch);
        }
        let session = meter.session(key).unwrap();
        eprintln!("retention budget used: {} bytes", session.bytes);
        assert!(!session.incomplete);
        assert_eq!(session.facts().count(), 2_980_000);
    }
}

#[cfg(test)]
fn replay_meter(region: i32) -> (Meter, usize) {
    use std::process::{Command, Stdio};
    use v1::{configure, envelope, event, request};
    let mut child = Command::new(std::env::var_os("MMK_TEST_CORE").unwrap())
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = v1::Configure {
        source: Some(configure::Source::Recording(v1::RecordingSource {
            path: std::env::var("MMK_TEST_CAPTURE").unwrap(),
            pace: 1,
        })),
        client: Some(v1::Client {
            region,
            root: std::env::var("MMK_TEST_ROOT").unwrap(),
        }),
        support: vec![],
        data_dir: tmp.path().to_string_lossy().into_owned(),
    };
    let mut m = Meter::default();
    m.observed = true;
    m.configured(1, &cfg);
    let send = |input: &mut std::process::ChildStdin, id, body| {
        mmk_proto::write_frame(
            input,
            &v1::Envelope {
                body: Some(envelope::Body::Request(v1::Request {
                    id,
                    body: Some(body),
                })),
            },
        )
        .unwrap()
    };
    send(&mut input, 1, request::Body::Configure(cfg));
    let mut timed_work = 0;
    let mut mission_resets = [0usize; 2];
    let mut quest_deadlines = 0;
    while let Some(env) = mmk_proto::read_frame(&mut output).unwrap() {
        match env.body {
            Some(envelope::Body::Event(ev)) => {
                m.observe(1, &ev);
                if let Some(event::Body::Facts(batch)) = &ev.body {
                    for f in &batch.facts {
                        if let Some(v1::fact::Body::Inventory(i)) = &f.body {
                            assert!(!i.live_capture);
                            use v1::quest_update::Change;
                            let changed = match i.quest_update.as_ref().and_then(|u| u.change.as_ref()) {
                                Some(Change::Add(row) | Change::Update(row)) => Some(row),
                                _ => None,
                            };
                            for row in i.progress.iter().flat_map(|p| &p.quests).chain(changed) {
                                if let Some(at) = row.time_raw.filter(|ms| {
                                    row.claimed == Some(false)
                                        && *ms > i.source_ms
                                        && (946684800000..4102444800000).contains(ms)
                                }) {
                                    quest_deadlines += 1;
                                    assert!(m.work.take_due(at - 1).is_none());
                                }
                            }
                            if let Some(p) = &i.progress {
                                for (idx, reset) in [p.daily_reset, p.account_reset].into_iter().enumerate() {
                                    if let Some(at) = reset.filter(|ms| *ms > i.source_ms) {
                                        mission_resets[idx] += 1;
                                        assert!(m.work.take_due(at - 1).is_none());
                                    }
                                }
                                for finish in p.work.iter().filter_map(|job| job.finish_ms) {
                                    timed_work += 1;
                                    assert!(m.work.seconds(finish - 1).is_none());
                                    assert!(m.work.take_due(finish - 1).is_none());
                                }
                            }
                        }
                    }
                }
                if matches!(ev.body, Some(event::Body::CaptureEnded(_))) {
                    break;
                }
            }
            Some(envelope::Body::Response(r)) => {
                assert!(!matches!(r.body, Some(v1::response::Body::Error(_))))
            }
            _ => {}
        }
    }
    send(&mut input, 2, request::Body::Shutdown(v1::Shutdown {}));
    drop(input);
    drop(output);
    child.wait().unwrap();
    eprintln!("recording quest deadlines checked for silence: {quest_deadlines}");
    eprintln!("recording work estimates checked for silence: {timed_work}");
    eprintln!("recording mission resets checked for silence: {mission_resets:?}");
    (m, quest_deadlines)
}

#[test]
#[ignore = "requires paired core, snapshot and TW sample with unclaimed timed quests"]
fn quest_replay_silence() {
    let (_, deadlines) = replay_meter(v1::Region::Tw.into());
    assert!(deadlines > 0, "expected unclaimed quest with future deadline");
}

#[test]
#[ignore = "requires paired core, snapshot and frozen sample"]
fn companion_replay() {
    use std::collections::HashSet;
    use v1::fact::Body;
    let region = if std::env::var("MMK_TEST_REGION").as_deref() == Ok("TW") {
        v1::Region::Tw
    } else {
        v1::Region::Jp
    };
    let (meter, _) = replay_meter(region.into());
    let key = meter.current().unwrap();
    let mut seen = HashSet::new();
    let mut owned = HashSet::new();
    let mut late = HashSet::new();
    let mut before = HashSet::new();
    let mut pet_events = HashSet::new();
    let session = meter.session(key).unwrap();
    assert!(session.scope().is_none() && !session.incomplete);
    for (_, row) in session.located() {
        match row.body {
            Some(Body::Entity(e))
                if matches!(e.kind(), v1::EntityKind::Pet | v1::EntityKind::Companion)
                    && e.action() == v1::EntityAction::Upsert =>
            {
                let first = seen.insert(e.instance_id);
                if e.owner_instance_id.is_some() && owned.insert(e.instance_id) && !first {
                    late.insert(e.instance_id);
                }
            }
            Some(Body::Hit(h)) if h.attacker_instance_id.is_some_and(|id| seen.contains(&id)) => {
                let id = h.attacker_instance_id.unwrap();
                pet_events.insert(h.hit_id);
                if !owned.contains(&id) {
                    before.insert((id, h.hit_id));
                }
            }
            _ => {}
        }
    }
    let reader = query::CombatReader::new(Arc::new(std::sync::Mutex::new(meter)));
    let page = reader
        .query(query::Query {
            target: query::ReadTarget::Session(key),
            playback: Default::default(),
            through_playhead: false,
            encounter: None,
            range: None,
            version: None,
            cursor: None,
            limit: Some(1),
            newest_first: false,
        })
        .unwrap();
    let s = page.stats.unwrap();
    let pet_hits = s.companions.iter().map(|p| p.metrics.hits).sum::<u32>();
    let corrected = before.iter().filter(|(id, _)| late.contains(id)).count();
    eprintln!(
        "companions {} owned {} late {} corrected {} pet_hits {} hits {} unattributed {}",
        seen.len(),
        owned.len(),
        late.len(),
        corrected,
        pet_hits,
        s.total.hits,
        s.unattributed.hits
    );
    assert_eq!(
        s.total.hits,
        s.players.iter().map(|p| p.metrics.hits).sum::<u32>() + s.unattributed.hits
    );
    assert!(!seen.is_empty());
    assert_eq!(pet_hits as usize, pet_events.len());
}

#[test]
#[ignore = "requires paired core, snapshot and frozen JP sample"]
fn paired_replay() {
    use std::sync::Mutex;
    let (m, _) = replay_meter(v1::Region::Jp.into());
    let key = m.current().unwrap();
    assert!(m.session(key).unwrap().scope().is_none());
    let samples = m
        .session(key)
        .unwrap()
        .located()
        .filter_map(|(_, row)| match row.body {
            Some(v1::fact::Body::Hit(h)) => Some(h.hit_id),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    let reader = query::CombatReader::new(Arc::new(Mutex::new(m)));
    let mut request = query::Query {
        target: query::ReadTarget::Session(key),
        playback: Default::default(),
        through_playhead: false,
        encounter: None,
        range: None,
        version: None,
        cursor: None,
        limit: Some(500),
        newest_first: false,
    };
    let page = reader.query(request.clone()).unwrap();
    assert_eq!(
        page.battles.iter().map(|e| e.hits).collect::<Vec<_>>(),
        [31, 52, 42, 56, 22, 39]
    );

    assert_eq!(samples.len(), 242);
    assert!(matches!(page.battles[1].end, Some(query::EncounterEnd::Boss { .. })));
    let mut damage = 0;
    let mut known_hits = 0;
    for (i, battle) in page.battles.iter().enumerate() {
        let mut selected = request.clone();
        selected.version = Some(page.source.version);
        selected.encounter = Some(query::EncounterSelector {
            target: request.target,
            version: page.source.version,
            first_ts_ns: battle.first_ts_ns,
            first_ingest_order: battle.first_ingest_order,
        });
        let stats = reader.query(selected).unwrap().stats.unwrap();
        if i < 3 {
            let known = stats.skills.iter().filter(|s| s.enhancement_level == Some(0));
            assert_eq!(known.clone().count(), 3);
            known_hits += known.map(|s| s.metrics.hits).sum::<u32>();
        }
        let total = stats.total;
        assert_eq!(total.hits, battle.hits);
        damage += total.damage.unwrap();
    }
    assert_eq!(known_hits, 55);
    assert!(page.stats.as_ref().unwrap().total.damage == Some(damage));
    let (mut ratios, mut active, mut changed) = (0, 0, 0);
    let mut observed = [0; 6];
    for sample in samples {
        let detail = reader
            .hit(request.target, sample, page.source.version)
            .unwrap();
        assert!(detail.observation.attack.is_some() && detail.observation.defence.is_some());
        let Some(v1::fact::Body::Hit(hit)) = &detail.current.body else {
            panic!()
        };
        assert!(hit.flags.is_empty());
        let flags = hit.observed_flags.unwrap();
        let values = [
            flags.critical,
            flags.strong,
            flags.rapid,
            flags.strong && flags.rapid,
            flags.killed,
            flags.break_occurred,
        ];
        for (count, set) in observed.iter_mut().zip(values) {
            *count += u32::from(set);
        }
        ratios += usize::from(detail.observation.ratio.is_some());
        active += usize::from(!detail.observation.active.is_empty());
        for layer in &detail.observation.active {
            assert!(layer.consumed_by.is_none());
            changed += usize::from(layer.previous.zip(layer.count).is_some_and(|(a, b)| a != b));
        }
    }
    assert_eq!(observed, [1, 16, 45, 3, 37, 20]);
    let total = &page.stats.as_ref().unwrap().total;
    assert_eq!(total.critical, Some(1. / 242.));
    assert_eq!(total.strong, Some(16. / 242.));
    assert_eq!(total.rapid, Some(45. / 242.));
    eprintln!("ratios {ratios} active {active} changed {changed}");
    let mut last = request.clone();
    last.encounter = Some(page.latest_encounter.unwrap());
    last.version = Some(page.source.version);
    last.limit = Some(1);
    let end = reader.query(last).unwrap();
    let rows = end.stats.unwrap();
    eprintln!(
        "last players {} party {:?} skills {} names {} analysis {}",
        rows.players.len(),
        rows.ranking.as_ref().map(Vec::len),
        rows.skills.len(),
        rows.skills
            .iter()
            .filter(|s| s.skill_name.is_some())
            .count(),
        end.analysis.is_some()
    );
    assert_eq!(rows.players.len(), 1);
    assert_eq!(rows.players[0].metrics.hits, 38);
    assert_eq!(rows.skills.len(), 5);
    assert!(end.analysis.is_some());
    let mut counts = std::collections::BTreeMap::new();
    let mut add = |p: &query::Page| {
        for encounter in &p.encounters {
            counts.insert(encounter.first_ts_ns, encounter.hits);
        }
    };
    add(&page);
    request.cursor = page.next_cursor;
    while request.cursor.is_some() {
        let p = reader.query(request.clone()).unwrap();
        add(&p);
        request.cursor = p.next_cursor;
    }
    assert_eq!(
        counts.values().copied().collect::<Vec<_>>(),
        [31, 52, 42, 56, 22, 39]
    );
    let stats = page.stats.unwrap();
    let players = stats.players.iter().map(|v| v.metrics.hits).sum::<u32>();
    let named = stats
        .skills
        .iter()
        .filter(|s| s.skill_name.is_some())
        .count();
    eprintln!(
        "hits {} players {} encounters {} named {}",
        stats.total.hits,
        players,
        counts.len(),
        named
    );
    assert_eq!(stats.total.hits, 242);
    assert_eq!(players, 213);
    assert!(named > 0);
}

#[test]
#[ignore = "local passive capture and installed clients"]
fn paired_live() {
    use std::process::{Command, Stdio};
    use v1::{configure, envelope, event, request, response};
    for region in [1, 2] {
        let mut child = Command::new(std::env::var_os("MMK_TEST_CORE").unwrap())
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let cfg = v1::Configure {
            source: Some(configure::Source::Live(v1::LiveSource::default())),
            client: Some(v1::Client {
                region,
                root: String::new(),
            }),
            support: vec![],
            data_dir: tmp.path().to_string_lossy().into_owned(),
        };
        let send = |input: &mut std::process::ChildStdin, id, body| {
            mmk_proto::write_frame(
                input,
                &v1::Envelope {
                    body: Some(envelope::Body::Request(v1::Request {
                        id,
                        body: Some(body),
                    })),
                },
            )
            .unwrap()
        };
        send(&mut input, 1, request::Body::Configure(cfg));
        std::thread::sleep(std::time::Duration::from_secs(5));
        send(&mut input, 2, request::Body::Ping(v1::Ping {}));
        let mut observed = None;
        while let Some(env) = mmk_proto::read_frame(&mut output).unwrap() {
            match env.body {
                Some(envelope::Body::Event(v1::Event {
                    body: Some(event::Body::Version(v)),
                })) => eprintln!(
                    "region {region} version {:?}, disabled {}",
                    v.state(),
                    v.disabled_models.len()
                ),
                Some(envelope::Body::Response(v1::Response {
                    body: Some(response::Body::Pong(p)),
                    ..
                })) => {
                    observed = p.status;
                    break;
                }
                _ => {}
            }
        }
        send(&mut input, 3, request::Body::Shutdown(v1::Shutdown {}));
        drop(input);
        drop(output);
        child.wait().unwrap();
        let s = observed.unwrap();
        eprintln!(
            "region {region} state {:?} packets {} facts {}",
            s.state(),
            s.packets,
            s.facts
        );
        assert!(matches!(
            s.state(),
            v1::CaptureState::Detecting | v1::CaptureState::Running
        ));
    }
}
