//! One running core process: framed reads and writes, request matching,
//! event forwarding and stderr capture.
//!
//! Three threads serve a session. The reader only reads and dispatches; it
//! never waits for the sink. The forwarder takes events from a bounded queue
//! and calls the sink. The stderr thread logs every line and keeps the last
//! few in a ring.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mmk_proto::v1::{self, envelope, event, request, response};
use mmk_proto::{FrameError, read_frame, write_frame};
use prost::Message;

use super::clock::{ClockStep, mono_ns};
use super::credit::Credit;
use super::process::CoreProcess;

/// Most bytes of events waiting for the sink by default.
const FORWARD_BYTES: usize = 16 * 1024 * 1024;

/// Longest stderr line kept, in bytes; longer lines are cut.
const MAX_STDERR_LINE: usize = 8 * 1024;

/// One event on its way to the sink.
pub struct Forwarded {
    /// When the reader finished reading the frame, on the system clock (the
    /// core stamps its batches with the same clock).
    pub received_unix_ns: i64,
    /// When the forwarder handed the event to the sink, on the app's own
    /// clock that cannot step (see clock::mono_ns).
    pub forwarded_mono_ns: i64,
    /// The system clock stepped around this event, so its pipe latency is
    /// not to be trusted.
    pub clock_suspect: bool,
    /// An encoded `Event` (not an `Envelope`).
    pub event: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Limits {
    /// Most bytes of events waiting for the sink.
    pub forward_bytes: usize,
    /// Most stderr lines kept.
    pub stderr_lines: usize,
    /// Gate on bytes the front end has not acknowledged. The forwarder waits
    /// on it before each delivery; the reader never does.
    pub credit: Option<Arc<Credit>>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            forward_bytes: FORWARD_BYTES,
            stderr_lines: 200,
            credit: None,
        }
    }
}

/// What the reader reports to the supervisor.
#[derive(Debug)]
pub enum Inbound {
    Hello(v1::Hello),
    Pong {
        id: u64,
        status: v1::Status,
    },
    /// The capture ended on its own.
    CaptureEnded,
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
    /// The session ended before a response arrived.
    Closed,
    /// The supervisor has no running core to ask.
    NotRunning,
    Io(io::Error),
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => write!(f, "request timed out"),
            Self::Closed => write!(f, "session closed"),
            Self::NotRunning => write!(f, "core not running"),
            Self::Io(e) => write!(f, "request write failed: {e}"),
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

struct QueuedEvent {
    received_unix_ns: i64,
    clock_suspect: bool,
    event: Vec<u8>,
}

#[derive(Default)]
struct Queue {
    items: VecDeque<QueuedEvent>,
    /// Bytes of `items`; an item leaves the count when the forwarder takes it.
    bytes: usize,
    closed: bool,
}

struct Shared {
    writer: Mutex<BufWriter<ChildStdin>>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, Sender<response::Body>>>,
    inbound: Sender<Inbound>,
    dropped_facts: AtomicU64,
    /// System-clock steps the reader has seen in this session.
    clock_steps: AtomicU64,
    stderr: Mutex<LineRing>,
    closed: AtomicBool,
    /// Set once the first failure is sent; later ones are not.
    failed: AtomicBool,
    /// Set on kill and drop: the forwarder stops without delivering more.
    discard: AtomicBool,
    queue: Mutex<Queue>,
    queue_cv: Condvar,
    forward_bytes: usize,
    credit: Option<Arc<Credit>>,
    /// Set by `Requester::reject_requests`: new requests fail at once.
    rejecting: AtomicBool,
}

fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panicking sink must not wedge the session.
    m.lock().unwrap_or_else(|e| e.into_inner())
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

