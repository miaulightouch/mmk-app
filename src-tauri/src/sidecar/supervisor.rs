//! The supervisor: starts the core, watches it, and restarts it when it
//! fails.
//!
//! One state-machine thread owns the running `Session`. It never writes to
//! the core itself: pings and the configure resend run on helper threads, so
//! a core that stops reading stdin cannot stall the pong check or a kill.
//! Callers talk to the core through `Supervisor::request`, which uses a
//! cloned `Requester` and never touches the state-machine thread.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mmk_proto::CONTRACT_MAJOR;
use mmk_proto::v1::{self, configure::Source, request, response};
use serde::Serialize;

use super::backoff::Backoff;
use super::credit::Credit;
use super::process::spawn;
use super::session::{
    self, Forwarded, Inbound, Limits, RequestError, Requester, Session, SessionFailure,
    SourceLifecycle,
};

/// How often the state machine looks at its inputs and deadlines.
const POLL: Duration = Duration::from_millis(10);

/// Time given to the stderr thread to read the last lines of an exited core.
const STDERR_SETTLE: Duration = Duration::from_millis(30);

pub struct Timeouts {
    /// Longest wait for `Hello` after the core starts.
    pub hello: Duration,
    /// Time between pings once the core has said hello.
    pub ping_every: Duration,
    /// Longest time without a `Pong` before the core is killed.
    pub pong: Duration,
    /// How long `shutdown` waits before killing the core.
    pub shutdown: Duration,
    pub backoff: Backoff,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            hello: Duration::from_secs(5),
            ping_every: Duration::from_secs(1),
            pong: Duration::from_secs(5),
            shutdown: Duration::from_secs(3),
            backoff: Backoff::default(),
        }
    }
}

/// Serializable mirror of `v1::Status`; field names match.
#[derive(Clone, Debug, Default, Serialize)]
pub struct StatusView {
    pub state: i32,
    pub error: String,
    pub packets: u64,
    pub latency_ms: i64,
    pub pcap_dropped: u64,
    pub connections: u64,
    pub frames: u64,
    pub gaps: u64,
    pub resyncs: u64,
    pub messages: u64,
    pub unreadable: u64,
    pub unknown_opcodes: u64,
    pub facts: u64,
    pub facts_dropped: u64,
    pub pending_dropped: u64,
    pub bytes_out: u64,
    pub decode_latency: Option<LatencyView>,
    pub output_latency: Option<LatencyView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LatencyView {
    pub p50_us: u32,
    pub p99_us: u32,
    pub max_us: u32,
    pub samples: u32,
}

impl From<&v1::Latency> for LatencyView {
    fn from(l: &v1::Latency) -> Self {
        Self {
            p50_us: l.p50_us,
            p99_us: l.p99_us,
            max_us: l.max_us,
            samples: l.samples,
        }
    }
}

impl From<&v1::Status> for StatusView {
    fn from(s: &v1::Status) -> Self {
        Self {
            state: s.state,
            error: s.error.clone(),
            packets: s.packets,
            latency_ms: s.latency_ms,
            pcap_dropped: s.pcap_dropped,
            connections: s.connections,
            frames: s.frames,
            gaps: s.gaps,
            resyncs: s.resyncs,
            messages: s.messages,
            unreadable: s.unreadable,
            unknown_opcodes: s.unknown_opcodes,
            facts: s.facts,
            facts_dropped: s.facts_dropped,
            pending_dropped: s.pending_dropped,
            bytes_out: s.bytes_out,
            decode_latency: s.decode_latency.as_ref().map(Into::into),
            output_latency: s.output_latency.as_ref().map(Into::into),
        }
    }
}

/// Why the core was stopped and restarted: a short fixed category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailReason {
    /// The core closed its output or exited.
    Exited,
    /// No `Pong` within the timeout.
    PongTimeout,
    /// No `Hello` within the timeout.
    HelloTimeout,
    /// The configure resend after `Hello` did not finish in time.
    ResendTimeout,
    /// A frame announced a length over the limit.
    FrameTooLong,
    /// The output ended inside a frame.
    Truncated,
    /// A frame did not decode.
    BadFrame,
    /// Reading or writing the pipe failed.
    Io,
    /// The core could not be started.
    SpawnFailed,
}

