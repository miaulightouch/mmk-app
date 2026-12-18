use mmk_lib::sidecar::process::spawn;
use mmk_proto::read_frame;
use mmk_proto::v1::{envelope::Body, event::Body as EventBody};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

fn fake_core() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_fake-core"))
}

/// True if the process with this id has exited (or can no longer be opened).
fn gone_within(pid: u32, limit: Duration) -> bool {
    // SAFETY: plain Win32 calls on a handle opened and closed here.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return true;
        };
        let r = WaitForSingleObject(h, limit.as_millis() as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

/// The process id the fake core wrote to its log file, last one if several.
fn logged_pid(log: &Path) -> Option<u32> {
    std::fs::read_to_string(log)
        .ok()?
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("pid ")?.parse().ok())
}

#[test]
fn spawn_reads_hello_and_job_close_kills_the_child() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("core.log");
    let args = ["normal", "--log", log.to_str().expect("utf-8 path")];
    let mut core = spawn(fake_core(), &args).expect("spawn");
    let (stdin, mut stdout, _stderr) = core.take_io();

    let env = read_frame(&mut stdout).expect("frame").expect("not eof");
    let Some(Body::Event(ev)) = env.body else {
        panic!("expected an event");
    };
    assert!(matches!(ev.body, Some(EventBody::Hello(_))));
    // The core writes its id before it says hello.
    let pid = logged_pid(&log).expect("the core logged its id");

    // Keep stdin open so only the job closing can end the child.
    let _keep = stdin;
    let started = Instant::now();
    drop(core);
    assert!(
        gone_within(pid, Duration::from_secs(2)),
        "core still alive {:?} after drop",
        started.elapsed()
    );
}

mod session {
    use super::fake_core;
    use mmk_lib::sidecar::credit::Credit;
    use mmk_lib::sidecar::process::spawn;
    use mmk_lib::sidecar::session::{Forwarded, Inbound, Limits, Session, SessionFailure, start};
    use mmk_proto::v1::{
        self, configure::Source, event::Body as EventBody, request::Body as ReqBody,
        response::Body as RespBody,
    };
    use prost::Message;
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(10);

    /// Default limits around a gate that never waits.
    fn limits() -> Limits {
        Limits::new(Arc::new(Credit::new(usize::MAX)))
    }

    fn session_with(mode: &str, limits: Limits, sink: Box<dyn Fn(Forwarded) + Send>) -> Session {
        let core = spawn(fake_core(), &[mode]).expect("spawn");
        start(
            core,
            1,
            Box::new(|_| true),
            sink,
            limits,
            Default::default(),
        )
    }

    fn collecting_sink() -> (Box<dyn Fn(Forwarded) + Send>, Receiver<Forwarded>) {
        let (tx, rx) = mpsc::channel();
        (
            Box::new(move |f| {
                let _ = tx.send(f);
            }),
            rx,
        )
    }

    fn synthetic(facts_per_sec: u32, fact_bytes: u32, seconds: u32) -> ReqBody {
        ReqBody::Configure(v1::Configure {
            source: Some(Source::Synthetic(v1::SyntheticSource {
                facts_per_sec,
                fact_bytes,
                seconds,
            })),
            ..Default::default()
        })
    }

    fn decode(f: &Forwarded) -> EventBody {
        v1::Event::decode(&f.event[..])
            .expect("event")
            .body
            .expect("body")
    }