    fn request(
        &self,
        body: request::Body,
        timeout: Duration,
        bypass_reject: bool,
    ) -> Result<response::Body, RequestError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        lock(&self.pending).insert(id, tx);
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
            self.fail(SessionFailure::Io);
            return Err(RequestError::Io(e));
        }
        match rx.recv_timeout(timeout) {
            Ok(body) => Ok(body),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&id);
                Err(RequestError::Timeout)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RequestError::Closed),
        }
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
    /// when the queue is over its limit; every other event is always kept.
    fn forward(&self, received_unix_ns: i64, ev: &v1::Event, clock: &ClockStep) {
        let clock_suspect = match &ev.body {
            Some(event::Body::Facts(b)) => clock.suspect(b.sent_unix_ns, received_unix_ns),
            _ => false,
        };
        let len = ev.encoded_len();
        if let Some(event::Body::Facts(batch)) = &ev.body {
            // The reader is the only producer, so the queue can only shrink
            // between this check and the push below. An empty queue always
            // accepts, so a batch larger than the limit still gets through
            // when the sink keeps up.
            let q = lock(&self.queue);
            if !q.items.is_empty() && q.bytes + len > self.forward_bytes {
                self.dropped_facts
                    .fetch_add(batch.facts.len() as u64, Ordering::SeqCst);
                return;
            }
        }
        let bytes = ev.encode_to_vec();
        let mut q = lock(&self.queue);
        q.bytes += bytes.len();
        q.items.push_back(QueuedEvent {
            received_unix_ns,
            clock_suspect,
            event: bytes,
        });
        self.queue_cv.notify_one();
    }

    fn dispatch(&self, env: v1::Envelope, received_unix_ns: i64, clock: &ClockStep) {
        match env.body {
            Some(envelope::Body::Event(ev)) => {
                if let Some(event::Body::Hello(h)) = &ev.body {
                    let _ = self.inbound.send(Inbound::Hello(h.clone()));
                }
                if let Some(event::Body::CaptureEnded(_)) = &ev.body {
                    let _ = self.inbound.send(Inbound::CaptureEnded);
                }
                self.forward(received_unix_ns, &ev, clock);
            }
            Some(envelope::Body::Response(resp)) => {
                let Some(body) = resp.body else { return };
                if let Some(tx) = lock(&self.pending).remove(&resp.id) {
                    let _ = tx.send(body);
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
        self.closed.store(true, Ordering::SeqCst);
        lock(&self.pending).clear();
        self.fail(why);
        lock(&self.queue).closed = true;
        self.queue_cv.notify_all();
    }
}

fn read_loop(shared: &Shared, mut stdout: BufReader<ChildStdout>) {
    let mut clock = ClockStep::new();
    let why = loop {
        match read_frame(&mut stdout) {
            Ok(Some(env)) => {
                let at = now_ns();
                clock.observe(at, Instant::now());
                shared.clock_steps.store(clock.steps(), Ordering::SeqCst);
                shared.dispatch(env, at, &clock);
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
        let item = {
            let mut q = lock(&shared.queue);
            loop {
                // After a kill or drop nothing more is delivered, so a
                // restarted core's events never mix with the old ones.
                if shared.discard.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(item) = q.items.pop_front() {
                    q.bytes -= item.event.len();
                    break item;
                }
                // Plain end of input: the queue was drained above first.
                if q.closed {
                    return;
                }
                q = shared.queue_cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        if let Some(credit) = &shared.credit {
            // Waits on this thread only; the reader keeps reading, so pongs
            // are unaffected and the queue above fills and drops facts.
            credit.acquire(item.event.len(), &shared.discard);
            if shared.discard.load(Ordering::SeqCst) {
                return;
            }
        }
        let fwd = Forwarded {
            received_unix_ns: item.received_unix_ns,
            forwarded_mono_ns: mono_ns(),
            clock_suspect: item.clock_suspect,
            event: item.event,
        };
        if catch_unwind(AssertUnwindSafe(|| sink(fwd))).is_err() {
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

    /// The last stderr lines, oldest first.
    pub fn stderr_tail(&self) -> Vec<String> {
        lock(&self.shared.stderr).to_vec()
    }

    /// Facts this session dropped; the same count as `Session::app_dropped`.
    pub fn app_dropped(&self) -> u64 {
        self.shared.dropped_facts.load(Ordering::SeqCst)
    }

    /// System-clock steps this session has seen.
    pub fn clock_steps(&self) -> u64 {
        self.shared.clock_steps.load(Ordering::SeqCst)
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
    sink: Box<dyn Fn(Forwarded) + Send>,
    limits: Limits,
) -> Session {
    let (stdin, stdout, stderr) = process.take_io();
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Shared {
        writer: Mutex::new(BufWriter::new(stdin)),
        next_id: AtomicU64::new(1),
        pending: Mutex::new(HashMap::new()),
        inbound: tx,
        dropped_facts: AtomicU64::new(0),
        clock_steps: AtomicU64::new(0),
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

    pub fn request(
        &self,
        body: request::Body,
        timeout: Duration,
    ) -> Result<response::Body, RequestError> {
        self.shared.request(body, timeout, false)
    }

    pub fn send_ping(&self) -> u64 {
        self.shared.send_ping()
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

    /// System-clock steps this session has seen.
    pub fn clock_steps(&self) -> u64 {
        self.shared.clock_steps.load(Ordering::SeqCst)
    }

    pub fn process_id(&self) -> u32 {
        lock(&self.process).id()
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
        if let Some(credit) = &self.shared.credit {
            credit.wake();
        }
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
mod tests {
    use super::LineRing;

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