impl From<SessionFailure> for FailReason {
    fn from(f: SessionFailure) -> Self {
        match f {
            SessionFailure::Eof => Self::Exited,
            SessionFailure::Truncated => Self::Truncated,
            SessionFailure::TooLong(_) => Self::FrameTooLong,
            SessionFailure::Decode => Self::BadFrame,
            SessionFailure::Io => Self::Io,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind")]
pub enum SupervisorState {
    NotFound,
    Starting {
        attempt: u32,
    },
    Running {
        process_generation: String,
        /// From the core's `Hello`.
        contract_major: u32,
        core_version: String,
        dev_build: bool,
        /// `Pong`s this session has answered; a new one means a new sample.
        pongs: u64,
        /// Milliseconds since the last `Pong`, worked out when the state is
        /// read or sent, measured on `Instant`.
        pong_age_ms: Option<u64>,
        /// Round trip, in milliseconds, of the ping the last `Pong` answered.
        /// `None` if that pong arrived while the pinger was still writing.
        rtt_ms: Option<f64>,
        status: Option<Box<StatusView>>,
        /// Facts this session dropped because the front end was too slow.
        app_dropped: u64,
        /// An earlier run was cut short and its configure could not be
        /// resent; stays until the next `Configure`.
        interrupted: bool,
        /// The restarted core refused the resent configure, which was then
        /// dropped. A short code: the name of the error code the core
        /// answered with, without its prefix (such as `INVALID`); the code's
        /// number if it is not a known one; or `unexpected_answer` for an
        /// answer that is neither `Ok` nor an error. A resend the core did not
        /// answer leaves no code and keeps the configure for the next restart.
        /// Stays until the next `Configure`.
        resend_error: Option<String>,
    },
    Restarting {
        /// Last process that ended, if one has started.
        process_generation: String,
        attempt: u32,
        /// Milliseconds until the restart, worked out when the state is read
        /// or sent.
        next_in_ms: u64,
        reason: FailReason,
        last_exit: Option<i32>,
        last_stderr: Vec<String>,
        /// See `Running::interrupted`.
        interrupted: bool,
    },
    Incompatible {
        process_generation: String,
        core_major: u32,
    },
    Stopped {
        process_generation: String,
    },
}

struct Data {
    state: SupervisorState,
    subscribers: Vec<Sender<SupervisorState>>,
    /// The running session's handle, set from spawn until it ends.
    current: Option<Requester>,
    /// The last accepted `Configure`, kept for a restart.
    remembered: Option<v1::Configure>,
    /// The configure the core last acknowledged; a failed request rolls
    /// `remembered` back to this, never to another request's guess.
    confirmed: Option<v1::Configure>,
    /// A tagged source for this configure must be newer than this boundary.
    confirmed_source_after: u64,
    pending_intent: Option<u64>,
    /// Bumped on every change to `remembered`, so a rollback can tell
    /// whether something else changed it since.
    seq: u64,
    /// Identifies the current session; a helper of an older one must not
    /// publish.
    epoch: u64,
    source_generation: u64,
    source_ended: bool,
    /// The credit gate's discarded-facts count when the current session
    /// started; `app_dropped` counts only what was discarded since.
    discard_base: u64,
    /// True from Hello until the configure resend has settled and `Running`
    /// is published.
    resend_active: bool,
    /// A `Stop` arrived while the resend was active; the helper sends it
    /// after the resend, before `Running`.
    pending_stop: bool,
    /// Set once `shutdown` starts; requests then fail with `Closed`.
    shutting_down: bool,
    /// When the core last answered a `Ping`. A `Running` state with a pong
    /// age is only published right after this is set, so the age in a
    /// snapshot is worked out from it when the snapshot is taken.
    last_pong: Instant,
    /// When the restart after a failure begins; set in the same lock scope as
    /// the `Restarting` state, and `next_in_ms` in a snapshot is the time
    /// left until then.
    restart_at: Instant,
    /// A remembered configure was dropped because it cannot be resent; shown
    /// until the user sends the next `Configure`.
    interrupted: bool,
    /// See `Running::resend_error`.
    resend_error: Option<String>,
}

impl Data {
    fn new(state: SupervisorState) -> Self {
        Self {
            state,
            subscribers: Vec::new(),
            current: None,
            remembered: None,
            confirmed: None,
            confirmed_source_after: 0,
            pending_intent: None,
            seq: 0,
            epoch: 0,
            source_generation: 0,
            source_ended: false,
            discard_base: 0,
            resend_active: false,
            pending_stop: false,
            shutting_down: false,
            last_pong: Instant::now(),
            restart_at: Instant::now(),
            interrupted: false,
            resend_error: None,
        }
    }
}

/// The capture ended on its own. The remembered configure goes with it only
/// if no request is in flight (it still equals the acknowledged one); an
/// in-flight `Configure` is the user's newer intent and must survive.
fn capture_ended(d: &mut Data) {
    if d.pending_intent.is_none() && d.remembered == d.confirmed {
        d.remembered = None;
        d.seq += 1;
    }
    d.confirmed = None;
}

fn start_source(d: &mut Data, process: u64, generation: u64) -> bool {
    if process != d.epoch || generation <= d.source_generation {
        return false;
    }
    d.source_generation = generation;
    d.source_ended = false;
    true
}

fn end_source(d: &mut Data, process: u64, generation: u64) -> bool {
    if process != d.epoch {
        return false;
    }
    if generation == 0 {
        // An older core has no source tags. The synthetic source also uses
        // generation zero, including after a tagged Configure.
        let confirmed_synthetic = d.confirmed.as_ref().is_some_and(|config| {
            matches!(config.source, Some(Source::Synthetic(_)))
                && d.confirmed_source_after == d.source_generation
        });
        if d.source_generation != 0 && !confirmed_synthetic {
            return false;
        }
        capture_ended(d);
        return true;
    }
    if generation != d.source_generation || d.source_ended || generation <= d.confirmed_source_after
    {
        return false;
    }
    d.source_ended = true;
    capture_ended(d);
    true
}

fn finish_content(
    d: &Data,
    epoch: u64,
    answer: response::Body,
) -> Result<response::Body, RequestError> {
    let SupervisorState::Running {
        process_generation, ..
    } = &d.state
    else {
        return Err(RequestError::Stale);
    };
    if d.epoch != epoch || d.shutting_down || process_generation.parse::<u64>() != Ok(epoch) {
        return Err(RequestError::Stale);
    }
    Ok(answer)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn acknowledge_source(
    data: Arc<Mutex<Data>>,
    epoch: u64,
    seq: Option<u64>,
    configure: Option<v1::Configure>,
) -> impl FnOnce() + Send {
    move || {
        let mut d = lock(&data);
        if d.epoch != epoch {
            return;
        }
        if d.pending_intent == seq {
            d.pending_intent = None;
        }
        // The previous run drains before OK. The matching reply separates
        // its final source generation from the new source's first event.
        d.confirmed_source_after = d.source_generation;
        d.confirmed = configure;
    }
}

/// The state as it is now: a snapshot stores the moment of an event, so the
/// pong age and the restart countdown are worked out again at read time.
fn aged(d: &Data) -> SupervisorState {
    let mut s = d.state.clone();
    match &mut s {
        SupervisorState::Running {
            pong_age_ms: Some(age),
            ..
        } => {
            *age = d.last_pong.elapsed().as_millis() as u64;
        }
        SupervisorState::Restarting { next_in_ms, .. } => {
            *next_in_ms = d
                .restart_at
                .saturating_duration_since(Instant::now())
                .as_millis() as u64;
        }
        _ => {}
    }
    s
}

fn publish(d: &mut Data, state: SupervisorState) {
    d.state = state.clone();
    d.subscribers.retain(|s| s.send(state.clone()).is_ok());
}

fn set_state(data: &Mutex<Data>, state: SupervisorState) {
    publish(&mut lock(data), state);
}

fn set_stopped(data: &Mutex<Data>) {
    let mut d = lock(data);
    let process_generation = d.epoch.saturating_sub(1).to_string();
    publish(&mut d, SupervisorState::Stopped { process_generation });
}

/// The user sent a new `Configure`: the earlier run's notices end, in the
/// current state too.
fn clear_notices(d: &mut Data) {
    if !d.interrupted && d.resend_error.is_none() {
        return;
    }
    d.interrupted = false;
    d.resend_error = None;
    let mut s = aged(d);
    match &mut s {
        SupervisorState::Running {
            interrupted,
            resend_error,
            ..
        } => {
            *interrupted = false;
            *resend_error = None;
        }
        SupervisorState::Restarting { interrupted, .. } => *interrupted = false,
        _ => return,
    }
    publish(d, s);
}

enum Ctl {
    /// Ask the core to shut down, then kill it after the timeout.
    Shutdown,
    /// Kill the core at once.
    Kill,
}

pub struct Supervisor {
    data: Arc<Mutex<Data>>,
    ctl: Sender<Ctl>,
    thread: Mutex<Option<JoinHandle<()>>>,
    credit: Arc<Credit>,
}

type Sink = Arc<dyn Fn(Forwarded) + Send + Sync>;

/// Starts supervising. `path == None` means the core was not found: the state
/// is `NotFound` and nothing is started.
///
/// `credit` is the gate the forwarder waits on before each delivery. The
/// supervisor releases the gate when it shuts down.
pub fn start(
    path: Option<PathBuf>,
    args: Vec<String>,
    timeouts: Timeouts,
    sink: Sink,
    credit: Arc<Credit>,
) -> Supervisor {
    let initial = if path.is_some() {
        SupervisorState::Starting { attempt: 1 }
    } else {
        SupervisorState::NotFound
    };
    let data = Arc::new(Mutex::new(Data::new(initial)));
    let (ctl, ctl_rx) = mpsc::channel();
    let ctx = Ctx {
        data: data.clone(),
        ctl: ctl_rx,
        path,
        args,
        timeouts,
        sink,
        credit: credit.clone(),
    };
    let thread = thread::spawn(move || ctx.run());
    Supervisor {
        data,
        ctl,
        thread: Mutex::new(Some(thread)),
        credit,
    }
}

impl Supervisor {
    pub fn state(&self) -> SupervisorState {
        aged(&lock(&self.data))
    }

    /// A channel that gets the current state at once and every later change.
    pub fn subscribe_state(&self) -> Receiver<SupervisorState> {
        let (tx, rx) = mpsc::channel();
        let mut d = lock(&self.data);
        let _ = tx.send(aged(&d));
        d.subscribers.push(tx);
        rx
    }

    /// Sends a request to the running core.
    ///
    /// `Configure` and `Stop` change the remembered configure before they
    /// are sent and are rolled back if the core does not answer `Ok`, so a
    /// restart racing with the request still sees the user's intent.
    /// While restarting, `Configure` replaces the remembered configure and
    /// succeeds; the restarted core gets it. While starting it returns
    /// `NotRunning` and changes nothing. `Stop` while starting or restarting
    /// forgets the remembered configure and succeeds, so the restarted core
    /// stays idle.
    pub fn request(
        &self,
        body: request::Body,
        timeout: Duration,
    ) -> Result<response::Body, RequestError> {
        let is_stop = matches!(body, request::Body::Stop(_));
        let (requester, undo, epoch) = {
            let mut d = lock(&self.data);
            if d.shutting_down {
                return Err(RequestError::Closed);
            }
            match d.state {
                SupervisorState::Running { .. } => {}
                SupervisorState::Restarting { .. }
                    if matches!(body, request::Body::Configure(_)) =>
                {
                    if let request::Body::Configure(c) = body {
                        clear_notices(&mut d);
                        d.remembered = Some(c);
                        d.seq += 1;
                    }
                    return Ok(response::Body::Ok(v1::Ok {}));
                }
                SupervisorState::Starting { .. } | SupervisorState::Restarting { .. }
                    if is_stop =>
                {
                    d.remembered = None;
                    d.confirmed = None;
                    d.seq += 1;
                    if d.resend_active {
                        d.pending_stop = true;
                    }
                    return Ok(response::Body::Ok(v1::Ok {}));
                }
                _ => return Err(RequestError::NotRunning),
            }
            let requester = d.current.clone().ok_or(RequestError::NotRunning)?;
            let new = match &body {
                request::Body::Configure(c) => Some(Some(c.clone())),
                request::Body::Stop(_) => Some(None),
                _ => None,
            };
            if matches!(body, request::Body::Configure(_)) {
                clear_notices(&mut d);
            }
            let undo = new.map(|n| {
                d.remembered = n.clone();
                d.seq += 1;
                d.pending_intent = Some(d.seq);
                (n, d.seq)
            });
            (requester, undo, d.epoch)
        };
        let Some((new, seq)) = undo else {
            let content = matches!(body, request::Body::Content(_));
            let answer = requester.request(body, timeout)?;
            return if content {
                finish_content(&lock(&self.data), epoch, answer)
            } else {
                Ok(answer)
            };
        };
        let result = requester.request_with_ack(
            body,
            timeout,
            acknowledge_source(self.data.clone(), epoch, Some(seq), new),
        );
        if !matches!(result, Ok(response::Body::Ok(_))) {
            let mut d = lock(&self.data);
            if d.epoch != epoch {
                return result;
            }
            if d.pending_intent == Some(seq) {
                d.pending_intent = None;
            }
            if d.seq == seq {
                // Back to what the core last acknowledged, only if nothing
                // newer has changed `remembered` since.
                d.remembered = d.confirmed.clone();
                d.seq += 1;
            }
        }
        result
    }

    /// Asks the core to shut down, kills it if it is still alive after
    /// `timeouts.shutdown`, and ends supervision with state `Stopped`.
    ///
    /// Requests in flight fail with `Closed` at once and later ones are
    /// refused, so the bounded wait starts without queueing behind them. The
    /// credit gate is released so a stuck forwarder cannot hold anything up.
    pub fn shutdown(&self) {
        let current = {
            let mut d = lock(&self.data);
            d.shutting_down = true;
            d.current.clone()
        };
        if let Some(r) = current {
            r.reject_requests();
        }
        self.credit.close();
        let _ = self.ctl.send(Ctl::Shutdown);
        self.join();
    }

    fn join(&self) {
        let thread = lock(&self.thread).take();
        if let Some(t) = thread {
            let _ = t.join();
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if lock(&self.thread).is_some() {
            let _ = self.ctl.send(Ctl::Kill);
            self.credit.close();
            self.join();
        }
    }
}

struct Ctx {
    data: Arc<Mutex<Data>>,
    ctl: Receiver<Ctl>,
    path: Option<PathBuf>,
    args: Vec<String>,
    timeouts: Timeouts,
    sink: Sink,
    credit: Arc<Credit>,
}

/// How one run of the core ended.
enum End {
    /// Shutdown or kill was requested; the core is gone.
    Stop,
    Incompatible(u32),
    /// The core file does not exist; not retried.
    NotFound,
    Failed {
        /// How long the core was running, if it got as far as `Running`.
        ran: Option<Duration>,
        exit: Option<i32>,
        stderr: Vec<String>,
        reason: FailReason,
    },
}

fn is_live(c: &v1::Configure) -> bool {
    matches!(c.source, Some(Source::Live(_)))
}

impl Ctx {
    fn run(mut self) {
        let mut starts: u32 = 0;
        if self.path.is_none() {
            // Nothing to start and nothing to retry: wait to be stopped.
            let _ = self.ctl.recv();
            set_stopped(&self.data);
            return;
        }
        loop {
            starts += 1;
            set_state(&self.data, SupervisorState::Starting { attempt: starts });
            match self.run_once() {
                End::Stop => break,
                End::NotFound => {
                    set_state(&self.data, SupervisorState::NotFound);
                    let _ = self.ctl.recv();
                    break;
                }
                End::Incompatible(core_major) => {
                    let mut d = lock(&self.data);
                    let process_generation = d.epoch.saturating_sub(1).to_string();
                    publish(
                        &mut d,
                        SupervisorState::Incompatible {
                            process_generation,
                            core_major,
                        },
                    );
                    drop(d);
                    // Never restarted: wait to be stopped.
                    let _ = self.ctl.recv();
                    break;
                }
                End::Failed {
                    ran,
                    exit,
                    stderr,
                    reason,
                } => {
                    if let Some(ran) = ran {
                        self.timeouts.backoff.ran_for(ran);
                    }
                    let delay = self.timeouts.backoff.next_delay();
                    log::warn!(
                        target: "supervisor",
                        "the core failed ({reason:?}); restarting in {} ms",
                        delay.as_millis()
                    );
                    {
                        let mut d = lock(&self.data);
                        d.restart_at = Instant::now() + delay;
                        let interrupted = d.interrupted;
                        let process_generation = d.epoch.saturating_sub(1).to_string();
                        publish(
                            &mut d,
                            SupervisorState::Restarting {
                                process_generation,
                                attempt: starts + 1,
                                next_in_ms: delay.as_millis() as u64,
                                reason,
                                last_exit: exit,
                                last_stderr: stderr,
                                interrupted,
                            },
                        );
                    }
                    match self.ctl.recv_timeout(delay) {
                        Err(RecvTimeoutError::Timeout) => {}
                        Ok(_) | Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
        }
        set_stopped(&self.data);
    }

    fn run_once(&mut self) -> End {
        let path = self.path.clone().expect("path checked by run");
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        let process = match spawn(&path, &args) {
            Ok(p) => p,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                log::error!(target: "supervisor", "the core file is missing");
                return End::NotFound;
            }
            Err(e) => {
                log::error!(target: "supervisor", "cannot start the core: {e}");
                self.drop_unresendable();
                return End::Failed {
                    ran: None,
                    exit: None,
                    stderr: Vec::new(),
                    reason: FailReason::SpawnFailed,
                };
            }
        };
        let epoch = {
            let mut d = lock(&self.data);
            d.epoch += 1;
            d.discard_base = self.credit.discarded_facts();
            d.resend_active = false;
            d.pending_stop = false;
            // The new core starts idle; the resend confirms the configure.
            d.confirmed = None;
            d.confirmed_source_after = 0;
            d.pending_intent = None;
            d.source_generation = 0;
            d.source_ended = false;
            d.epoch
        };
        let data = self.data.clone();
        let sink = self.sink.clone();
        let session = session::start(
            process,
            epoch,
            Box::new(move |event| {
                let mut d = lock(&data);
                match event {
                    SourceLifecycle::Started(generation) => start_source(&mut d, epoch, generation),
                    SourceLifecycle::Ended(generation) => end_source(&mut d, epoch, generation),
                }
            }),
            Box::new(move |f| sink(f)),
            Limits::new(self.credit.clone()),
        );
        lock(&self.data).current = Some(session.requester());
        let started = Instant::now();
        let out = self.watch(&session, started, epoch);
        match out {
            Watched::Stop => End::Stop,
            Watched::Incompatible(m) => {
                session.kill();
                End::Incompatible(m)
            }
            Watched::Failed {
                running_since,
                reason,
            } => {
                // Kill first: it reaps the process, so the exit code is known.
                session.kill();
                let exit = session.try_wait().ok().flatten().and_then(|s| s.code());
                thread::sleep(STDERR_SETTLE);
                self.drop_unresendable();
                End::Failed {
                    ran: running_since.map(|t| t.elapsed()),
                    exit,
                    stderr: session.stderr_tail(),
                    reason,
                }
            }
        }
    }

    /// Drops a remembered configure that cannot be resent (a recording or a
    /// synthetic run) and marks the run as interrupted.
    fn drop_unresendable(&self) {
        let mut d = lock(&self.data);
        if d.remembered.as_ref().is_some_and(|c| !is_live(c)) {
            d.remembered = None;
            d.confirmed = None;
            d.seq += 1;
            d.interrupted = true;
        }
    }

    fn watch(&self, session: &Session, started: Instant, epoch: u64) -> Watched {
        let t = &self.timeouts;
        let mut hello: Option<v1::Hello> = None;
        let mut running_since: Option<Instant> = None;
        let mut last_pong = started;
        let mut pongs: u64 = 0;
        let sent: SentPings = Arc::new(Mutex::new(HashMap::new()));
        // Dropping this when `watch` returns ends the helper's ping loop.
        let mut _pinger_guard: Option<Sender<()>> = None;
        // The helper signals here once `Running` is published.
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let mut ready = false;
        let mut hello_at = started;
        // Once this session is over, its helper must not publish or write
        // shared state; bumping the epoch under the lock ensures that.
        // Detach the requester at the same time. Running can still be visible
        // until the process is reaped and the next state is published.
        let end_epoch = || {
            let mut d = lock(&self.data);
            d.current = None;
            d.epoch += 1;
        };
        loop {
            match self.ctl.try_recv() {
                Ok(Ctl::Shutdown) => {
                    end_epoch();
                    self.graceful(session);
                    return Watched::Stop;
                }
                Ok(Ctl::Kill) | Err(mpsc::TryRecvError::Disconnected) => {
                    end_epoch();
                    session.kill();
                    return Watched::Stop;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if !ready && ready_rx.try_recv().is_ok() {
                // The pong deadline starts when `Running` is published, not
                // while the resend is still waiting for the core.
                ready = true;
                let now = Instant::now();
                running_since = Some(now);
                last_pong = now;
            }
            match session.inbound().recv_timeout(POLL) {
                Ok(Inbound::Hello(h)) => {
                    if hello.is_some() {
                        continue;
                    }
                    if h.contract_major != CONTRACT_MAJOR {
                        log::warn!(target: "supervisor", "the core speaks contract {}", h.contract_major);
                        end_epoch();
                        return Watched::Incompatible(h.contract_major);
                    }
                    hello_at = Instant::now();
                    let (stop, stop_rx) = mpsc::channel::<()>();
                    self.start_helper(session, &h, epoch, stop_rx, sent.clone(), ready_tx.clone());
                    _pinger_guard = Some(stop);
                    hello = Some(h);
                }
                Ok(Inbound::Pong { id, status }) => {
                    let Some(h) = &hello else { continue };
                    last_pong = Instant::now();
                    pongs += 1;
                    // `try_lock`: the pinger holds the lock while it writes, and a
                    // write must never stall this thread. A pong that finds the
                    // lock taken just has no round-trip time.
                    let rtt = sent.try_lock().ok().and_then(|mut s| {
                        let at = s.remove(&id);
                        // Older pings will not be answered any more.
                        s.retain(|k, _| *k > id);
                        at.map(|t| t.elapsed().as_secs_f64() * 1000.0)
                    });
                    let mut d = lock(&self.data);
                    d.last_pong = last_pong;
                    let app_dropped = session.app_dropped()
                        + self.credit.discarded_facts().saturating_sub(d.discard_base);
                    let interrupted = d.interrupted;
                    let resend_error = d.resend_error.clone();
                    publish(
                        &mut d,
                        SupervisorState::Running {
                            process_generation: epoch.to_string(),
                            contract_major: h.contract_major,
                            core_version: h.core_version.clone(),
                            dev_build: h.dev_build,
                            pongs,
                            // Aged when read; see `aged`.
                            pong_age_ms: Some(0),
                            rtt_ms: rtt,
                            status: Some(Box::new(StatusView::from(&status))),
                            app_dropped,
                            interrupted,
                            resend_error,
                        },
                    );
                }
                Ok(Inbound::Failed(f)) => {
                    if let SessionFailure::TooLong(n) = f {
                        log::warn!(target: "supervisor", "a frame announced {n} bytes");
                    }
                    end_epoch();
                    return Watched::Failed {
                        running_since,
                        reason: f.into(),
                    };
                }
                Err(RecvTimeoutError::Disconnected) => {
                    end_epoch();
                    return Watched::Failed {
                        running_since,
                        reason: FailReason::Exited,
                    };
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let late = if hello.is_none() {
                (started.elapsed() > t.hello).then_some(FailReason::HelloTimeout)
            } else if !ready {
                // Resend and a pending stop are each bounded by half a pong
                // timeout; twice the timeout covers both with room to spare.
                (hello_at.elapsed() > t.pong * 2).then_some(FailReason::ResendTimeout)
            } else {
                (last_pong.elapsed() > t.pong).then_some(FailReason::PongTimeout)
            };
            if let Some(reason) = late {
                end_epoch();
                return Watched::Failed {
                    running_since,
                    reason,
                };
            }
        }
    }

    /// Starts the helper thread for a session that said hello. It resends
    /// the remembered live configure and waits for the answer, then sends a
    /// `Stop` that arrived meanwhile, and only then publishes `Running` and
    /// begins pinging. All writes to the core happen on this thread, so a
    /// core that stops reading stdin cannot hold up the state machine, which
    /// still enforces the pong deadline and can kill the session.
    fn start_helper(
        &self,
        session: &Session,
        hello: &v1::Hello,
        epoch: u64,
        stop_rx: Receiver<()>,
        sent: SentPings,
        ready: Sender<()>,
    ) {
        let h = Helper {
            req: session.requester(),
            data: self.data.clone(),
            epoch,
            hello: hello.clone(),
            credit: self.credit.clone(),
            wait: self.timeouts.pong / 2,
            every: self.timeouts.ping_every,
            stop_rx,
            sent,
            ready,
        };
        thread::spawn(move || h.run());
    }

    /// Sends `Shutdown`, waits up to `timeouts.shutdown` for the core to
    /// exit, then kills it. The request goes out from a helper thread so a
    /// core that no longer reads stdin cannot delay the kill.
    fn graceful(&self, session: &Session) {
        let req = session.requester();
        let wait = self.timeouts.shutdown;
        thread::spawn(move || {
            let _ = req.request_final(request::Body::Shutdown(v1::Shutdown {}), wait);
        });
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            if matches!(session.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(POLL);
        }
        session.kill();
    }
}

enum Watched {
    Stop,
    Incompatible(u32),
    Failed {
        running_since: Option<Instant>,
        reason: FailReason,
    },
}

type SentPings = Arc<Mutex<HashMap<u64, Instant>>>;

struct Helper {
    req: Requester,
    data: Arc<Mutex<Data>>,
    epoch: u64,
    hello: v1::Hello,
    credit: Arc<Credit>,
    wait: Duration,
    every: Duration,
    stop_rx: Receiver<()>,
    sent: SentPings,
    ready: Sender<()>,
}

/// Why a request to the core was not accepted.
enum NotAccepted {
    /// The core answered with an error or something other than `Ok`; the
    /// code is short and fixed (see `Running::resend_error`).
    Refused(String),
    /// No answer: it timed out, or the session ended first (the core died
    /// or the pipe broke).
    NoAnswer,
}

impl Helper {
    fn run(self) {
        let resend = {
            let mut d = lock(&self.data);
            if d.epoch != self.epoch {
                return;
            }
            d.resend_active = true;
            d.pending_stop = false;
            // A remembered recording can only be one the user sent while the
            // core was restarting; one that ran before was dropped on failure.
            d.remembered.clone()
        };
        if let Some(cfg) = resend {
            let sent = self.send(
                "resend",
                request::Body::Configure(cfg.clone()),
                Some(cfg.clone()),
            );
            let mut d = lock(&self.data);
            if d.epoch == self.epoch {
                match sent {
                    Ok(()) => {}
                    Err(NotAccepted::Refused(code)) => {
                        // The core looked at it and said no: forget it, so it
                        // is not resent on every restart, and tell the user.
                        if d.remembered.as_ref() == Some(&cfg) {
                            d.remembered = None;
                            d.seq += 1;
                        }
                        d.resend_error = Some(code);
                    }
                    // No answer is not a refusal. A core that died is
                    // restarted, and a stuck one misses its pongs and is
                    // restarted too; either way the next core gets the
                    // remembered configure. A slow one may still apply it.
                    Err(NotAccepted::NoAnswer) => {}
                }
            }
        }
        loop {
            // Checking for a pending stop and publishing happen in one
            // critical section, so a `Stop` is never lost in between.
            let stop = {
                let mut d = lock(&self.data);
                if d.epoch != self.epoch {
                    return;
                }
                if d.pending_stop {
                    d.pending_stop = false;
                    true
                } else {
                    d.resend_active = false;
                    if matches!(d.state, SupervisorState::Starting { .. }) {
                        let state = SupervisorState::Running {
                            process_generation: self.epoch.to_string(),
                            contract_major: self.hello.contract_major,
                            core_version: self.hello.core_version.clone(),
                            dev_build: self.hello.dev_build,
                            pongs: 0,
                            pong_age_ms: None,
                            rtt_ms: None,
                            status: None,
                            app_dropped: self.req.app_dropped()
                                + self.credit.discarded_facts().saturating_sub(d.discard_base),
                            interrupted: d.interrupted,
                            resend_error: d.resend_error.clone(),
                        };
                        publish(&mut d, state);
                    }
                    false
                }
            };
            if !stop {
                break;
            }
            let _ = self.send("stop", request::Body::Stop(v1::Stop {}), None);
        }
        let _ = self.ready.send(());
        loop {
            {
                // Held across the send so the pong handler can find the entry.
                let mut s = lock(&self.sent);
                let at = Instant::now();
                let id = self.req.send_ping();
                s.insert(id, at);
            }
            match self.stop_rx.recv_timeout(self.every) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => return,
            }
        }
    }

    /// Sends a request. A refusal, a wrong answer or no answer is logged and
    /// returned; nothing from the core's own text is kept.
    fn send(
        &self,
        what: &str,
        body: request::Body,
        configure: Option<v1::Configure>,
    ) -> Result<(), NotAccepted> {
        let on_ok = acknowledge_source(self.data.clone(), self.epoch, None, configure);
        let code = match self.req.request_with_ack(body, self.wait, on_ok) {
            Ok(response::Body::Ok(_)) => return Ok(()),
            Ok(response::Body::Error(e)) => match v1::ErrorCode::try_from(e.code) {
                Ok(c) => c
                    .as_str_name()
                    .trim_start_matches("ERROR_CODE_")
                    .to_string(),
                Err(_) => e.code.to_string(),
            },
            Ok(_) => "unexpected_answer".to_string(),
            Err(e) => {
                log::warn!(target: "supervisor", "the {what} request got no answer: {e:?}");
                return Err(NotAccepted::NoAnswer);
            }
        };
        log::warn!(target: "supervisor", "the core refused the {what} request: {code}");
        Err(NotAccepted::Refused(code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configure(device: &str) -> v1::Configure {
        v1::Configure {
            source: Some(Source::Live(v1::LiveSource {
                device: device.into(),
            })),
            ..Default::default()
        }
    }

    fn data() -> Data {
        Data::new(SupervisorState::Stopped {
            process_generation: "0".into(),
        })
    }

    fn running() -> Data {
        let mut d = Data::new(SupervisorState::Running {
            process_generation: "1".into(),
            contract_major: CONTRACT_MAJOR,
            core_version: String::new(),
            dev_build: false,
            pongs: 0,
            pong_age_ms: None,
            rtt_ms: None,
            status: None,
            app_dropped: 0,
            interrupted: false,
            resend_error: None,
        });
        d.epoch = 1;
        d
    }

    #[test]
    fn content_refused_during_session_teardown() {
        // The watch loop timed out, but teardown has not published Restarting.
        let mut d = running();
        d.epoch += 1;
        let answer = response::Body::Content(v1::ContentReply::default());
        assert!(matches!(
            finish_content(&d, d.epoch, answer),
            Err(RequestError::Stale)
        ));
    }

    #[test]
    fn stale_process_drops_reply() {
        let mut d = running();
        let reply = || response::Body::Content(v1::ContentReply::default());
        assert_eq!(finish_content(&d, 1, reply()).unwrap(), reply());
        assert!(finish_content(&d, 0, reply()).is_err());
        d.shutting_down = true;
        assert!(finish_content(&d, 1, reply()).is_err());
    }

    #[test]
    fn ignores_old_session_facts_and_capture_ended() {
        let mut d = data();
        start_source(&mut d, 0, 1);
        d.remembered = Some(configure("new"));
        d.confirmed = d.remembered.clone();
        start_source(&mut d, 0, 2);
        assert!(!end_source(&mut d, 0, 1));
        assert_eq!(d.confirmed, Some(configure("new")));
        // Configure was acknowledged before its SourceStarted reached us.
        d.confirmed_source_after = 2;
        assert!(!end_source(&mut d, 0, 2));
        assert_eq!(d.confirmed, Some(configure("new")));
        start_source(&mut d, 0, 3);
        assert!(!end_source(&mut d, 0, 2));
        d.epoch = 1;
        d.source_generation = 0;
        start_source(&mut d, 1, 3);
        assert!(!end_source(&mut d, 0, 3));
        assert_eq!(d.confirmed, Some(configure("new")));
        assert!(end_source(&mut d, 1, 3));
        assert!(d.confirmed.is_none());
    }

    #[test]
    fn capture_ended_clears_an_acknowledged_configure() {
        let mut d = data();
        d.remembered = Some(configure("a"));
        d.confirmed = Some(configure("a"));
        capture_ended(&mut d);
        assert!(d.remembered.is_none());
        assert!(d.confirmed.is_none());
    }

    #[test]
    fn capture_ended_keeps_a_configure_still_in_flight() {
        let mut d = data();
        d.confirmed = Some(configure("old"));
        d.remembered = Some(configure("new"));
        capture_ended(&mut d);
        assert_eq!(d.remembered, Some(configure("new")));
        assert!(d.confirmed.is_none());
    }
}
