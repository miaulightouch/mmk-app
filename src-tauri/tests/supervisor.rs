use mmk_lib::sidecar::spawn;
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

#[test]
fn spawn_reads_hello_and_job_close_kills_the_child() {
    let mut core = spawn(fake_core(), &["normal"], &[]).expect("spawn");
    let pid = core.id();
    let (stdin, mut stdout, _stderr) = core.take_io();

    let env = read_frame(&mut stdout).expect("frame").expect("not eof");
    let Some(Body::Event(ev)) = env.body else {
        panic!("expected an event");
    };
    assert!(matches!(ev.body, Some(EventBody::Hello(_))));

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
    use mmk_lib::sidecar::session::{Forwarded, Inbound, Limits, Session, SessionFailure, start};
    use mmk_lib::sidecar::spawn;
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

    fn session_with(mode: &str, limits: Limits, sink: Box<dyn Fn(Forwarded) + Send>) -> Session {
        let core = spawn(fake_core(), &[mode], &[]).expect("spawn");
        start(core, sink, limits)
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
    fn request_gets_its_own_response() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("normal", Limits::default(), sink);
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
        let s = session_with("normal", Limits::default(), sink);
        let r = s.request(synthetic(1000, 64, 1), WAIT).expect("configure");
        assert!(matches!(r, RespBody::Ok(_)));

        let mut next_seq = 0u64;
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let f = rx.recv_timeout(left).expect("event before the deadline");
            assert!(f.received_unix_ns <= f.forwarded_unix_ns);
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
            ..Limits::default()
        };
        let s = session_with("normal", limits, sink);
        let r = s
            .request(synthetic(20_000, 256, 2), WAIT)
            .expect("configure");
        assert!(matches!(r, RespBody::Ok(_)));

        let started = Instant::now();
        let mut pongs = 0;
        while started.elapsed() < Duration::from_millis(2200) {
            let id = s.send_ping();
            let deadline = Instant::now() + Duration::from_millis(500);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match s.inbound().recv_timeout(left) {
                    Ok(Inbound::Pong { id: got, .. }) if got == id => break,
                    Ok(Inbound::Failed(f)) => panic!("session failed: {f:?}"),
                    Ok(_) => {}
                    Err(_) => panic!("no pong for ping {id} within 500 ms"),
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
        let s = session_with("bad-length", Limits::default(), sink);
        assert!(matches!(
            next_failure(&s),
            SessionFailure::TooLong(4_294_967_295)
        ));
    }

    #[test]
    fn half_frame_is_truncated() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("half-frame", Limits::default(), sink);
        assert!(matches!(next_failure(&s), SessionFailure::Truncated));
    }

    #[test]
    fn only_the_first_failure_is_reported() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("half-frame", Limits::default(), sink);
        assert!(matches!(next_failure(&s), SessionFailure::Truncated));
        // The core is gone: this write fails, which must not report again.
        let deadline = Instant::now() + WAIT;
        while s.try_wait().expect("try_wait").is_none() {
            assert!(Instant::now() < deadline, "core did not exit");
            thread::sleep(Duration::from_millis(10));
        }
        s.send_ping();
        let _ = s.request(ReqBody::Stop(v1::Stop {}), Duration::from_millis(200));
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
        let s = session_with("normal", Limits::default(), sink);
        s.request(synthetic(5_000, 256, 5), WAIT)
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
        let s = session_with("normal", Limits::default(), sink);
        s.request(synthetic(1000, 16, 1), WAIT).expect("configure");
        ended_rx
            .recv_timeout(WAIT)
            .expect("CaptureEnded after the panic");
    }

    #[test]
    fn stderr_is_kept() {
        let (sink, _rx) = collecting_sink();
        let s = session_with("normal", Limits::default(), sink);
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
