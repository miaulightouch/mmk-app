//! A fake core process for supervisor tests: `fake-core <mode> [options]`.
//!
//! Speaks the framed contract on stdin/stdout. Modes: `normal` (also the
//! default and `serve`), `wrong-major`, `no-hello`, `no-pong`, `exit-now`,
//! `bad-length`, `half-frame`, `ignore-shutdown`, `refuse-configure`,
//! `exit-on-first-configure`, `tagged-configure`, `meter`, `diagnostics`.
//! Options: `--log <file>` appends a line for each start (`pid <id>`), each
//! configure (`configure <source>`) and each stop (`stop`), so a test can read
//! what the core did after it is gone; `--configure-delay-ms <n>` makes it
//! slow to answer a configure.
//!
//! `no-hello` sends nothing and answers nothing; it drains stdin until EOF.
//! `exit-on-first-configure` exits without answering a configure unless the
//! `--log` file already has a configure from an earlier start; after that it
//! behaves like `normal`.
//! Malformed input from the app ends the process with exit code 4.

use mmk_proto::v1::{
    self, configure::Source, envelope::Body as EnvBody, event::Body as EventBody,
    fact::Body as FactBody, request::Body as ReqBody, response::Body as RespBody,
};
use mmk_proto::{CONTRACT_MAJOR, FrameError, MAX_FRAME, read_frame, write_frame};
use prost::Message;
use std::io::{self, BufWriter, Stdout, Write};
use std::path::PathBuf;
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
    RefuseConfigure,
    ExitOnFirstConfigure,
    TaggedConfigure,
    Meter,
    Diagnostics,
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
        Some("refuse-configure") => (Mode::RefuseConfigure, "refuse-configure"),
        Some("exit-on-first-configure") => (Mode::ExitOnFirstConfigure, "exit-on-first-configure"),
        Some("meter") => (Mode::Meter, "meter"),
        Some("tagged-configure") => (Mode::TaggedConfigure, "tagged-configure"),
        Some("diagnostics") => (Mode::Diagnostics, "diagnostics"),
        Some(other) => {
            eprintln!("fake-core: unknown mode {other}");
            std::process::exit(2);
        }
    }
}

/// The options after the mode.
#[derive(Default)]
struct Options {
    log: Option<PathBuf>,
    configure_delay: Option<Duration>,
}

fn parse_options(args: &[String]) -> Options {
    let mut opts = Options::default();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next();
        match (flag.as_str(), value) {
            ("--log", Some(v)) => opts.log = Some(PathBuf::from(v)),
            ("--configure-delay-ms", Some(v)) => {
                let ms = v.parse().unwrap_or_else(|_| usage(flag));
                opts.configure_delay = Some(Duration::from_millis(ms));
            }
            _ => usage(flag),
        }
    }
    opts
}

fn usage(flag: &str) -> ! {
    eprintln!("fake-core: bad option {flag}");
    std::process::exit(2);
}

/// Appends `what` to the log file, if there is one.
fn note(log: &Option<PathBuf>, what: &str) {
    let Some(path) = log else { return };
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open log file");
    writeln!(f, "{what}").expect("write log file");
}

/// Whether the log file, if there is one, already has a configure.
fn logged_configure(log: &Option<PathBuf>) -> bool {
    log.as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|t| t.lines().any(|l| l.starts_with("configure ")))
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

fn fact_batch(facts: Vec<v1::Fact>) -> v1::Envelope {
    event(EventBody::Facts(v1::FactBatch { facts }))
}

