//! One running core process: framed reads and writes, request matching,
//! event forwarding and stderr capture.
//!
//! Three threads serve a session. The reader only reads and dispatches; it
//! never waits for the sink. The forwarder takes events from a bounded queue
//! and calls the sink. The stderr thread logs every line and keeps the last
//! few in a ring.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use mmk_proto::v1::{self, envelope, event, request, response};
use mmk_proto::{FrameError, read_frame, write_frame};
use prost::Message;

use super::credit::Credit;
use super::process::CoreProcess;
use crate::meter::Meter;

/// Most bytes of events waiting for the sink by default.
const FORWARD_BYTES: usize = 16 * 1024 * 1024;

/// Source acknowledgements outlive a caller timeout. Bound them even if
/// the core keeps answering pings but never answers source requests.
const MAX_SOURCE_REQUESTS: usize = 8;

/// Longest stderr line kept, in bytes; longer lines are cut.
const MAX_STDERR_LINE: usize = 8 * 1024;

/// One event on its way to the sink.
pub struct Forwarded {
    pub process_generation: u64,
    /// Latest accepted source at dequeue, except for diagnostics, which carry
    /// their original source because the payload itself has no generation.
    pub source_watermark: u64,
    /// The reader accepted this generation-zero CaptureEnded.
    pub legacy_capture_ended: bool,
    pub restock: Option<(u64, u32)>,
    /// An encoded `Event` (not an `Envelope`).
    pub event: Vec<u8>,
}

pub enum SourceLifecycle {
    Started(u64),
    Ended(u64),
}

pub struct Limits {
    /// Most bytes of events waiting for the sink.
    pub forward_bytes: usize,
    /// Most stderr lines kept.
    pub stderr_lines: usize,
    /// Gate on bytes the front end has not acknowledged. The forwarder waits
    /// on it before each delivery; the reader never does.
    pub credit: Arc<Credit>,
}

impl Limits {
    /// The default limits around `credit`.
    pub fn new(credit: Arc<Credit>) -> Self {
        Self {
            forward_bytes: FORWARD_BYTES,
            stderr_lines: 200,
            credit,
        }
    }
}

/// What the reader reports to the supervisor.
#[derive(Debug)]
pub enum Inbound {
    Hello(v1::Hello),
    Pong { id: u64, status: v1::Status },
    Failed(SessionFailure),
}

/// Why a session can no longer be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionFailure {
    /// The core closed stdout on a frame boundary.
    Eof,
    /// The stream ended inside a frame.
    Truncated,
    /// A frame announced a length over the limit.
    TooLong(u32),
    /// A frame did not decode.
    Decode,
    /// Reading or writing the pipe failed.
    Io,
}

#[derive(Debug)]
pub enum RequestError {
    Timeout,
    /// No room to track another source acknowledgement.
    Busy,
    /// The content reply belongs to a session that has ended.
    Stale,
    /// The session ended before a response arrived.
    Closed,
    /// The supervisor has no running core to ask.
    NotRunning,
    /// Writing the request failed.
    Io,
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => write!(f, "request timed out"),
            Self::Busy => write!(f, "too many unanswered source requests"),
            Self::Stale => write!(f, "stale content reply"),
            Self::Closed => write!(f, "session closed"),
            Self::NotRunning => write!(f, "core not running"),
            Self::Io => write!(f, "request write failed"),
        }
    }
}

impl std::error::Error for RequestError {}

/// The last `cap` lines pushed.
pub(crate) struct LineRing {
    cap: usize,
    lines: VecDeque<String>,
}

