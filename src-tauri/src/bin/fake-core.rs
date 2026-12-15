//! A fake core process for supervisor tests: `fake-core <mode>`.
//!
//! Speaks the framed contract on stdin/stdout. Modes: `normal` (also the
//! default and `serve`), `wrong-major`, `no-hello`, `no-pong`, `exit-now`,
//! `bad-length`, `half-frame`, `ignore-shutdown`.
//!
//! `no-hello` sends nothing and answers nothing; it drains stdin until EOF.
//! Malformed input from the app ends the process with exit code 4.

use mmk_proto::v1::{
    self, configure::Source, envelope::Body as EnvBody, event::Body as EventBody,
    fact::Body as FactBody, request::Body as ReqBody, response::Body as RespBody,
};
use mmk_proto::{CONTRACT_MAJOR, FrameError, MAX_FRAME, read_frame, write_frame};
use prost::Message;
use std::io::{self, BufWriter, Stdout, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

type Out = Arc<Mutex<BufWriter<Stdout>>>;

const BATCH_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    WrongMajor,
    NoHello,
    NoPong,
    ExitNow,
    BadLength,
    HalfFrame,
    IgnoreShutdown,
}

fn parse_mode(arg: Option<&str>) -> (Mode, &str) {
    match arg {
        None | Some("normal") | Some("serve") => (Mode::Normal, "normal"),
        Some("wrong-major") => (Mode::WrongMajor, "wrong-major"),
        Some("no-hello") => (Mode::NoHello, "no-hello"),
        Some("no-pong") => (Mode::NoPong, "no-pong"),
        Some("exit-now") => (Mode::ExitNow, "exit-now"),
        Some("bad-length") => (Mode::BadLength, "bad-length"),
        Some("half-frame") => (Mode::HalfFrame, "half-frame"),
        Some("ignore-shutdown") => (Mode::IgnoreShutdown, "ignore-shutdown"),
        Some(other) => {
            eprintln!("fake-core: unknown mode {other}");
            std::process::exit(2);
        }
    }
}

fn send(out: &Out, env: &v1::Envelope) -> io::Result<()> {
    let mut w = out.lock().expect("stdout lock");
    write_frame(&mut *w, env)?;
    w.flush()
}

fn event(body: EventBody) -> v1::Envelope {
    v1::Envelope {
        body: Some(EnvBody::Event(v1::Event { body: Some(body) })),
    }
}

fn response(id: u64, body: RespBody) -> v1::Envelope {
    v1::Envelope {
        body: Some(EnvBody::Response(v1::Response {
            id,
            body: Some(body),
        })),
    }
}

fn hello(major: u32) -> v1::Envelope {
    event(EventBody::Hello(v1::Hello {
        contract_major: major,
        core_version: "fake".into(),
        dev_build: true,
    }))
}

/// Sends synthetic batches every 16 ms until done or stopped, then `CaptureEnded`.
struct Synth {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl Synth {
    fn start(out: Out, src: v1::SyntheticSource, sent: Arc<AtomicU64>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = thread::spawn(move || {
            let total = u64::from(src.facts_per_sec) * u64::from(src.seconds);
            let mut seq = 0u64;
            // Facts owed, in thousandths, so slow rates still add up per batch.
            let mut credit = 0u64;
            // Pace from a deadline so sleep overshoot does not lower the rate.
            let mut next = Instant::now();
            while seq < total {
                next += BATCH_INTERVAL;
                if let Some(wait) = next.checked_duration_since(Instant::now()) {
                    thread::sleep(wait);
                }
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                credit += u64::from(src.facts_per_sec) * BATCH_INTERVAL.as_millis() as u64;
                let n = (credit / 1000).min(total - seq);
                credit %= 1000;
                if n == 0 {
                    continue;
                }
                let one = |i: u64| v1::Fact {
                    ts_ns: 0,
                    body: Some(FactBody::Synthetic(v1::SyntheticFact {
                        seq: seq + i,
                        pad: vec![0; src.fact_bytes as usize],
                    })),
                };
                // Every fact has the same size; leave room for the envelope,
                // event and batch headers so each frame stays within MAX_FRAME.
                let per_fact = one(0).encoded_len() + 6;
                let per_frame = (MAX_FRAME.saturating_sub(64) / per_fact).max(1) as u64;
                let mut i = 0;
                while i < n {
                    let take = per_frame.min(n - i);
                    let batch = event(EventBody::Facts(v1::FactBatch {
                        sent_unix_ns: 0,
                        facts: (i..i + take).map(one).collect(),
                    }));
                    if send(&out, &batch).is_err() {
                        return;
                    }
                    i += take;
                }
                seq += n;
                sent.fetch_add(n, Ordering::SeqCst);
            }
            if !flag.load(Ordering::SeqCst) {
                let _ = send(&out, &event(EventBody::CaptureEnded(v1::CaptureEnded {})));
            }
        });
        Self { stop, handle }
    }

    fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.handle.join();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (mode, name) = parse_mode(args.get(1).map(String::as_str));

    eprintln!("fake-core {name} start");
    if let Some(path) = std::env::var_os("FAKE_CORE_COUNTER") {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open counter file");
        writeln!(f, "{name}").expect("write counter file");
    }

    let out: Out = Arc::new(Mutex::new(BufWriter::new(io::stdout())));
    let mut stdin = io::stdin().lock();

    match mode {
        Mode::NoHello => {}
        Mode::WrongMajor => {
            send(&out, &hello(CONTRACT_MAJOR + 1)).expect("send hello");
        }
        _ => send(&out, &hello(CONTRACT_MAJOR)).expect("send hello"),
    }

    match mode {
        Mode::ExitNow => std::process::exit(3),
        Mode::BadLength => {
            let mut w = out.lock().expect("stdout lock");
            w.write_all(&0xFFFF_FFFFu32.to_le_bytes()).expect("write");
            w.flush().expect("flush");
        }
        Mode::HalfFrame => {
            let mut w = out.lock().expect("stdout lock");
            w.write_all(&100u32.to_le_bytes()).expect("write");
            w.write_all(&[0u8; 10]).expect("write");
            w.flush().expect("flush");
            std::process::exit(0);
        }
        _ => {}
    }

    let sent = Arc::new(AtomicU64::new(0));
    let mut synth: Option<Synth> = None;

    // Reads until stdin EOF, which ends the process. Malformed input exits 4.
    loop {
        let env = match read_frame(&mut stdin) {
            Ok(Some(env)) => env,
            Ok(None) => break,
            Err(e) => fail_input(&e),
        };
        if mode == Mode::NoHello {
            continue;
        }
        let Some(EnvBody::Request(req)) = env.body else {
            continue;
        };
        let id = req.id;
        match req.body {
            Some(ReqBody::Ping(_)) if mode == Mode::NoPong => {
                // Deliberately ignored: this mode never answers a ping.
            }
            Some(ReqBody::Ping(_)) => {
                let status = v1::Status {
                    facts: sent.load(Ordering::SeqCst),
                    ..Default::default()
                };
                let pong = response(
                    id,
                    RespBody::Pong(v1::Pong {
                        status: Some(status),
                    }),
                );
                send(&out, &pong).expect("send pong");
            }
            Some(ReqBody::Configure(cfg)) => {
                if let Some(s) = synth.take() {
                    s.stop();
                }
                let kind = match &cfg.source {
                    Some(Source::Live(_)) => "live",
                    Some(Source::Recording(_)) => "recording",
                    Some(Source::Synthetic(_)) => "synthetic",
                    None => "none",
                };
                eprintln!("configure {kind}");
                send(&out, &response(id, RespBody::Ok(v1::Ok {}))).expect("send ok");
                if let Some(Source::Synthetic(src)) = cfg.source {
                    synth = Some(Synth::start(out.clone(), src, sent.clone()));
                }
            }
            Some(ReqBody::Stop(_)) => {
                if let Some(s) = synth.take() {
                    s.stop();
                }
                send(&out, &response(id, RespBody::Ok(v1::Ok {}))).expect("send ok");
            }
            Some(ReqBody::Shutdown(_)) if mode == Mode::IgnoreShutdown => {
                // Deliberately ignored: this mode never shuts down on request.
            }
            Some(ReqBody::Shutdown(_)) => {
                if let Some(s) = synth.take() {
                    s.stop();
                }
                send(&out, &response(id, RespBody::Ok(v1::Ok {}))).expect("send ok");
                std::process::exit(0);
            }
            // ListDevices and requests with no body: the fake supports neither.
            Some(ReqBody::ListDevices(_)) | None => {
                let err = v1::Error {
                    code: v1::ErrorCode::Unsupported as i32,
                    message: "unsupported".into(),
                };
                send(&out, &response(id, RespBody::Error(err))).expect("send error");
            }
        }
    }
    if let Some(s) = synth.take() {
        s.stop();
    }
}

/// Reports malformed input from the app and exits non-zero.
fn fail_input(e: &FrameError) -> ! {
    eprintln!("fake-core: bad input: {e}");
    std::process::exit(4);
}