/// Splits `facts` into consecutive chunks whose batch envelope each encodes
/// to at most `limit` bytes. Fills greedily by each fact's exact encoded size
/// (tag + length varint + body), so varint-sized `seq` values are accounted.
fn split_facts(facts: Vec<v1::Fact>, limit: usize) -> Vec<Vec<v1::Fact>> {
    // Two length-delimited wrappers (the event in the envelope, the batch in
    // the event), each a tag plus a length varint of at most 5 bytes, on top
    // of the empty envelope; the empty-envelope size already covers the tags.
    let overhead = fact_batch(Vec::new()).encoded_len() + 2 * 5;
    let mut chunks = Vec::new();
    let mut cur: Vec<v1::Fact> = Vec::new();
    let mut size = overhead;
    for fact in facts {
        let len = fact.encoded_len();
        let entry = 1 + prost::encoding::encoded_len_varint(len as u64) + len;
        if !cur.is_empty() && size + entry > limit {
            chunks.push(std::mem::take(&mut cur));
            size = overhead;
        }
        size += entry;
        cur.push(fact);
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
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
                let facts: Vec<v1::Fact> = (0..n)
                    .map(|i| v1::Fact {
                        ts_ns: 0,
                        body: Some(FactBody::Synthetic(v1::SyntheticFact {
                            seq: seq + i,
                            pad: vec![0; src.fact_bytes as usize],
                        })),
                        ..Default::default()
                    })
                    .collect();
                for chunk in split_facts(facts, MAX_FRAME) {
                    let batch = fact_batch(chunk);
                    if batch.encoded_len() > MAX_FRAME {
                        eprintln!("fake-core: a fact batch exceeds the frame limit");
                        std::process::exit(5);
                    }
                    if send(&out, &batch).is_err() {
                        return;
                    }
                }
                seq += n;
                sent.fetch_add(n, Ordering::SeqCst);
            }
            if !flag.load(Ordering::SeqCst) {
                let _ = send(
                    &out,
                    &event(EventBody::CaptureEnded(v1::CaptureEnded::default())),
                );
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

    let opts = parse_options(args.get(2..).unwrap_or_default());
    note(&opts.log, &format!("pid {}", std::process::id()));
    eprintln!("fake-core {name} start");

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
        Mode::Diagnostics => {
            let diagnostic = |model| {
                let event = event(EventBody::Diagnostic(v1::Diagnostic {
                    kind: v1::DiagnosticKind::Unreadable as i32,
                    model,
                    conn: 1,
                }));
                send(&out, &event).expect("send diagnostic");
            };
            for generation in 1..=2 {
                source_started(&out, generation);
                for _ in 0..512 {
                    diagnostic(0);
                }
            }
            for model in 1..=512 {
                diagnostic(model);
            }
            send(
                &out,
                &event(EventBody::CaptureEnded(v1::CaptureEnded {
                    source_generation: 2,
                    recording_eof_ns: None,
                })),
            )
            .expect("send end");
        }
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
    let mut generation = 0;
    let mut facts_dropped = 0;
    let mut announce_after_configure = None;
    let mut deferred_resend = None;
    let mut hold_stop = false;
    let restarted = mode == Mode::Meter && logged_configure(&opts.log);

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
                    facts_dropped,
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
                // Test hook: a core that is slow to answer a configure.
                if let Some(delay) = opts.configure_delay {
                    thread::sleep(delay);
                }
                if let Some(s) = synth.take() {
                    s.stop();
                }
                let kind = match &cfg.source {
                    Some(Source::Live(_)) => "live",
                    Some(Source::Recording(_)) => "recording",
                    Some(Source::Synthetic(_)) => "synthetic",
                    None => "none",
                };
                let first = mode == Mode::ExitOnFirstConfigure && !logged_configure(&opts.log);
                note(&opts.log, &format!("configure {kind}"));
                if first {
                    std::process::exit(5);
                }
                if mode == Mode::RefuseConfigure
                    || (mode == Mode::Meter
                        && matches!(&cfg.source,Some(Source::Live(live)) if live.device=="refuse"))
                {
                    let err = v1::Error {
                        code: v1::ErrorCode::Invalid as i32,
                        message: "refused".into(),
                    };
                    send(&out, &response(id, RespBody::Error(err))).expect("send error");
                    continue;
                }
                if mode == Mode::Meter
                    && let Some(Source::Live(live)) = &cfg.source
                {
                    if live.device == "defer-resend" && restarted {
                        deferred_resend = Some(id);
                        note(&opts.log, "deferred resend");
                        continue;
                    }
                    if live.device == "hold" {
                        hold_stop = true;
                        continue;
                    }
                    send(&out, &response(id, RespBody::Ok(v1::Ok {}))).expect("send ok");
                    generation += 1;
                    source_started(&out, generation);
                    meter_stream(&out, generation);
                    if !matches!(live.device.as_str(), "wait" | "defer-resend") {
                        source_ended(&out, generation);
                    }
                    if live.device == "loss" {
                        facts_dropped += 1;
                    }
                    continue;
                }
                if mode == Mode::TaggedConfigure
                    && let Some(Source::Live(live)) = &cfg.source
                {
                    note(&opts.log, &format!("tagged {}", live.device));
                    if generation != 0 {
                        // The previous source can reset and finish while the
                        // new Configure waits for its output to drain.
                        generation += 1;
                        source_started(&out, generation);
                        source_ended(&out, generation);
                    }
                    send(&out, &response(id, RespBody::Ok(v1::Ok {}))).expect("send ok");
                    generation += 1;
                    if live.device == "continues" && generation > 1 {
                        // Wait for an explicit barrier request rather than
                        // depending on how fast the caller wakes after OK.
                        announce_after_configure = Some(generation);
                    } else {
                        source_started(&out, generation);
                        if live.device == "finishes" {
                            source_ended(&out, generation);
                        }
                    }
                    continue;
                }
                send(&out, &response(id, RespBody::Ok(v1::Ok {}))).expect("send ok");
                if let Some(Source::Synthetic(src)) = cfg.source {
                    synth = Some(Synth::start(out.clone(), src, sent.clone()));
                }
            }
            Some(ReqBody::Stop(_)) => {
                if let Some(s) = synth.take() {
                    s.stop();
                }
                if let Some(resend) = deferred_resend.take() {
                    send(&out, &response(resend, RespBody::Ok(v1::Ok {}))).expect("send late ok");
                    source_started(&out, 1);
                    return;
                }
                if hold_stop {
                    note(&opts.log, "holding stop");
                    continue;
                }
                note(&opts.log, "stop");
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
            Some(ReqBody::ListDevices(_) | ReqBody::TestDevice(_) | ReqBody::Content(_))
            | None => {
                if let Some(generation) = announce_after_configure.take() {
                    source_started(&out, generation);
                }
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

fn meter_stream(out: &Out, source_generation: u64) {
    let facts = (1..=5122)
        .map(|id| {
            let body = if id <= 4097 {
                FactBody::Hit(v1::Hit {
                    hit_id: id,
                    revision: 1,
                    ..Default::default()
                })
            } else {
                FactBody::SkillCast(v1::SkillCast {
                    skill_id: id,
                    ..Default::default()
                })
            };
            v1::Fact {
                source_generation,
                body: Some(body),
                ..Default::default()
            }
        })
        .collect();
    for chunk in split_facts(facts, 4096) {
        send(out, &fact_batch(chunk)).expect("send meter facts");
    }
}

fn source_started(out: &Out, source_generation: u64) {
    send(
        out,
        &event(EventBody::SourceStarted(v1::SourceStarted {
            live_capture: None,
            source_generation,
        })),
    )
    .expect("send source start");
}

fn source_ended(out: &Out, source_generation: u64) {
    send(
        out,
        &event(EventBody::CaptureEnded(v1::CaptureEnded {
            source_generation,
            recording_eof_ns: None,
        })),
    )
    .expect("send source end");
}

/// Reports malformed input from the app and exits non-zero.
fn fail_input(e: &FrameError) -> ! {
    eprintln!("fake-core: bad input: {e}");
    std::process::exit(4);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(first: u64, n: u64, pad: usize) -> Vec<v1::Fact> {
        (first..first + n)
            .map(|seq| v1::Fact {
                ts_ns: 0,
                body: Some(FactBody::Synthetic(v1::SyntheticFact {
                    seq,
                    pad: vec![0; pad],
                })),
                ..Default::default()
            })
            .collect()
    }

    fn check(first: u64, n: u64, pad: usize, limit: usize) {
        let chunks = split_facts(facts(first, n, pad), limit);
        let mut next = first;
        for c in &chunks {
            assert!(!c.is_empty());
            let size = fact_batch(c.clone()).encoded_len();
            assert!(size <= limit, "chunk of {size} bytes exceeds {limit}");
            for f in c {
                let Some(FactBody::Synthetic(s)) = &f.body else {
                    panic!("not synthetic");
                };
                assert_eq!(s.seq, next);
                next += 1;
            }
        }
        assert_eq!(next, first + n);
    }

    #[test]
    fn first_batch_from_zero_crosses_varint_widths() {
        // seq 0 has no seq field; 128 and 16384 widen the varint.
        check(0, 300, 20, 200);
        check(0, 20_000, 0, 500);
        check(0, 300, 1000, 1500);
    }

    #[test]
    fn later_batches_and_tight_limits() {
        check(16_000, 2_000, 7, 333);
        // Limit just above one fact: one fact per chunk.
        let one = fact_batch(facts(0, 1, 50)).encoded_len();
        check(0, 10, 50, one + 15);
    }

    #[test]
    fn small_batch_stays_in_one_chunk() {
        assert_eq!(split_facts(facts(0, 5, 4), MAX_FRAME).len(), 1);
        assert!(split_facts(Vec::new(), 100).is_empty());
    }
}