    fn next_failure(s: &Session) -> SessionFailure {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if let Inbound::Failed(f) = s.inbound().recv_timeout(left).expect("a failure") {
                return f;
            }
        }
    }

    #[test]
    fn meter_retains_batches_dropped_by_the_forwarder() {
        let core = spawn(fake_core(), &["meter"]).unwrap();
        let mut limits = Limits::new(Arc::new(Credit::new(0)));
        limits.forward_bytes = 1;
        let meter = Arc::new(Mutex::new(mmk_lib::meter::Meter::default()));
        let s = start(
            core,
            1,
            Box::new(|_| true),
            Box::new(|_| {}),
            limits,
            meter.clone(),
        );
        let req = s.requester();
        let cfg = v1::Configure {
            source: Some(Source::Live(v1::LiveSource::default())),
            ..Default::default()
        };
        assert!(matches!(
            req.request(ReqBody::Configure(cfg), WAIT),
            Ok(RespBody::Ok(_))
        ));
        // Configure OK precedes the stream. Wait for the end before issuing
        // the Ping so its counters can be attributed to this source.
        assert!(matches!(
            req.request(ReqBody::ListDevices(v1::ListDevices {}), WAIT),
            Ok(RespBody::Error(_))
        ));
        {
            let meter = meter.lock().unwrap();
            let ended = meter.session(meter.current().unwrap()).unwrap();
            assert!(ended.ended);
            assert!(!ended.complete());
        }
        assert!(matches!(
            req.request(ReqBody::Ping(v1::Ping {}), WAIT),
            Ok(RespBody::Pong(_))
        ));
        assert!(s.app_dropped() > 0);
        let snapshot = {
            let meter = meter.lock().unwrap();
            meter.session(meter.current().unwrap()).unwrap().clone()
        };
        assert!(snapshot.complete());
        assert_eq!(snapshot.facts().count(), 5122);
    }

    #[test]
    fn parked_diagnostics_are_bounded() {
        let (sink, events) = collecting_sink();
        let credit = Arc::new(Credit::new(0));
        let s = session_with("diagnostics", Limits::new(credit.clone()), sink);
        let hello = events.recv_timeout(WAIT).unwrap();
        assert!(matches!(decode(&hello), EventBody::Hello(_)));
        // Hello exhausts the gate. The reader must keep handling requests
        // through the entire burst before we release any credit.
        let pong = s
            .requester()
            .request(ReqBody::Ping(v1::Ping {}), WAIT)
            .unwrap();
        assert!(matches!(pong, RespBody::Pong(_)));
        credit.set_listening(false);
        let mut pending_diagnostics = 0;
        let mut repeated = 0;
        let mut starts = vec![];
        loop {
            let item = events.recv_timeout(WAIT).unwrap();
            match decode(&item) {
                EventBody::Diagnostic(d) => {
                    assert_eq!(Some(&item.source_watermark), starts.last());
                    pending_diagnostics += 1;
                    if d.model == 0 {
                        repeated += 1;
                    }
                }
                EventBody::SourceStarted(start) => starts.push(start.source_generation),
                EventBody::CaptureEnded(end) => {
                    assert_eq!(end.source_generation, 2);
                    break;
                }
                _ => panic!("unexpected event"),
            }
        }
        assert_eq!(starts, [1, 2]);
        assert_eq!(repeated, 2, "coalesce only within a source");
        let diagnostic_limit = 256;
        assert!(pending_diagnostics <= diagnostic_limit);
    }

    #[test]
    fn request_gets_its_own_response() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("normal", limits(), sink);
        let (a, b) = (s.requester(), s.requester());
        // `ListDevices` is unsupported by the fake; `Stop` is answered `Ok`.
        let ha = thread::spawn(move || a.request(ReqBody::ListDevices(v1::ListDevices {}), WAIT));
        let hb = thread::spawn(move || b.request(ReqBody::Stop(v1::Stop {}), WAIT));
        let ra = ha.join().unwrap().expect("response a");
        let rb = hb.join().unwrap().expect("response b");
        assert!(matches!(ra, RespBody::Error(e) if e.code == v1::ErrorCode::Unsupported as i32));
        assert!(matches!(rb, RespBody::Ok(_)));
    }

    #[test]
    fn events_are_forwarded_in_order() {
        let (sink, rx) = collecting_sink();
        let s = session_with("normal", limits(), sink);
        let r = s
            .requester()
            .request(synthetic(1000, 64, 1), WAIT)
            .expect("configure");
        assert!(matches!(r, RespBody::Ok(_)));

        let mut next_seq = 0u64;
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let f = rx.recv_timeout(left).expect("event before the deadline");
            let body = decode(&f);
            if let EventBody::Facts(batch) = &body {
                for fact in &batch.facts {
                    let Some(v1::fact::Body::Synthetic(sf)) = &fact.body else {
                        panic!("not synthetic");
                    };
                    assert_eq!(sf.seq, next_seq);
                    next_seq += 1;
                }
            }
            if matches!(body, EventBody::CaptureEnded(_)) {
                break;
            }
        }
        assert_eq!(next_seq, 1000);
        assert_eq!(s.app_dropped(), 0);
    }

    #[test]
    fn slow_sink_drops_fact_batches_but_keeps_pongs() {
        let received = Arc::new(Mutex::new(0u64));
        let (ended_tx, ended_rx) = mpsc::channel();
        let sink: Box<dyn Fn(Forwarded) + Send> = {
            let received = received.clone();
            Box::new(move |f| {
                thread::sleep(Duration::from_millis(50));
                match decode(&f) {
                    EventBody::Facts(b) => *received.lock().unwrap() += b.facts.len() as u64,
                    EventBody::CaptureEnded(_) => {
                        let _ = ended_tx.send(());
                    }
                    _ => {}
                }
            })
        };
        let limits = Limits {
            forward_bytes: 64 * 1024,
            ..limits()
        };
        let s = session_with("normal", limits, sink);
        let r = s
            .requester()
            .request(synthetic(20_000, 256, 2), WAIT)
            .expect("configure");
        assert!(matches!(r, RespBody::Ok(_)));

        let started = Instant::now();
        let mut pongs = 0;
        while started.elapsed() < Duration::from_millis(2200) {
            let id = s.requester().send_ping();
            // Far above a healthy answer, far below a stall behind the sink.
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match s.inbound().recv_timeout(left) {
                    Ok(Inbound::Pong { id: got, .. }) if got == id => break,
                    Ok(Inbound::Failed(f)) => panic!("session failed: {f:?}"),
                    Ok(_) => {}
                    Err(_) => panic!("no pong for ping {id} within 3 s"),
                }
            }
            pongs += 1;
            thread::sleep(Duration::from_millis(200));
        }
        assert!(pongs >= 5, "only {pongs} pongs");

        ended_rx.recv_timeout(WAIT).expect("CaptureEnded forwarded");
        assert!(s.app_dropped() > 0, "nothing was dropped");
        assert_eq!(*received.lock().unwrap() + s.app_dropped(), 40_000);
    }

    #[test]
    fn bad_length_fails_session() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("bad-length", limits(), sink);
        assert!(matches!(
            next_failure(&s),
            SessionFailure::TooLong(4_294_967_295)
        ));
    }

    #[test]
    fn half_frame_is_truncated() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("half-frame", limits(), sink);
        assert!(matches!(next_failure(&s), SessionFailure::Truncated));
    }

    #[test]
    fn only_the_first_failure_is_reported() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("half-frame", limits(), sink);
        assert!(matches!(next_failure(&s), SessionFailure::Truncated));
        // The core is gone: this write fails, which must not report again.
        let deadline = Instant::now() + WAIT;
        while s.try_wait().expect("try_wait").is_none() {
            assert!(Instant::now() < deadline, "core did not exit");
            thread::sleep(Duration::from_millis(10));
        }
        s.requester().send_ping();
        let _ = s
            .requester()
            .request(ReqBody::Stop(v1::Stop {}), Duration::from_millis(200));
        let mut extra = 0;
        while let Ok(m) = s.inbound().recv_timeout(Duration::from_millis(300)) {
            if matches!(m, Inbound::Failed(_)) {
                extra += 1;
            }
        }
        assert_eq!(extra, 0, "later failures must not be sent");
    }

    #[test]
    fn kill_discards_queued_events() {
        let count = Arc::new(Mutex::new(0u64));
        let sink: Box<dyn Fn(Forwarded) + Send> = {
            let count = count.clone();
            Box::new(move |_| {
                thread::sleep(Duration::from_millis(100));
                *count.lock().unwrap() += 1;
            })
        };
        let s = session_with("normal", limits(), sink);
        s.requester()
            .request(synthetic(5_000, 256, 5), WAIT)
            .expect("configure");
        thread::sleep(Duration::from_millis(600));
        s.kill();
        // Let a call already in progress finish, then nothing may follow.
        thread::sleep(Duration::from_millis(400));
        let after_kill = *count.lock().unwrap();
        assert!(after_kill > 0, "the sink never ran");
        thread::sleep(Duration::from_millis(800));
        assert_eq!(*count.lock().unwrap(), after_kill, "delivered after kill");
    }

    #[test]
    fn a_panicking_sink_does_not_stop_forwarding() {
        let first = Arc::new(Mutex::new(true));
        let (ended_tx, ended_rx) = mpsc::channel();
        let sink: Box<dyn Fn(Forwarded) + Send> = Box::new(move |f| {
            if std::mem::replace(&mut *first.lock().unwrap(), false) {
                panic!("sink failure for the test");
            }
            if matches!(decode(&f), EventBody::CaptureEnded(_)) {
                let _ = ended_tx.send(());
            }
        });
        let s = session_with("normal", limits(), sink);
        s.requester()
            .request(synthetic(1000, 16, 1), WAIT)
            .expect("configure");
        ended_rx
            .recv_timeout(WAIT)
            .expect("CaptureEnded after the panic");
    }

    #[test]
    fn an_unacknowledged_front_end_stops_forwarding_and_facts_are_dropped() {
        let delivered = Arc::new(Mutex::new(0usize));
        let sink: Box<dyn Fn(Forwarded) + Send> = {
            let delivered = delivered.clone();
            Box::new(move |f| *delivered.lock().unwrap() += f.event.len())
        };
        let limits = Limits {
            forward_bytes: 256 * 1024,
            credit: Arc::new(Credit::new(64 * 1024)),
            ..limits()
        };
        let s = session_with("normal", limits, sink);
        s.requester()
            .request(synthetic(20_000, 256, 2), WAIT)
            .expect("configure");
        thread::sleep(Duration::from_millis(1500));
        // About 10 MB were produced; nothing was acknowledged.
        let got = *delivered.lock().unwrap();
        assert!(got < 1024 * 1024, "delivered {got} bytes without any ack");
        assert!(s.app_dropped() > 0, "nothing was dropped");
        // The reader is not held up: a ping is still answered.
        let id = s.requester().send_ping();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match s.inbound().recv_timeout(left).expect("a pong") {
                Inbound::Pong { id: got, .. } if got == id => break,
                _ => {}
            }
        }
        // Killing releases the waiting forwarder.
        let started = Instant::now();
        s.kill();
        drop(s);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stderr_is_kept() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("normal", limits(), sink);
        let deadline = Instant::now() + WAIT;
        while !s
            .stderr_tail()
            .iter()
            .any(|l| l.contains("fake-core normal start"))
        {
            assert!(Instant::now() < deadline, "stderr line never arrived");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

mod supervisor {
    use super::{fake_core, gone_within};
    use mmk_lib::sidecar::backoff::Backoff;
    use mmk_lib::sidecar::credit::Credit;
    use mmk_lib::sidecar::session::{Forwarded, RequestError};
    use mmk_lib::sidecar::supervisor::{FailReason, Supervisor, SupervisorState, Timeouts, start};
    use mmk_proto::CONTRACT_MAJOR;
    use mmk_proto::v1::{
        self, configure::Source, request::Body as ReqBody, response::Body as RespBody,
    };
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::mpsc::Receiver;
    use std::thread;
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(10);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A gate that never waits.
    fn unlimited() -> Arc<Credit> {
        Arc::new(Credit::new(usize::MAX))
    }

    fn timeouts(base: u64) -> Timeouts {
        Timeouts {
            hello: ms(1000),
            ping_every: ms(100),
            pong: ms(500),
            shutdown: ms(500),
            backoff: Backoff::new(ms(base), ms(400.max(base)), Duration::from_secs(2)),
        }
    }

    struct Harness {
        meter: Arc<std::sync::Mutex<mmk_lib::meter::Meter>>,
        sup: Supervisor,
        rx: Receiver<SupervisorState>,
        seen: Vec<SupervisorState>,
        log: PathBuf,
        _dir: tempfile::TempDir,
    }

    impl Harness {
        fn new(mode: &str, t: Timeouts) -> Self {
            Self::with_args(mode, t, &[])
        }

        fn with_args(mode: &str, t: Timeouts, extra: &[&str]) -> Self {
            Self::build(mode, t, extra, unlimited())
        }

        fn with_credit(mode: &str, t: Timeouts, credit: Arc<Credit>) -> Self {
            Self::build(mode, t, &[], credit)
        }

        fn build(mode: &str, t: Timeouts, extra: &[&str], credit: Arc<Credit>) -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let log = dir.path().join("core.log");
            let mut args = vec![
                mode.to_string(),
                "--log".to_string(),
                log.to_string_lossy().into_owned(),
            ];
            args.extend(extra.iter().map(|a| a.to_string()));
            let sink: Arc<dyn Fn(Forwarded) + Send + Sync> = Arc::new(|_| {});
            let meter = Arc::new(std::sync::Mutex::new(mmk_lib::meter::Meter::default()));
            let sup = start(
                Some(fake_core().to_path_buf()),
                args,
                t,
                sink,
                credit,
                meter.clone(),
            );
            let rx = sup.subscribe_state();
            Self {
                sup,
                meter,
                rx,
                seen: Vec::new(),
                log,
                _dir: dir,
            }
        }

        /// Reads states until one matches; every state read is kept in `seen`.
        fn wait(
            &mut self,
            limit: Duration,
            pred: impl Fn(&SupervisorState) -> bool,
        ) -> SupervisorState {
            let deadline = Instant::now() + limit;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                let s = self
                    .rx
                    .recv_timeout(left)
                    .unwrap_or_else(|_| panic!("no matching state; saw {:?}", self.seen));
                self.seen.push(s.clone());
                if pred(&s) {
                    return s;
                }
            }
        }

        fn running(&mut self) -> SupervisorState {
            self.wait(WAIT, |s| matches!(s, SupervisorState::Running { .. }))
        }

        fn starts(&self) -> usize {
            std::fs::read_to_string(&self.log)
                .map(|s| s.lines().filter(|l| l.starts_with("pid ")).count())
                .unwrap_or(0)
        }

        fn wait_starts(&self, n: usize) {
            let deadline = Instant::now() + WAIT;
            while self.starts() < n {
                assert!(Instant::now() < deadline, "only {} starts", self.starts());
                thread::sleep(ms(20));
            }
        }

        /// What the running core has done so far: the lines the fake core
        /// logged since its last start.
        fn core_log(&self) -> Vec<String> {
            let text = std::fs::read_to_string(&self.log).unwrap_or_default();
            let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
            if let Some(start) = lines.iter().rposition(|l| l.starts_with("pid ")) {
                lines.drain(..start);
            }
            lines
        }

        fn core_did(&self, what: &str) -> bool {
            self.core_log().iter().any(|l| l.contains(what))
        }

        /// The id of the running core, from its log.
        fn core_pid(&self) -> u32 {
            super::logged_pid(&self.log).expect("a core that logged its id")
        }

        fn configure(&self, source: Source) {
            let body = ReqBody::Configure(v1::Configure {
                source: Some(source),
                ..Default::default()
            });
            let r = self.sup.request(body, WAIT).expect("configure");
            assert!(matches!(r, RespBody::Ok(_)));
        }

        fn kill_core(&self) {
            let pid = self.core_pid();
            let st = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .expect("taskkill");
            assert!(st.success());
        }
    }

    fn synthetic(facts_per_sec: u32, fact_bytes: u32, seconds: u32) -> ReqBody {
        ReqBody::Configure(v1::Configure {
            source: Some(Source::Synthetic(v1::SyntheticSource {
                facts_per_sec,
                fact_bytes,
                seconds,
            })),
            ..Default::default()
        })
    }

    fn live() -> Source {
        Source::Live(v1::LiveSource::default())
    }

    fn tagged_live(device: &str) -> Source {
        Source::Live(v1::LiveSource {
            device: device.into(),
        })
    }

    fn after_core_events(h: &Harness) {
        let reply = h
            .sup
            .request(ReqBody::ListDevices(v1::ListDevices {}), WAIT)
            .expect("barrier");
        assert!(matches!(reply, RespBody::Error(_)));
    }

    fn region_request(region: v1::Region) -> ReqBody {
        ReqBody::Configure(v1::Configure {
            source: Some(tagged_live("wait")),
            client: Some(v1::Client {
                region: region as i32,
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    fn slow_meter() -> Harness {
        let mut h = Harness::with_args(
            "meter",
            Timeouts {
                pong: WAIT,
                ..timeouts(50)
            },
            &["--configure-delay-ms", "150"],
        );
        h.running();
        h
    }

    #[test]
    fn meter_applies_late_success_without_accepting_a_late_refusal() {
        let mut h = slow_meter();
        let req = |region, t| h.sup.request(region_request(region), t);
        assert!(matches!(req(v1::Region::Tw, WAIT), Ok(RespBody::Ok(_))));
        after_core_events(&h);
        assert!(matches!(
            req(v1::Region::Jp, ms(5)),
            Err(RequestError::Timeout)
        ));
        after_core_events(&h);
        let key = h.meter.lock().unwrap().current().unwrap();
        let refused = ReqBody::Configure(v1::Configure {
            source: Some(tagged_live("refuse")),
            ..Default::default()
        });
        assert!(matches!(
            h.sup.request(refused, ms(5)),
            Err(RequestError::Timeout)
        ));
        after_core_events(&h);
        {
            let meter = h.meter.lock().unwrap();
            assert_eq!(meter.current(), Some(key));
            let current = meter.session(key).unwrap();
            assert_eq!(current.region, v1::Region::Jp as i32);
            assert!(!current.ended);
        }
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        after_core_events(&h);
        let meter = h.meter.lock().unwrap();
        let restarted = meter.current().unwrap();
        assert_ne!(restarted.process, key.process);
        assert_eq!(
            meter.session(restarted).unwrap().region,
            v1::Region::Jp as i32
        );
    }

    #[test]
    fn meter_late_stop_seals_the_source_and_prevents_resend() {
        let mut h = slow_meter();
        h.configure(tagged_live("wait"));
        after_core_events(&h);
        // Queue Stop behind a slow refusal so the reader sees its Ok
        // only after both callers have stopped waiting.
        let refused = ReqBody::Configure(v1::Configure {
            source: Some(tagged_live("refuse")),
            ..Default::default()
        });
        assert!(matches!(
            h.sup.request(refused, ms(5)),
            Err(RequestError::Timeout)
        ));
        assert!(matches!(
            h.sup.request(ReqBody::Stop(v1::Stop {}), ms(5)),
            Err(RequestError::Timeout)
        ));
        after_core_events(&h);
        let key = h.meter.lock().unwrap().current().unwrap();
        assert!(h.meter.lock().unwrap().session(key).unwrap().ended);
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        after_core_events(&h);
        assert!(!h.core_did("configure"));
    }

    #[test]
    fn meter_applies_both_orders_of_overlapping_source_requests() {
        let h = slow_meter();
        for stop_last in [true, false] {
            // Keep both requests in flight behind a delayed refusal. Their
            // order is fixed even when the test threads are scheduled differently.
            let blocker = ReqBody::Configure(v1::Configure {
                source: Some(tagged_live("refuse")),
                ..Default::default()
            });
            let region = if stop_last {
                v1::Region::Tw
            } else {
                v1::Region::Jp
            };
            let mut pair = [region_request(region), ReqBody::Stop(v1::Stop {})];
            if !stop_last {
                pair.reverse();
            }
            for body in [blocker].into_iter().chain(pair) {
                assert!(matches!(
                    h.sup.request(body, ms(1)),
                    Err(RequestError::Timeout)
                ));
            }
            after_core_events(&h);
            let meter = h.meter.lock().unwrap();
            let current = meter.session(meter.current().unwrap()).unwrap();
            assert_eq!(current.ended, stop_last);
            assert_eq!(current.region, region as i32);
        }
    }

    #[test]
    fn meter_concurrent_source_changes_follow_the_core_write_order() {
        let mut h = Harness::new(
            "meter",
            Timeouts {
                pong: WAIT,
                ..timeouts(50)
            },
        );
        h.running();
        for reverse in [false, true] {
            for _ in 0..12 {
                let [mut a, mut b] = [region_request(v1::Region::Jp), ReqBody::Stop(v1::Stop {})];
                if reverse {
                    std::mem::swap(&mut a, &mut b);
                }
                let gate = std::sync::Barrier::new(2);
                thread::scope(|scope| {
                    let send = |body| {
                        gate.wait();
                        assert!(matches!(h.sup.request(body, WAIT), Ok(RespBody::Ok(_))));
                    };
                    scope.spawn(move || send(a));
                    send(b);
                });
                after_core_events(&h);
                let log = h.core_log();
                let stopped = log.last().unwrap() == "stop";
                let meter = h.meter.lock().unwrap();
                let current = meter.session(meter.current().unwrap()).unwrap();
                assert_eq!(current.ended, stopped);
                assert_eq!(current.region, v1::Region::Jp as i32);
            }
        }
    }

    fn wait_for_core_note(h: &Harness, note: &str) {
        let deadline = Instant::now() + WAIT;
        while !h.core_did(note) {
            assert!(
                Instant::now() < deadline,
                "missing {note}: {:?}",
                h.core_log()
            );
            thread::sleep(ms(5));
        }
    }

    #[test]
    fn meter_stop_survives_late_resend_ok_and_exit_before_stop_ack() {
        let mut h = Harness::new(
            "meter",
            Timeouts {
                pong: ms(2000),
                ..timeouts(50)
            },
        );
        h.running();
        h.configure(tagged_live("defer-resend"));
        after_core_events(&h);
        h.kill_core();
        h.wait(WAIT, is_restarting);
        wait_for_core_note(&h, "deferred resend");
        assert!(matches!(h.sup.state(), SupervisorState::Starting { .. }));
        assert!(matches!(
            h.sup.request(ReqBody::Stop(v1::Stop {}), WAIT),
            Ok(RespBody::Ok(_))
        ));
        // The helper waits for the resend, times out and sends Stop.
        // The fake then acknowledges only the resend and exits.
        h.wait(WAIT, is_restarting);
        h.running();
        after_core_events(&h);
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn meter_stop_survives_busy_and_exit_before_stop_ack() {
        let mut h = Harness::new(
            "meter",
            Timeouts {
                pong: WAIT,
                ..timeouts(50)
            },
        );
        h.running();
        h.configure(tagged_live("wait"));
        after_core_events(&h);
        for _ in 0..7 {
            let hold = ReqBody::Configure(v1::Configure {
                source: Some(tagged_live("hold")),
                ..Default::default()
            });
            assert!(matches!(
                h.sup.request(hold, Duration::ZERO),
                Err(RequestError::Timeout)
            ));
        }
        thread::scope(|scope| {
            let stop = scope.spawn(|| h.sup.request(ReqBody::Stop(v1::Stop {}), WAIT));
            wait_for_core_note(&h, "holding stop");
            assert!(matches!(
                h.sup.request(region_request(v1::Region::Jp), WAIT),
                Err(RequestError::Busy)
            ));
            h.kill_core();
            assert!(matches!(stop.join().unwrap(), Err(RequestError::Closed)));
        });
        h.wait(WAIT, is_restarting);
        h.running();
        after_core_events(&h);
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn meter_limits_unanswered_source_requests_without_dropping_accepted_acks() {
        let h = slow_meter();
        assert!(matches!(
            h.sup.request(region_request(v1::Region::Tw), ms(1)),
            Err(RequestError::Timeout)
        ));
        let mut rejected = false;
        for _ in 0..16 {
            match h.sup.request(ReqBody::Stop(v1::Stop {}), Duration::ZERO) {
                Err(RequestError::Timeout) => {}
                Err(RequestError::Busy) => {
                    rejected = true;
                    break;
                }
                r => panic!("unexpected response {r:?}"),
            }
        }
        assert!(rejected);
        after_core_events(&h);
        let key = h.meter.lock().unwrap().current().unwrap();
        assert!(h.meter.lock().unwrap().session(key).unwrap().ended);
        h.configure(tagged_live("wait"));
    }

    #[test]
    fn meter_keeps_complete_stream_before_credit() {
        use mmk_proto::v1::fact::Body;
        let mut h = Harness::with_credit("meter", timeouts(50), Arc::new(Credit::new(0)));
        h.running();
        for device in ["end", "wait"] {
            h.configure(tagged_live(device));
            after_core_events(&h);
            let key = h.meter.lock().unwrap().current().unwrap();
            if device == "wait" {
                let refused = h
                    .sup
                    .request(
                        ReqBody::Configure(v1::Configure {
                            source: Some(tagged_live("refuse")),
                            ..Default::default()
                        }),
                        WAIT,
                    )
                    .unwrap();
                assert!(matches!(refused, RespBody::Error(_)));
                assert!(!h.meter.lock().unwrap().session(key).unwrap().ended);
                let reply = h.sup.request(ReqBody::Stop(v1::Stop {}), WAIT).unwrap();
                assert!(matches!(reply, RespBody::Ok(_)));
            }
            let session = h.meter.lock().unwrap().session(key).unwrap().clone();
            assert!(session.ended);
            let mut hits = 0;
            let mut casts = 0;
            for fact in session.facts() {
                match &fact.body {
                    Some(Body::Hit(hit)) => {
                        hits += 1;
                        assert_eq!(hit.hit_id, hits);
                    }
                    Some(Body::SkillCast(_)) => {
                        assert_eq!(hits, 4097);
                        casts += 1;
                    }
                    _ => panic!("unexpected fact"),
                }
            }
            assert_eq!((hits, casts), (4097, 1025));
        }
    }

    #[test]
    fn meter_distinguishes_core_loss_from_ui_backlog() {
        let credit = Arc::new(Credit::new(0));
        let mut h = Harness::with_credit("meter", timeouts(50), credit.clone());
        h.running();
        h.configure(tagged_live("end"));
        after_core_events(&h);
        let reply = h.sup.request(ReqBody::Ping(v1::Ping {}), WAIT).unwrap();
        assert!(matches!(reply, RespBody::Pong(_)));
        credit.add_discarded_facts(42);
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    app_dropped: 42,
                    ..
                }
            )
        });
        let first = h.meter.lock().unwrap().current().unwrap();
        {
            let meter = h.meter.lock().unwrap();
            let ui_only = meter.session(first).unwrap();
            assert!(!ui_only.incomplete);
            assert!(ui_only.complete());
        }
        h.configure(tagged_live("loss"));
        h.wait(WAIT, |s| {
            matches!(s, SupervisorState::Running { status: Some(status), .. }
                if status.facts_dropped > 0)
        });
        let meter = h.meter.lock().unwrap();
        let core_loss = meter.session(meter.current().unwrap()).unwrap();
        assert!(core_loss.incomplete);
        assert!(meter.session(first).unwrap().complete());
    }

    #[test]
    fn an_old_source_reset_and_end_before_ok_keep_the_new_configure() {
        let mut h = Harness::new("tagged-configure", timeouts(50));
        h.running();
        h.configure(tagged_live("initial"));
        after_core_events(&h);
        h.configure(tagged_live("continues"));
        after_core_events(&h);
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        assert!(
            h.core_did("tagged continues"),
            "the new Configure must be resent"
        );
    }

    #[test]
    fn the_new_source_end_after_ok_clears_its_configure() {
        let mut h = Harness::new("tagged-configure", timeouts(50));
        h.running();
        h.configure(tagged_live("initial"));
        after_core_events(&h);
        h.configure(tagged_live("finishes"));
        after_core_events(&h);
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        assert!(
            !h.core_did("tagged finishes"),
            "the completed Configure must not be resent"
        );
    }

    fn recording() -> Source {
        Source::Recording(v1::RecordingSource::default())
    }

    fn is_restarting(s: &SupervisorState) -> bool {
        matches!(s, SupervisorState::Restarting { .. })
    }

    #[test]
    fn reaches_running_and_pongs() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        let first = h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        let SupervisorState::Running {
            pongs: first_pongs, ..
        } = first
        else {
            unreachable!()
        };
        let next = h.wait(ms(3000), |s| {
            matches!(s, SupervisorState::Running { pongs, rtt_ms: Some(_), .. }
                    if *pongs > first_pongs)
        });
        let SupervisorState::Running {
            rtt_ms,
            status,
            contract_major,
            core_version,
            ..
        } = next
        else {
            unreachable!()
        };
        assert!(rtt_ms.is_some());
        assert!(status.is_some());
        // What the core said in its hello stays in the state for a page that
        // subscribes later.
        assert_eq!(contract_major, CONTRACT_MAJOR);
        assert_eq!(core_version, "fake");
    }

    #[test]
    fn a_state_read_later_reports_the_age_of_the_last_pong() {
        // Pings are far apart, so after the first pong the age can only grow.
        let t = Timeouts {
            ping_every: ms(10_000),
            pong: ms(5000),
            ..timeouts(50)
        };
        let mut h = Harness::new("normal", t);
        h.running();
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(600));
        let SupervisorState::Running {
            pong_age_ms: Some(age),
            ..
        } = h.sup.state()
        else {
            panic!("expected a running core with a pong");
        };
        assert!(age >= 600, "pong age {age} ms did not grow with the wait");
    }

    #[test]
    fn a_restart_countdown_read_later_is_shorter() {
        let t = Timeouts {
            backoff: Backoff::new(ms(1500), ms(1500), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("exit-now", t);
        h.wait(WAIT, is_restarting);
        let waited = Instant::now();
        thread::sleep(ms(600));
        // Taken before the read, so it never exceeds the time the state aged.
        let spent = waited.elapsed().as_millis() as u64;
        let SupervisorState::Restarting { next_in_ms, .. } = h.sup.state() else {
            panic!("expected a restart wait");
        };
        assert!(
            spent >= 600 && next_in_ms + spent <= 1500,
            "countdown {next_in_ms} ms was not reduced by the {spent} ms wait"
        );
    }

    #[test]
    fn a_new_subscriber_first_sees_the_aged_pong() {
        let t = Timeouts {
            ping_every: ms(10_000),
            pong: ms(5000),
            ..timeouts(50)
        };
        let mut h = Harness::new("normal", t);
        h.running();
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(600));
        let first = h.sup.subscribe_state().recv_timeout(WAIT).expect("a state");
        let SupervisorState::Running {
            pong_age_ms: Some(age),
            ..
        } = first
        else {
            panic!("expected a running core with a pong");
        };
        assert!(
            age >= 600,
            "first pong age {age} ms did not include the wait"
        );
    }

    #[test]
    fn wrong_major_is_incompatible_and_not_restarted() {
        let mut h = Harness::new("wrong-major", timeouts(50));
        let s = h.wait(WAIT, |s| matches!(s, SupervisorState::Incompatible { .. }));
        assert!(matches!(
            s,
            SupervisorState::Incompatible { core_major: 2, .. }
        ));
        thread::sleep(ms(2000));
        assert_eq!(h.starts(), 1);
        assert!(matches!(
            h.sup.state(),
            SupervisorState::Incompatible { core_major: 2, .. }
        ));
    }

    fn restart_reason(s: SupervisorState) -> FailReason {
        let SupervisorState::Restarting { reason, .. } = s else {
            panic!("not restarting: {s:?}");
        };
        reason
    }

    #[test]
    fn no_hello_restarts() {
        let mut h = Harness::new("no-hello", timeouts(50));
        let s = h.wait(WAIT, is_restarting);
        assert_eq!(restart_reason(s), FailReason::HelloTimeout);
        h.wait_starts(3);
    }

    #[test]
    fn no_pong_restarts() {
        let mut h = Harness::new("no-pong", timeouts(50));
        h.running();
        let s = h.wait(WAIT, is_restarting);
        assert_eq!(restart_reason(s), FailReason::PongTimeout);
        h.wait_starts(3);
    }

    #[test]
    fn a_bad_frame_length_restarts_the_core() {
        let mut h = Harness::new("bad-length", timeouts(50));
        let s = h.wait(WAIT, is_restarting);
        assert_eq!(restart_reason(s), FailReason::FrameTooLong);
        h.wait_starts(2);
    }

    #[test]
    fn a_half_frame_restarts_the_core() {
        let mut h = Harness::new("half-frame", timeouts(50));
        let s = h.wait(WAIT, is_restarting);
        assert_eq!(restart_reason(s), FailReason::Truncated);
        h.wait_starts(2);
    }

    #[test]
    fn exit_restarts_with_backoff() {
        let mut h = Harness::new("exit-now", timeouts(50));
        h.wait_starts(3);
        // Waits grow: 50, 100, 200 ms, then the cap.
        let mut delays = Vec::new();
        while delays.len() < 3 {
            if let SupervisorState::Restarting {
                next_in_ms,
                last_exit,
                reason,
                ..
            } = h.wait(WAIT, is_restarting)
            {
                assert_eq!(last_exit, Some(3));
                assert_eq!(reason, FailReason::Exited);
                delays.push(next_in_ms);
            }
        }
        assert_eq!(delays, vec![50, 100, 200]);
    }

    #[test]
    fn reload_cannot_replace_an_existing_source_or_retry_a_refusal() {
        use mmk_lib::sidecar::supervisor::InitialSource;
        for mode in ["normal", "refuse-configure"] {
            let mut h = Harness::new(mode, timeouts(50));
            h.running();
            assert_eq!(h.sup.initial_source(), InitialSource::Fresh);
            let first = h
                .sup
                .request_initial(region_request(v1::Region::Jp), WAIT)
                .unwrap();
            assert_eq!(matches!(first, RespBody::Ok(_)), mode == "normal");
            h.sup
                .request_initial(region_request(v1::Region::Tw), WAIT)
                .unwrap();
            assert_eq!(
                h.sup.initial_source(),
                if mode == "normal" {
                    InitialSource::Configured
                } else {
                    InitialSource::Inactive
                }
            );
            assert_eq!(
                h.core_log()
                    .iter()
                    .filter(|line| line.contains("configure live"))
                    .count(),
                1
            );
        }
    }

    #[test]
    fn live_refusal_reaches_a_reloaded_page_and_survives_a_restart_until_retry() {
        use mmk_lib::sidecar::supervisor::InitialSource;
        let mut h = slow_meter();
        let refused = ReqBody::Configure(v1::Configure {
            source: Some(tagged_live("refuse")),
            ..Default::default()
        });
        let page = thread::scope(|scope| {
            let request = scope.spawn(|| h.sup.request_initial(refused, WAIT));
            let deadline = Instant::now() + WAIT;
            while h.sup.initial_source() == InitialSource::Fresh {
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            assert_eq!(h.sup.initial_source(), InitialSource::Configured);
            let page = h.sup.subscribe_state();
            assert!(matches!(request.join().unwrap(), Ok(RespBody::Error(_))));
            page
        });
        let live_error = |s| serde_json::to_value(s).unwrap()["live_error"].clone();
        assert_eq!(live_error(h.sup.state()), "INVALID");
        assert!(page.try_iter().any(|s| live_error(s) == "INVALID"));
        h.kill_core();
        h.wait(WAIT, is_restarting);
        assert_eq!(live_error(h.running()), "INVALID");
        assert!(!h.core_did("configure"));
        h.configure(tagged_live("wait"));
        assert!(live_error(h.sup.state()).is_null());
    }

    #[test]
    fn startup_cannot_replace_a_test_source() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        h.configure(recording());
        h.sup
            .request_initial(region_request(v1::Region::Jp), WAIT)
            .unwrap();
        assert!(!h.core_did("configure live"));
    }

    #[test]
    fn live_configure_is_resent_after_restart() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        h.configure(live());
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        let deadline = Instant::now() + WAIT;
        while !h.core_did("configure live") {
            assert!(Instant::now() < deadline, "configure was not resent");
            thread::sleep(ms(20));
        }
    }

    #[test]
    fn recording_is_not_resent_and_marked_interrupted() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        h.configure(recording());
        h.kill_core();
        let s = h.wait(WAIT, is_restarting);
        assert!(matches!(
            s,
            SupervisorState::Restarting {
                interrupted: true,
                ..
            }
        ));
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(300));
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn stop_clears_remembered_configure() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        h.configure(live());
        let r = h
            .sup
            .request(ReqBody::Stop(v1::Stop {}), WAIT)
            .expect("stop");
        assert!(matches!(r, RespBody::Ok(_)));
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(300));
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn configure_during_backoff_replaces_the_remembered_one() {
        // A long wait so the request lands inside the backoff window.
        let t = Timeouts {
            backoff: Backoff::new(ms(1500), ms(1500), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("normal", t);
        h.running();
        h.configure(live());
        h.kill_core();
        h.wait(WAIT, is_restarting);
        let body = ReqBody::Configure(v1::Configure {
            source: Some(recording()),
            ..Default::default()
        });
        let r = h
            .sup
            .request(body, WAIT)
            .expect("accepted while restarting");
        assert!(matches!(r, RespBody::Ok(_)));
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        let deadline = Instant::now() + WAIT;
        while !h.core_did("configure recording") {
            assert!(Instant::now() < deadline, "the new configure was lost");
            thread::sleep(ms(20));
        }
        assert!(!h.core_did("configure live"), "the old configure came back");
    }

    #[test]
    fn a_configure_the_restarted_core_refuses_is_dropped_and_reported() {
        let t = Timeouts {
            backoff: Backoff::new(ms(1500), ms(1500), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("refuse-configure", t);
        h.running();
        h.kill_core();
        h.wait(WAIT, is_restarting);
        // Taken while restarting; the core that starts next refuses it.
        h.configure(live());
        let s = h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    resend_error: Some(_),
                    ..
                }
            )
        });
        let SupervisorState::Running { resend_error, .. } = s else {
            unreachable!()
        };
        assert_eq!(resend_error.as_deref(), Some("INVALID"));
        // It is forgotten: the next restart does not send it again.
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        thread::sleep(ms(300));
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn a_new_configure_clears_the_resend_error() {
        let t = Timeouts {
            backoff: Backoff::new(ms(1500), ms(1500), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("refuse-configure", t);
        h.running();
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.configure(live());
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    resend_error: Some(_),
                    ..
                }
            )
        });
        // This core refuses the new one as well, but the old notice ends at once.
        let body = ReqBody::Configure(v1::Configure {
            source: Some(live()),
            ..Default::default()
        });
        let r = h.sup.request(body, WAIT).expect("an answer");
        assert!(matches!(r, RespBody::Error(_)));
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    resend_error: None,
                    ..
                }
            )
        });
    }

    #[test]
    fn a_core_that_dies_during_the_resend_does_not_lose_the_configure() {
        // A wait long enough for the request to land inside it.
        let t = Timeouts {
            backoff: Backoff::new(ms(1000), ms(1000), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("exit-on-first-configure", t);
        h.running();
        h.kill_core();
        h.wait(WAIT, is_restarting);
        // The second core exits on the resent configure; the third is healthy.
        h.configure(live());
        h.wait_starts(3);
        // The third core is sent the configure again, not left idle.
        let deadline = Instant::now() + WAIT;
        while !h.core_did("configure live") {
            assert!(Instant::now() < deadline, "{:?}", h.core_log());
            thread::sleep(ms(20));
        }
        let s = h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        assert!(
            matches!(
                s,
                SupervisorState::Running {
                    resend_error: None,
                    ..
                }
            ),
            "{s:?}"
        );
        assert_eq!(h.starts(), 3);
    }

    #[test]
    fn the_interrupted_notice_stays_until_the_next_configure() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        h.configure(recording());
        h.kill_core();
        h.wait(WAIT, is_restarting);
        // The restarted core is running again, and the notice is still there.
        let s = h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        assert!(matches!(
            s,
            SupervisorState::Running {
                interrupted: true,
                ..
            }
        ));
        thread::sleep(ms(300));
        assert!(matches!(
            h.sup.state(),
            SupervisorState::Running {
                interrupted: true,
                ..
            }
        ));
        // A new configure ends it, in the state sent at once.
        h.configure(live());
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    interrupted: false,
                    ..
                }
            )
        });
        assert!(matches!(
            h.sup.state(),
            SupervisorState::Running {
                interrupted: false,
                ..
            }
        ));
    }

    #[test]
    fn shutdown_ends_a_core_that_obeys_before_the_timeout() {
        let t = Timeouts {
            shutdown: Duration::from_secs(5),
            ..timeouts(50)
        };
        let mut h = Harness::new("normal", t);
        h.running();
        let pid = h.core_pid();
        let rx = std::mem::replace(&mut h.rx, std::sync::mpsc::channel().1);
        let started = Instant::now();
        h.sup.shutdown();
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "waited for the timeout: {:?}",
            started.elapsed()
        );
        assert!(gone_within(pid, ms(1000)));
        let last = rx.try_iter().last().expect("states");
        assert!(matches!(last, SupervisorState::Stopped { .. }), "{last:?}");
    }

    #[test]
    fn shutdown_kills_a_core_that_ignores_it() {
        let mut h = Harness::new("ignore-shutdown", timeouts(50));
        h.running();
        let pid = h.core_pid();
        let rx = std::mem::replace(&mut h.rx, std::sync::mpsc::channel().1);
        let started = Instant::now();
        h.sup.shutdown();
        assert!(started.elapsed() >= ms(500), "killed before the timeout");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert!(gone_within(pid, ms(1000)));
        let last = rx.try_iter().last().expect("states");
        assert!(matches!(last, SupervisorState::Stopped { .. }), "{last:?}");
    }

    #[test]
    fn shutdown_during_backoff_stops() {
        let t = Timeouts {
            backoff: Backoff::new(ms(5000), ms(5000), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("exit-now", t);
        h.wait(WAIT, is_restarting);
        let started = Instant::now();
        let rx = std::mem::replace(&mut h.rx, std::sync::mpsc::channel().1);
        h.sup.shutdown();
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(matches!(
            rx.try_iter().last(),
            Some(SupervisorState::Stopped { .. })
        ));
    }

    #[test]
    fn missing_core_is_not_found() {
        let sink: Arc<dyn Fn(Forwarded) + Send + Sync> = Arc::new(|_| {});
        let sup = start(
            None,
            vec![],
            timeouts(50),
            sink,
            unlimited(),
            Default::default(),
        );
        let rx = sup.subscribe_state();
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if matches!(
                rx.recv_timeout(left).expect("state"),
                SupervisorState::NotFound
            ) {
                break;
            }
        }
        assert!(matches!(sup.state(), SupervisorState::NotFound));
        assert!(matches!(
            sup.request(ReqBody::Stop(v1::Stop {}), ms(100)),
            Err(RequestError::NotRunning)
        ));
    }

    fn log_index(h: &Harness, what: &str) -> Option<usize> {
        h.core_log().iter().position(|l| l == what)
    }

    #[test]
    fn stop_during_backoff_keeps_the_restart_idle() {
        let t = Timeouts {
            backoff: Backoff::new(ms(1500), ms(1500), Duration::from_secs(60)),
            ..timeouts(50)
        };
        let mut h = Harness::new("normal", t);
        h.running();
        h.configure(live());
        h.kill_core();
        h.wait(WAIT, is_restarting);
        let r = h
            .sup
            .request(ReqBody::Stop(v1::Stop {}), WAIT)
            .expect("stop during backoff");
        assert!(matches!(r, RespBody::Ok(_)));
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(300));
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn a_stop_on_running_is_not_overtaken_by_the_resend() {
        let mut h = Harness::new("normal", timeouts(50));
        h.running();
        h.configure(live());
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        let r = h
            .sup
            .request(ReqBody::Stop(v1::Stop {}), WAIT)
            .expect("stop");
        assert!(matches!(r, RespBody::Ok(_)));
        let deadline = Instant::now() + WAIT;
        loop {
            if let (Some(c), Some(s)) = (log_index(&h, "configure live"), log_index(&h, "stop")) {
                assert!(c < s, "stop reached the core before the resend");
                break;
            }
            assert!(Instant::now() < deadline, "{:?}", h.core_log());
            thread::sleep(ms(20));
        }
    }

    #[test]
    fn a_missing_core_file_is_not_found_and_not_retried() {
        let sink: Arc<dyn Fn(Forwarded) + Send + Sync> = Arc::new(|_| {});
        let missing = fake_core().with_file_name("no-such-core.exe");
        let sup = start(
            Some(missing),
            vec![],
            timeouts(50),
            sink,
            unlimited(),
            Default::default(),
        );
        let rx = sup.subscribe_state();
        let mut seen = Vec::new();
        let deadline = Instant::now() + WAIT;
        while !matches!(seen.last(), Some(SupervisorState::NotFound)) {
            let left = deadline.saturating_duration_since(Instant::now());
            seen.push(rx.recv_timeout(left).expect("state"));
        }
        thread::sleep(ms(500));
        assert!(
            rx.try_iter().next().is_none(),
            "state changed after NotFound"
        );
        assert!(!seen.iter().any(is_restarting));
    }

    #[test]
    fn a_failed_stop_does_not_restore_an_unacknowledged_configure() {
        // The core is busy with the configure for seconds, so neither the
        // configure nor the stop gets an answer within its timeout.
        // A long pong timeout so the busy core is not killed meanwhile.
        let t = Timeouts {
            pong: Duration::from_secs(10),
            ..timeouts(50)
        };
        let mut h = Harness::with_args("normal", t, &["--configure-delay-ms", "3000"]);
        h.running();
        thread::scope(|s| {
            let sup = &h.sup;
            let a = s.spawn(move || {
                let body = ReqBody::Configure(v1::Configure {
                    source: Some(live()),
                    ..Default::default()
                });
                sup.request(body, ms(800))
            });
            thread::sleep(ms(150));
            let stop = h.sup.request(ReqBody::Stop(v1::Stop {}), ms(200));
            assert!(matches!(stop, Err(RequestError::Timeout)), "{stop:?}");
            let first = a.join().unwrap();
            assert!(matches!(first, Err(RequestError::Timeout)), "{first:?}");
        });
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(300));
        assert!(!h.core_did("configure"), "{:?}", h.core_log());
    }

    #[test]
    fn a_slow_resend_does_not_get_a_healthy_core_killed() {
        let mut h = Harness::with_args("normal", timeouts(50), &["--configure-delay-ms", "200"]);
        h.running();
        h.configure(live());
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.wait(WAIT, |s| {
            matches!(
                s,
                SupervisorState::Running {
                    pong_age_ms: Some(_),
                    ..
                }
            )
        });
        thread::sleep(ms(1200));
        assert!(
            matches!(h.sup.state(), SupervisorState::Running { .. }),
            "{:?}",
            h.sup.state()
        );
        assert_eq!(h.starts(), 2);
    }

    #[test]
    fn shutdown_fails_an_in_flight_request_at_once() {
        // The core sits on the configure for seconds, so only the shutdown
        // can end the request before its own timeout.
        let t = Timeouts {
            pong: Duration::from_secs(10),
            ..timeouts(50)
        };
        let mut h = Harness::with_args("normal", t, &["--configure-delay-ms", "3000"]);
        h.running();
        thread::scope(|s| {
            let sup = &h.sup;
            let a = s.spawn(move || {
                let body = ReqBody::Configure(v1::Configure {
                    source: Some(live()),
                    ..Default::default()
                });
                let r = sup.request(body, Duration::from_secs(5));
                (r, Instant::now())
            });
            thread::sleep(ms(200));
            let started = Instant::now();
            h.sup.shutdown();
            let (r, ended) = a.join().unwrap();
            assert!(matches!(r, Err(RequestError::Closed)), "{r:?}");
            let waited = ended.duration_since(started);
            assert!(waited < ms(300), "request ended {waited:?} after shutdown");
        });
        assert!(matches!(
            h.sup.request(ReqBody::Stop(v1::Stop {}), ms(100)),
            Err(RequestError::Closed)
        ));
    }

    /// Drops of the next ponged Running state.
    fn next_ponged(rx: &Receiver<SupervisorState>) -> u64 {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let s = rx.recv_timeout(left).expect("a Running state with a pong");
            if let SupervisorState::Running {
                app_dropped,
                pong_age_ms: Some(_),
                ..
            } = s
            {
                return app_dropped;
            }
        }
    }

    /// Reads ponged states until the drop count differs from `from`.
    fn ponged_other_than(rx: &Receiver<SupervisorState>, from: u64) -> u64 {
        let deadline = Instant::now() + WAIT;
        loop {
            let n = next_ponged(rx);
            if n != from {
                return n;
            }
            assert!(Instant::now() < deadline, "app_dropped stayed {from}");
        }
    }

    #[test]
    fn facts_discarded_with_no_subscriber_reach_the_running_state() {
        let credit = Arc::new(Credit::new(1024));
        let mut h = Harness::with_credit("normal", timeouts(50), credit.clone());
        h.running();
        assert_eq!(next_ponged(&h.rx), 0);
        credit.add_discarded_facts(12);
        // The session itself dropped nothing, so the sum is exactly 12 and
        // later pongs repeat it.
        assert_eq!(ponged_other_than(&h.rx, 0), 12);
        assert_eq!(next_ponged(&h.rx), 12);

        // A restart begins a new session; the old discards do not carry over.
        h.kill_core();
        h.wait(WAIT, is_restarting);
        h.running();
        assert_eq!(next_ponged(&h.rx), 0);
        credit.add_discarded_facts(3);
        assert_eq!(ponged_other_than(&h.rx, 0), 3);
    }

    #[test]
    fn app_dropped_is_the_session_drops_plus_the_discards_since_it_started() {
        // Nobody acknowledges, so the forwarder stalls and the queue fills.
        let credit = Arc::new(Credit::new(1024));
        let mut h = Harness::with_credit("normal", timeouts(50), credit.clone());
        h.running();
        let r = h
            .sup
            .request(synthetic(20_000, 1024, 3), WAIT)
            .expect("configure");
        assert!(matches!(r, RespBody::Ok(_)));
        thread::sleep(ms(1500));
        // Stopping the source freezes the session's drop count.
        let r = h
            .sup
            .request(ReqBody::Stop(v1::Stop {}), WAIT)
            .expect("stop");
        assert!(matches!(r, RespBody::Ok(_)));
        thread::sleep(ms(300));
        // States queued before the stop are stale; read until the count repeats.
        let mut session = next_ponged(&h.rx);
        let deadline = Instant::now() + WAIT;
        loop {
            let n = next_ponged(&h.rx);
            if n == session && n > 0 {
                break;
            }
            session = n;
            assert!(Instant::now() < deadline, "the count never settled");
        }
        assert!(session > 0, "nothing was dropped");
        credit.add_discarded_facts(5);
        assert_eq!(ponged_other_than(&h.rx, session), session + 5);
        assert_eq!(next_ponged(&h.rx), session + 5);
    }
}