impl LineRing {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            cap,
            lines: VecDeque::new(),
        }
    }

    pub(crate) fn push(&mut self, line: String) {
        if self.cap == 0 {
            return;
        }
        if self.lines.len() == self.cap {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub(crate) fn to_vec(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }
}

// Per session, including the diagnostic waiting for front-end credit.
const DIAGNOSTIC_LIMIT: usize = 256;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct DiagnosticKey {
    source: u64,
    kind: i32,
    model: u32,
    conn: u64,
}

#[derive(Default)]
struct Queue {
    diagnostics: HashSet<DiagnosticKey>,
    items: VecDeque<Queued>,
    /// Bytes of `items`; an item leaves the count when the forwarder takes it.
    bytes: usize,
    closed: bool,
}

struct Queued {
    diagnostic: Option<DiagnosticKey>,
    forwarded: Forwarded,
    legacy_capture: bool,
}

/// A reserved reply slot. Register while the supervisor protects the
/// source intent, then write after releasing the supervisor state lock.
pub(super) struct Registered {
    id: u64,
    reply: Receiver<response::Body>,
}

struct PendingRequest {
    reply: Sender<response::Body>,
    on_ok: Option<Box<dyn FnOnce() + Send>>,
}

struct Shared {
    meter: Arc<Mutex<Meter>>,
    // Ignore a late Pong for a Ping issued before the last source boundary.
    first_meter_ping: AtomicU64,
    process_generation: u64,
    source_watermark: AtomicU64,
    source_lifecycle: Box<dyn Fn(SourceLifecycle) -> bool + Send + Sync>,
    writer: Mutex<BufWriter<ChildStdin>>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, PendingRequest>>,
    inbound: Sender<Inbound>,
    dropped_facts: AtomicU64,
    stderr: Mutex<LineRing>,
    closed: AtomicBool,
    /// Set once the first failure is sent; later ones are not.
    failed: AtomicBool,
    /// Set on kill and drop: the forwarder stops without delivering more.
    discard: AtomicBool,
    queue: Mutex<Queue>,
    queue_cv: Condvar,
    forward_bytes: usize,
    credit: Arc<Credit>,
    /// Set by `Requester::reject_requests`: new requests fail at once.
    rejecting: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panicking sink must not wedge the session.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// Observe before looking up the request. A caller timeout discards the
// original query but cannot make a late revision change safe to ignore.
pub(crate) fn observe_content(meter: &Mutex<Meter>, process: u64, body: &response::Body) {
    if let response::Body::Content(reply) = body {
        lock(meter).reminders().restock_revision(process, reply);
    }
}

impl Shared {
    fn send_request(&self, id: u64, body: request::Body) -> io::Result<()> {
        let env = v1::Envelope {
            body: Some(envelope::Body::Request(v1::Request {
                id,
                body: Some(body),
            })),
        };
        let mut w = lock(&self.writer);
        write_frame(&mut *w, &env)?;
        w.flush()
    }

    fn fail(&self, why: SessionFailure) {
        if !self.failed.swap(true, Ordering::SeqCst) {
            let _ = self.inbound.send(Inbound::Failed(why));
        }
    }

    fn register(
        &self,
        on_ok: Option<Box<dyn FnOnce() + Send>>,
    ) -> Result<Registered, RequestError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = lock(&self.pending);
            if on_ok.is_some()
                && pending.values().filter(|r| r.on_ok.is_some()).count() >= MAX_SOURCE_REQUESTS
            {
                return Err(RequestError::Busy);
            }
            pending.insert(id, PendingRequest { reply: tx, on_ok });
        }
        Ok(Registered { id, reply: rx })
    }

    fn write_registered(
        &self,
        registered: Registered,
        body: request::Body,
        bypass_reject: bool,
    ) -> Result<Receiver<response::Body>, RequestError> {
        let Registered { id, reply } = registered;
        // The reader clears `pending` after setting `closed`, so a request
        // registered after the reader ended is caught here. The same goes for
        // a request that races with `reject_requests`.
        if self.closed.load(Ordering::SeqCst)
            || (!bypass_reject && self.rejecting.load(Ordering::SeqCst))
        {
            lock(&self.pending).remove(&id);
            return Err(RequestError::Closed);
        }
        if let Err(e) = self.send_request(id, body) {
            lock(&self.pending).remove(&id);
            log::warn!(target: "core", "writing a request failed: {e}");
            self.fail(SessionFailure::Io);
            return Err(RequestError::Io);
        }
        Ok(reply)
    }

    fn request(
        &self,
        body: request::Body,
        timeout: Duration,
        bypass_reject: bool,
    ) -> Result<response::Body, RequestError> {
        let registered = self.register(None)?;
        let id = registered.id;
        let rx = self.write_registered(registered, body, bypass_reject)?;
        let result = wait_for_reply(rx, timeout);
        if matches!(result, Err(RequestError::Timeout)) {
            lock(&self.pending).remove(&id);
        }
        result
    }

    fn send_ping(&self) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        if self
            .send_request(id, request::Body::Ping(v1::Ping {}))
            .is_err()
        {
            self.fail(SessionFailure::Io);
        }
        id
    }

    /// Queues an event for the sink. Whole `FactBatch` events are dropped
    /// when full. Coalesce pending diagnostics within their source and cap
    /// distinct keys. Control events always get through.
    fn forward(&self, ev: &v1::Event, restock: Option<(u64, u32)>) {
        let len = ev.encoded_len();
        let legacy_capture_ended =
            matches!(&ev.body, Some(event::Body::CaptureEnded(end)) if end.source_generation == 0);
        let mut legacy_capture = legacy_capture_ended;
        if let Some(event::Body::Facts(batch)) = &ev.body {
            // The reader is the only producer, so the queue can only shrink
            // between this check and the push below. An empty queue always
            // accepts, so a batch larger than the limit still gets through
            // when the sink keeps up.
            let q = lock(&self.queue);
            if !q.items.is_empty() && q.bytes + len > self.forward_bytes {
                drop(q);
                let mut meter = lock(&self.meter);
                if meter
                    .current()
                    .is_some_and(|k| k.process == self.process_generation)
                {
                    meter.reminders().restock_lost();
                }
                self.dropped_facts
                    .fetch_add(batch.facts.len() as u64, Ordering::SeqCst);
                return;
            }
            legacy_capture = !batch.facts.is_empty()
                && batch.facts.iter().all(|fact| {
                    fact.source_generation == 0
                        && matches!(fact.body, Some(v1::fact::Body::Synthetic(_)))
                });
        }
        let source_watermark = self.source_watermark.load(Ordering::SeqCst);
        let diagnostic = match &ev.body {
            Some(event::Body::Diagnostic(d)) => Some(DiagnosticKey {
                source: source_watermark,
                kind: d.kind,
                model: d.model,
                conn: d.conn,
            }),
            _ => None,
        };
        let bytes = ev.encode_to_vec();
        let mut q = lock(&self.queue);
        if let Some(key) = diagnostic
            && (q.diagnostics.len() >= DIAGNOSTIC_LIMIT || !q.diagnostics.insert(key))
        {
            return;
        }
        q.bytes += bytes.len();
        q.items.push_back(Queued {
            diagnostic,
            forwarded: Forwarded {
                process_generation: self.process_generation,
                source_watermark,
                legacy_capture_ended,
                restock,
                event: bytes,
            },
            legacy_capture,
        });
        self.queue_cv.notify_one();
    }

    fn reset_meter_ping(&self) {
        self.first_meter_ping
            .store(self.next_id.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    fn dispatch(&self, env: v1::Envelope) {
        match env.body {
            Some(envelope::Body::Event(ev)) => {
                match &ev.body {
                    Some(event::Body::Hello(h)) => {
                        let _ = self.inbound.send(Inbound::Hello(h.clone()));
                    }
                    Some(event::Body::SourceStarted(start)) => {
                        let generation = start.source_generation;
                        if !(self.source_lifecycle)(SourceLifecycle::Started(generation)) {
                            return;
                        }
                        self.source_watermark.store(generation, Ordering::SeqCst);
                    }
                    Some(event::Body::CaptureEnded(end))
                        if !(self.source_lifecycle)(SourceLifecycle::Ended(
                            end.source_generation,
                        )) =>
                    {
                        return;
                    }
                    _ => {}
                }
                if matches!(
                    ev.body,
                    Some(event::Body::SourceStarted(_) | event::Body::CaptureEnded(_))
                ) {
                    self.reset_meter_ping();
                }
                let mut meter = lock(&self.meter);
                if meter.observe_for_forwarding(self.process_generation, &ev) {
                    // Capture at observation, before the forwarding queue can lag behind.
                    let witness = if matches!(ev.body, Some(event::Body::Facts(_))) {
                        meter.reminders().witness()
                    } else {
                        None
                    };
                    drop(meter);
                    self.forward(&ev, witness);
                }
            }
            Some(envelope::Body::Response(resp)) => {
                let Some(body) = resp.body else { return };
                if let response::Body::Pong(pong) = &body
                    && let Some(status) = &pong.status
                    && resp.id >= self.first_meter_ping.load(Ordering::SeqCst)
                {
                    lock(&self.meter).pong(self.process_generation, status);
                }
                observe_content(&self.meter, self.process_generation, &body);
                let pending = lock(&self.pending).remove(&resp.id);
                if let Some(pending) = pending {
                    // Apply the acknowledgement before reading another frame.
                    // In particular, the next source's events may follow it.
                    if matches!(body, response::Body::Ok(_))
                        && let Some(on_ok) = pending.on_ok
                    {
                        self.reset_meter_ping();
                        on_ok();
                    }
                    let _ = pending.reply.send(body);
                } else if let response::Body::Pong(p) = body {
                    let _ = self.inbound.send(Inbound::Pong {
                        id: resp.id,
                        status: p.status.unwrap_or_default(),
                    });
                }
            }
            // The core never sends requests; ignore them.
            Some(envelope::Body::Request(_)) | None => {}
        }
    }

    fn reader_done(&self, why: SessionFailure) {
        lock(&self.meter)
            .reminders()
            .reader_ended(self.process_generation);
        self.closed.store(true, Ordering::SeqCst);
        lock(&self.pending).clear();
        self.fail(why);
        lock(&self.queue).closed = true;
        self.queue_cv.notify_all();
    }
}

fn read_loop(shared: &Shared, mut stdout: BufReader<ChildStdout>) {
    let why = loop {
        match read_frame(&mut stdout) {
            Ok(Some(env)) => {
                shared.dispatch(env);
            }
            Ok(None) => break SessionFailure::Eof,
            Err(FrameError::Truncated) => break SessionFailure::Truncated,
            Err(FrameError::TooLong(n)) => break SessionFailure::TooLong(n),
            Err(FrameError::Decode(_)) => break SessionFailure::Decode,
            Err(FrameError::Io(_)) => break SessionFailure::Io,
        }
    };
    shared.reader_done(why);
}

fn forward_loop(shared: &Shared, sink: Box<dyn Fn(Forwarded) + Send>) {
    loop {
        let Queued {
            diagnostic,
            forwarded: mut item,
            legacy_capture,
        } = {
            let mut q = lock(&shared.queue);
            loop {
                // After a kill or drop nothing more is delivered, so a
                // restarted core's events never mix with the old ones.
                if shared.discard.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(item) = q.items.pop_front() {
                    q.bytes -= item.forwarded.event.len();
                    break item;
                }
                // Plain end of input: the queue was drained above first.
                if q.closed {
                    return;
                }
                q = shared.queue_cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        // Waits on this thread only; the reader keeps reading, so pongs are
        // unaffected and the queue above fills and drops facts.
        let bytes = item.event.len();
        shared.credit.acquire(bytes, &shared.discard);
        if let Some(key) = diagnostic {
            lock(&shared.queue).diagnostics.remove(&key);
        }
        if shared.discard.load(Ordering::SeqCst) {
            shared.credit.ack(bytes);
            return;
        }
        let watermark = shared.source_watermark.load(Ordering::SeqCst);
        if legacy_capture && item.source_watermark != watermark {
            shared.credit.ack(bytes);
            continue;
        }
        if diagnostic.is_none() {
            item.source_watermark = watermark;
        }
        if catch_unwind(AssertUnwindSafe(|| sink(item))).is_err() {
            shared.credit.ack(bytes);
            log::error!(target: "core", "the event sink panicked; continuing");
        }
    }
}

fn stderr_loop(shared: &Shared, stderr: ChildStderr) {
    let mut r = BufReader::new(stderr);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        buf.truncate(MAX_STDERR_LINE);
        let line = String::from_utf8_lossy(&buf)
            .trim_end_matches(['\r', '\n'])
            .to_string();
        log::info!(target: "core", "{line}");
        lock(&shared.stderr).push(line);
    }
}

pub(super) fn wait_for_reply(
    reply: Receiver<response::Body>,
    timeout: Duration,
) -> Result<response::Body, RequestError> {
    reply.recv_timeout(timeout).map_err(|err| match err {
        mpsc::RecvTimeoutError::Timeout => RequestError::Timeout,
        mpsc::RecvTimeoutError::Disconnected => RequestError::Closed,
    })
}

/// A cloneable, thread-safe handle for sending requests on a session.
#[derive(Clone)]
pub struct Requester {
    shared: Arc<Shared>,
}

impl Requester {
    /// Sends a request with a fresh id and waits for the response with the
    /// same id.
    pub fn request(
        &self,
        body: request::Body,
        timeout: Duration,
    ) -> Result<response::Body, RequestError> {
        self.shared.request(body, timeout, false)
    }

    pub(super) fn reserve_source(
        &self,
        on_ok: impl FnOnce() + Send + 'static,
    ) -> Result<Registered, RequestError> {
        self.shared.register(Some(Box::new(on_ok)))
    }

    /// Dropping the receiver only cancels the caller's wait. A delayed Ok
    /// must still update source state before the next event is dispatched.
    pub(super) fn send_source(
        &self,
        registered: Registered,
        body: request::Body,
    ) -> Result<Receiver<response::Body>, RequestError> {
        self.shared.write_registered(registered, body, false)
    }

    /// Like `request`, but still works after `reject_requests`. For the
    /// final `Shutdown` only.
    pub fn request_final(
        &self,
        body: request::Body,
        timeout: Duration,
    ) -> Result<response::Body, RequestError> {
        self.shared.request(body, timeout, true)
    }

    /// Fails every request in flight with `Closed` and makes later ones fail
    /// at once, so a shutdown does not wait behind them.
    pub fn reject_requests(&self) {
        self.shared.rejecting.store(true, Ordering::SeqCst);
        lock(&self.shared.pending).clear();
    }

    /// Sends a `Ping` without waiting. The `Pong` arrives on the session's
    /// `inbound()` with the returned id.
    pub fn send_ping(&self) -> u64 {
        self.shared.send_ping()
    }

    /// Facts this session dropped; the same count as `Session::app_dropped`.
    pub fn app_dropped(&self) -> u64 {
        self.shared.dropped_facts.load(Ordering::SeqCst)
    }
}

pub struct Session {
    shared: Arc<Shared>,
    inbound: Receiver<Inbound>,
    process: Mutex<CoreProcess>,
}

/// Starts the three threads for `process`, which must be freshly spawned.
/// `sink` receives every event, in order, on the forwarder thread.
pub fn start(
    mut process: CoreProcess,
    process_generation: u64,
    source_lifecycle: Box<dyn Fn(SourceLifecycle) -> bool + Send + Sync>,
    sink: Box<dyn Fn(Forwarded) + Send>,
    limits: Limits,
    meter: Arc<Mutex<Meter>>,
) -> Session {
    let (stdin, stdout, stderr) = process.take_io();
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Shared {
        meter,
        first_meter_ping: AtomicU64::new(0),
        process_generation,
        source_watermark: AtomicU64::new(0),
        source_lifecycle,
        writer: Mutex::new(BufWriter::new(stdin)),
        next_id: AtomicU64::new(1),
        pending: Mutex::new(HashMap::new()),
        inbound: tx,
        dropped_facts: AtomicU64::new(0),
        stderr: Mutex::new(LineRing::new(limits.stderr_lines)),
        closed: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        discard: AtomicBool::new(false),
        queue: Mutex::new(Queue::default()),
        queue_cv: Condvar::new(),
        forward_bytes: limits.forward_bytes,
        credit: limits.credit,
        rejecting: AtomicBool::new(false),
    });
    let s = shared.clone();
    thread::spawn(move || read_loop(&s, BufReader::new(stdout)));
    let s = shared.clone();
    thread::spawn(move || forward_loop(&s, sink));
    let s = shared.clone();
    thread::spawn(move || stderr_loop(&s, stderr));
    Session {
        shared,
        inbound: rx,
        process: Mutex::new(process),
    }
}

impl Session {
    pub fn inbound(&self) -> &Receiver<Inbound> {
        &self.inbound
    }

    pub fn requester(&self) -> Requester {
        Requester {
            shared: self.shared.clone(),
        }
    }

    /// Facts lost because the forward queue was full: the sum of the fact
    /// counts of every whole `FactBatch` dropped, not the number of batches.
    pub fn app_dropped(&self) -> u64 {
        self.shared.dropped_facts.load(Ordering::SeqCst)
    }

    /// The last stderr lines, oldest first.
    pub fn stderr_tail(&self) -> Vec<String> {
        lock(&self.shared.stderr).to_vec()
    }

    pub fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        lock(&self.process).try_wait()
    }

    /// Kills the core and reaps it; the reader then ends on EOF.
    pub fn kill(&self) {
        self.shared.discard.store(true, Ordering::SeqCst);
        {
            // Taking the lock orders the flag before a waiting forwarder's
            // next check.
            let _q = lock(&self.shared.queue);
            self.shared.queue_cv.notify_all();
        }
        self.shared.credit.wake();
        lock(&self.process).kill();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Ends the reader and stderr threads; the forwarder follows the
        // reader. They are not joined, so a stuck sink cannot block the drop.
        self.kill();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Drive the actual reader to EOF or a bad frame without starting a child
    // or processing its failure on the supervisor thread.
    pub(crate) fn finish_reader(
        meter: &Arc<Mutex<Meter>>,
        process_generation: u64,
        bytes: &[u8],
    ) -> SessionFailure {
        use std::os::windows::io::OwnedHandle;
        let (input, mut output) = io::pipe().unwrap();
        let (_, writer) = io::pipe().unwrap();
        let (tx, rx) = mpsc::channel();
        let shared = Shared {
            meter: meter.clone(),
            first_meter_ping: AtomicU64::new(0),
            process_generation,
            source_watermark: AtomicU64::new(0),
            source_lifecycle: Box::new(|_| true),
            writer: Mutex::new(BufWriter::new(OwnedHandle::from(writer).into())),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            inbound: tx,
            dropped_facts: AtomicU64::new(0),
            stderr: Mutex::new(LineRing::new(0)),
            closed: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            discard: AtomicBool::new(false),
            queue: Mutex::new(Queue::default()),
            queue_cv: Condvar::new(),
            forward_bytes: FORWARD_BYTES,
            credit: Arc::new(Credit::new(usize::MAX)),
            rejecting: AtomicBool::new(false),
        };
        thread::scope(|s| {
            s.spawn(move || output.write_all(bytes).unwrap());
            read_loop(&shared, BufReader::new(OwnedHandle::from(input).into()));
        });
        let Inbound::Failed(reason) = rx.try_recv().unwrap() else {
            panic!("expected reader failure")
        };
        reason
    }

    #[test]
    fn ring_keeps_only_the_last_lines() {
        let mut r = LineRing::new(200);
        for i in 0..250 {
            r.push(format!("line {i}"));
        }
        let v = r.to_vec();
        assert_eq!(v.len(), 200);
        assert_eq!(v[0], "line 50");
        assert_eq!(v[199], "line 249");
    }

    #[test]
    fn ring_with_zero_capacity_keeps_nothing() {
        let mut r = LineRing::new(0);
        r.push("x".into());
        assert!(r.to_vec().is_empty());
    }
}
