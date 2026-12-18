//! Tauri commands that expose the supervisor to the front end.
//!
//! The logic that does not need a running app (the request round trip, the
//! subscriber slot, the stress files) lives in plain functions so it can be
//! tested directly.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mmk_proto::v1::{self, response};
use prost::Message;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State};

use super::credit::Credit;
use super::session::{Forwarded, RequestError};
use super::supervisor::{InitialSource, Supervisor, SupervisorState};
use crate::meter::query::CombatReader;

/// How long `core_request` waits for the core's answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Name of the Tauri event that carries supervisor state changes as JSON.
const STATE_EVENT: &str = "core://state";

/// The supervisor, kept so the exit hook can take it out and shut it down.
/// The lock is held only to clone or take the `Arc`, never across a request,
/// so the exit hook does not wait behind requests in flight.
pub type SupervisorSlot = Mutex<Option<Arc<Supervisor>>>;

/// The current supervisor, if it has not been taken for shutdown.
fn current(slot: &SupervisorSlot) -> Option<Arc<Supervisor>> {
    slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Decodes an encoded `Request`, asks the core through `ask` and encodes the
/// answer as a `Response`. The request id on either side is not used.
/// Errors are short fixed strings; nothing from the core's stderr or the OS.
fn round_trip(
    request: &[u8],
    ask: impl FnOnce(v1::request::Body) -> Result<response::Body, RequestError>,
) -> Result<Vec<u8>, String> {
    if request.len() > mmk_proto::MAX_FRAME {
        return Err("request too large".into());
    }
    let mut req = v1::Request::decode(request).map_err(|_| "bad request".to_string())?;
    let id = req.id;
    req.id = u64::MAX;
    check_envelope(&req)?;
    let body = req.body.ok_or_else(|| "empty request".to_string())?;
    let answer = ask(body).map_err(|e| e.to_string())?;
    let mut resp = v1::Response {
        id: u64::MAX,
        body: Some(answer),
    };
    check_envelope(&resp)?;
    resp.id = id;
    Ok(resp.encode_to_vec())
}

// Reserve the widest session id and the full Envelope wrapper. Request and
// Response each have a single-byte tag. No second copy of a large PNG.
fn check_envelope(message: &impl Message) -> Result<(), String> {
    let len = message.encoded_len();
    if 1 + prost::length_delimiter_len(len) + len > mmk_proto::MAX_FRAME {
        return Err("frame too large".into());
    }
    Ok(())
}

/// Facts carried by a channel payload (an encoded event); 0 for any event
/// that is not a fact batch.
fn facts_in(payload: &[u8]) -> u64 {
    match v1::Event::decode(payload) {
        Ok(v1::Event {
            body: Some(v1::event::Body::Facts(batch)),
        }) => batch.facts.len() as u64,
        _ => 0,
    }
}

type SendFn = Box<dyn Fn(Forwarded) -> bool + Send>;

fn channel_payload(forwarded: Forwarded) -> Vec<u8> {
    // These local tags are outside the encoded event and its byte credit.
    let mut payload = Vec::with_capacity(17 + forwarded.event.len());
    payload.extend_from_slice(&forwarded.process_generation.to_le_bytes());
    payload.extend_from_slice(&forwarded.source_watermark.to_le_bytes());
    payload.push(
        u8::from(forwarded.legacy_capture_ended) | (u8::from(forwarded.restock.is_some()) << 1),
    );
    if let Some((visit, index)) = forwarded.restock {
        payload.extend_from_slice(&visit.to_le_bytes());
        payload.extend_from_slice(&index.to_le_bytes());
    }
    payload.extend_from_slice(&forwarded.event);
    payload
}

/// The front end's event channel. A new subscription replaces the old one,
/// so a reload never delivers each event twice. A channel whose send returns
/// an error is dropped; events then go nowhere until the next subscription.
/// A send does not fail for a slow or reloaded page, so this is not how a
/// dead page is noticed: the page subscribes again when it loads, and the
/// credit gate holds the forwarder back while it does not acknowledge.
pub struct Subscriber {
    send: Mutex<Option<SendFn>>,
    credit: Arc<Credit>,
}

impl Subscriber {
    /// A subscriber that tells `credit` whether anyone is listening. Starts
    /// with nobody, so the gate does not wait before the first page loads.
    pub fn new(credit: Arc<Credit>) -> Self {
        credit.set_listening(false);
        Self {
            send: Mutex::new(None),
            credit,
        }
    }

    /// Replaces the channel. The credit restarts under the same lock, so no
    /// delivery sees the new channel with the old count.
    fn replace(&self, send: SendFn, authorize: impl FnOnce() -> bool) -> bool {
        let mut slot = self.send.lock().unwrap_or_else(|e| e.into_inner());
        if !authorize() {
            return false;
        }
        self.credit.set_listening(true);
        *slot = Some(send);
        true
    }

    #[cfg(test)]
    fn set(&self, send: SendFn) {
        self.replace(send, || true);
    }

    /// Delivers a payload to the current channel. With no channel the facts
    /// in it are counted as discarded.
    pub fn deliver(&self, forwarded: Forwarded) {
        let mut slot = self.send.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            Some(send) => {
                if !send(forwarded) {
                    *slot = None;
                    self.credit.set_listening(false);
                }
            }
            None => self.credit.add_discarded_facts(facts_in(&forwarded.event)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    Live,
    Resume,
    Retry,
    Stress,
    Recording,
    Unknown,
}

pub fn launch_mode(
    stress: bool,
    recording_test: Option<&std::ffi::OsStr>,
    recording_only: bool,
) -> LaunchMode {
    match (stress, recording_test, recording_only) {
        (false, None, false) => LaunchMode::Live,
        (false, None, true) => LaunchMode::Recording,
        (true, None, false) => LaunchMode::Stress,
        (false, Some(flag), false) if cfg!(debug_assertions) && flag == "1" => {
            LaunchMode::Recording
        }
        _ => LaunchMode::Unknown,
    }
}

#[tauri::command]
pub fn core_launch_mode(mode: State<'_, LaunchMode>, sup: State<'_, SupervisorSlot>) -> LaunchMode {
    if *mode != LaunchMode::Live {
        return *mode;
    }
    match current(&sup).map(|s| s.initial_source()) {
        Some(InitialSource::Fresh) => LaunchMode::Live,
        Some(InitialSource::Configured) => LaunchMode::Resume,
        Some(InitialSource::Inactive) => LaunchMode::Retry,
        None => LaunchMode::Unknown,
    }
}

#[tauri::command]
pub fn core_state(sup: State<'_, SupervisorSlot>) -> Result<SupervisorState, String> {
    current(&sup)
        .map(|s| s.state())
        .ok_or_else(|| "core is shutting down".to_string())
}

#[tauri::command]
pub fn core_subscribe(
    channel: Channel<InvokeResponseBody>,
    subscriber: State<'_, Arc<Subscriber>>,
    reader: State<'_, Arc<CombatReader>>,
    page: u64,
    subscription: u64,
) -> Result<(), String> {
    let current = reader.inner().clone();
    let accepted = subscriber.replace(
        Box::new(move |forwarded| {
            if channel
                .send(InvokeResponseBody::Raw(channel_payload(forwarded)))
                .is_ok()
            {
                return true;
            }
            current.work(|w| Some(w.disconnect(page, subscription)));
            false
        }),
        || {
            reader
                .work(|w| Some(w.restock_bind(page, subscription)))
                .unwrap_or(false)
        },
    );
    accepted
        .then_some(())
        .ok_or_else(|| "stale subscription".into())
}

#[cfg(debug_assertions)]
pub fn slow_recording(mode: LaunchMode) -> bool {
    mode == LaunchMode::Recording && std::env::var("MMK_E2E_SLOW").as_deref() == Ok("1")
}

#[cfg(debug_assertions)]
#[tauri::command]
pub fn recording_waits(mode: State<'_, LaunchMode>, credit: State<'_, Arc<Credit>>) -> Option<u64> {
    (*mode == LaunchMode::Recording).then(|| credit.waits())
}

/// The front end has applied `bytes` of forwarded event payload.
#[tauri::command]
pub fn core_ack(
    bytes: u64,
    page: u64,
    subscription: u64,
    reader: State<'_, Arc<CombatReader>>,
    credit: State<'_, Arc<Credit>>,
    mode: State<'_, LaunchMode>,
) {
    let reader = reader.inner().clone();
    let credit = credit.inner().clone();
    let acknowledge = move || {
        reader.work(|w| {
            if w.connected(page, subscription) {
                credit.ack(usize::try_from(bytes).unwrap_or(usize::MAX));
            }
            Some(())
        });
    };
    #[cfg(debug_assertions)]
    if slow_recording(*mode) {
        tauri::async_runtime::spawn_blocking(move || {
            std::thread::sleep(Duration::from_millis(150));
            acknowledge();
        });
        return;
    }
    let _ = mode;
    acknowledge();
}

#[tauri::command]
pub async fn core_request(
    request: Vec<u8>,
    initial_live: Option<bool>,
    mode: State<'_, LaunchMode>,
    sup: State<'_, SupervisorSlot>,
) -> Result<Vec<u8>, String> {
    let Some(s) = current(sup.inner()) else {
        return Err("core is shutting down".to_string());
    };
    let normal = *mode == LaunchMode::Live;
    // The wait is blocking, so it must not run on the async executor.
    tauri::async_runtime::spawn_blocking(move || {
        round_trip(&request, |body| {
            let live = matches!(&body, v1::request::Body::Configure(cfg)
                if matches!(cfg.source, Some(v1::configure::Source::Live(_))));
            let device_query = matches!(
                &body,
                v1::request::Body::TestDevice(_) | v1::request::Body::ListDevices(_)
            );
            if !normal && (live || device_query) {
                return Err(RequestError::NotRunning);
            }
            if live && initial_live == Some(true) {
                s.request_initial(body, REQUEST_TIMEOUT)
            } else {
                s.request(body, REQUEST_TIMEOUT)
            }
        })
    })
    .await
    .map_err(|_| "request failed".to_string())?
}

/// A recording's version cache must not replace the running client's cache.
pub struct ReplayCache(pub Mutex<Option<tempfile::TempDir>>);

#[tauri::command]
pub fn core_data_dir(app: AppHandle) -> Result<String, String> {
    if let Some(cache) = app.try_state::<ReplayCache>() {
        return cache
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|dir| dir.path().to_string_lossy().into_owned())
            .ok_or_else(|| "core is shutting down".to_string());
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "no data directory".to_string())?
        .join("core");
    std::fs::create_dir_all(&dir).map_err(|_| "cannot create the data directory".to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// One step of an automatic stress run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StressLevel {
    pub facts_per_sec: u32,
    pub fact_bytes: u32,
    pub seconds: u32,
}

/// The levels of an automatic stress run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StressConfig {
    pub levels: Vec<StressLevel>,
}

/// The folder named by `MMK_STRESS`, if the app was started for a stress run.
pub struct StressDir(Option<PathBuf>);

impl StressDir {
    pub fn new(mode: LaunchMode, dir: Option<PathBuf>) -> Self {
        Self(dir.filter(|_| mode == LaunchMode::Stress))
    }
}

const LEVELS_FILE: &str = "levels.json";
const RESULT_FILE: &str = "result.json";

/// Reads `levels.json` from the stress folder.
fn read_stress_levels(dir: &Path) -> Result<StressConfig, String> {
    let text = std::fs::read_to_string(dir.join(LEVELS_FILE))
        .map_err(|_| "cannot read the levels file".to_string())?;
    let levels: Vec<StressLevel> =
        serde_json::from_str(&text).map_err(|_| "the levels file is not valid".to_string())?;
    if levels.is_empty() {
        return Err("the levels file has no levels".to_string());
    }
    Ok(StressConfig { levels })
}

/// Writes `result.json` in one step, so a reader never sees half of it.
fn write_stress_result(dir: &Path, result: &str) -> std::io::Result<()> {
    let tmp = dir.join(format!("{RESULT_FILE}.tmp"));
    std::fs::write(&tmp, result)?;
    std::fs::rename(&tmp, dir.join(RESULT_FILE))
}

/// The exit code for a stress result: nonzero if it carries an error.
fn stress_exit_code(result: &str) -> i32 {
    let failed = serde_json::from_str::<serde_json::Value>(result)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.as_str())
                .map(|e| !e.is_empty())
        })
        .unwrap_or(true);
    i32::from(failed)
}

/// The stress levels, or nothing if the app was not started for a stress run.
/// If it was but the levels cannot be used, a result with the error is
/// written and the app exits with a failure, so a run never hangs open.
#[tauri::command]
pub fn stress_config(dir: State<'_, StressDir>, app: AppHandle) -> Option<StressConfig> {
    let dir = dir.0.as_deref()?;
    match read_stress_levels(dir) {
        Ok(c) => Some(c),
        Err(e) => {
            log::error!(target: "stress", "{e}");
            let result = serde_json::json!({ "levels": [], "error": e }).to_string();
            let _ = write_stress_result(dir, &result);
            app.exit(1);
            None
        }
    }
}

/// Stores the result of a stress run and ends the app, with a failure code if
/// the result carries an error or cannot be written.
#[tauri::command]
pub fn stress_finish(
    result: String,
    dir: State<'_, StressDir>,
    app: AppHandle,
) -> Result<(), String> {
    let Some(dir) = dir.0.as_deref() else {
        return Err("no stress run".to_string());
    };
    if write_stress_result(dir, &result).is_err() {
        app.exit(1);
        return Err("cannot write the result".to_string());
    }
    app.exit(stress_exit_code(&result));
    Ok(())
}

/// Forwards supervisor state changes to the front end as `core://state`.
pub fn spawn_state_emitter(app: AppHandle, states: std::sync::mpsc::Receiver<SupervisorState>) {
    std::thread::spawn(move || {
        while let Ok(state) = states.recv() {
            let _ = app.emit(STATE_EVENT, &state);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn recording_only_conflict_cannot_write_stress_results() {
        let dir = Some(PathBuf::from("stress"));
        let mode = launch_mode(true, None, true);
        assert!(StressDir::new(mode, dir.clone()).0.is_none());
        assert_eq!(StressDir::new(LaunchMode::Stress, dir.clone()).0, dir);
    }

    #[test]
    fn recording_only_runs_without_debug_flags_or_automatic_live_capture() {
        assert_eq!(launch_mode(false, None, true), LaunchMode::Recording);
        assert_eq!(launch_mode(true, None, true), LaunchMode::Unknown);
        assert_eq!(
            launch_mode(false, Some("1".as_ref()), true),
            LaunchMode::Unknown
        );
    }

    #[test]
    fn launch_modes_must_be_explicit_and_mutually_exclusive() {
        let test = Some(std::ffi::OsStr::new("1"));
        assert_eq!(launch_mode(false, None, false), LaunchMode::Live);
        assert_eq!(launch_mode(true, None, false), LaunchMode::Stress);
        assert_eq!(
            launch_mode(false, Some("invalid".as_ref()), false),
            LaunchMode::Unknown
        );
        assert_eq!(launch_mode(true, test, false), LaunchMode::Unknown);
        assert_eq!(
            launch_mode(false, test, false),
            if cfg!(debug_assertions) {
                LaunchMode::Recording
            } else {
                LaunchMode::Unknown
            }
        );
    }

    #[test]
    fn content_bridge_checks_full_envelope() {
        use mmk_proto::MAX_FRAME;
        use v1::{content_query, content_reply, envelope, request};

        let request = |len| v1::Request {
            id: 0,
            body: Some(request::Body::Content(v1::ContentQuery {
                body: Some(content_query::Body::Icon(v1::ContentKey {
                    key: "x".repeat(len),
                    kind: v1::NameKind::Skill as i32,
                })),
                ..Default::default()
            })),
        };
        let response = |len| {
            response::Body::Content(v1::ContentReply {
                body: Some(content_reply::Body::Png(vec![1; len])),
                status: v1::ContentStatus::Ok as i32,
                ..Default::default()
            })
        };
        // At these lengths, shrinking the payload by the framing overhead
        // leaves each length prefix the same width.
        let request_overhead = v1::Envelope {
            body: Some(envelope::Body::Request(v1::Request {
                id: u64::MAX,
                ..request(MAX_FRAME)
            })),
        }
        .encoded_len()
            - MAX_FRAME;
        let response_overhead = v1::Envelope {
            body: Some(envelope::Body::Response(v1::Response {
                id: u64::MAX,
                body: Some(response(MAX_FRAME)),
            })),
        }
        .encoded_len()
            - MAX_FRAME;
        let req = request(MAX_FRAME - request_overhead).encode_to_vec();
        let len = MAX_FRAME - response_overhead;
        assert!(round_trip(&req, |_| Ok(response(len))).is_ok());
        assert!(round_trip(&req, |_| Ok(response(len + 1))).is_err());
        let oversized = request(MAX_FRAME - request_overhead + 1).encode_to_vec();
        assert!(round_trip(&oversized, |_| panic!("must not send")).is_err());
    }

    #[test]
    fn round_trip_passes_the_body_and_encodes_the_response() {
        let req = v1::Request {
            id: 77,
            body: Some(v1::request::Body::Stop(v1::Stop {})),
        }
        .encode_to_vec();
        let out = round_trip(&req, |body| {
            assert!(matches!(body, v1::request::Body::Stop(_)));
            Ok(response::Body::Ok(v1::Ok {}))
        })
        .unwrap();
        let resp = v1::Response::decode(out.as_slice()).unwrap();
        assert!(matches!(resp.body, Some(response::Body::Ok(_))));
    }

    #[test]
    fn round_trip_rejects_garbage_and_empty_requests() {
        let never = |_| -> Result<response::Body, RequestError> { panic!("must not ask") };
        assert!(round_trip(&[0xff, 0xff, 0xff], never).is_err());
        let empty = v1::Request { id: 1, body: None }.encode_to_vec();
        assert!(round_trip(&empty, never).is_err());
    }

    #[test]
    fn round_trip_maps_errors_to_plain_strings() {
        let req = v1::Request {
            id: 1,
            body: Some(v1::request::Body::Ping(v1::Ping {})),
        }
        .encode_to_vec();
        let err = round_trip(&req, |_| Err(RequestError::Timeout)).unwrap_err();
        assert_eq!(err, "request timed out");
    }

    fn subscriber() -> Subscriber {
        Subscriber::new(Arc::new(Credit::new(usize::MAX)))
    }

    #[test]
    fn subscriber_replaces_the_old_channel() {
        let a = Arc::new(AtomicUsize::new(0));
        let b = Arc::new(AtomicUsize::new(0));
        let s = subscriber();
        let a2 = a.clone();
        s.set(Box::new(move |_| {
            a2.fetch_add(1, Ordering::SeqCst);
            true
        }));
        s.deliver(facts_payload(1));
        let b2 = b.clone();
        s.set(Box::new(move |_| {
            b2.fetch_add(1, Ordering::SeqCst);
            true
        }));
        s.deliver(facts_payload(2));
        assert_eq!((a.load(Ordering::SeqCst), b.load(Ordering::SeqCst)), (1, 1));
    }

    #[test]
    fn a_dead_channel_is_dropped_and_forwarding_continues_after_resubscribe() {
        let calls = Arc::new(AtomicUsize::new(0));
        let s = subscriber();
        let c = calls.clone();
        s.set(Box::new(move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            false
        }));
        s.deliver(facts_payload(1));
        s.deliver(facts_payload(2)); // dropped after the first failure
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let c = calls.clone();
        s.set(Box::new(move |_| {
            c.fetch_add(10, Ordering::SeqCst);
            true
        }));
        s.deliver(facts_payload(3));
        assert_eq!(calls.load(Ordering::SeqCst), 11);
    }

    #[test]
    fn stress_levels_are_read_with_camel_case_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("levels.json"),
            r#"[{"factsPerSec":1000,"factBytes":128,"seconds":3}]"#,
        )
        .unwrap();
        let c = read_stress_levels(dir.path()).unwrap();
        assert_eq!(
            c.levels,
            vec![StressLevel {
                facts_per_sec: 1000,
                fact_bytes: 128,
                seconds: 3
            }]
        );
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"{"levels":[{"factsPerSec":1000,"factBytes":128,"seconds":3}]}"#
        );
    }

    #[test]
    fn stress_levels_that_cannot_be_used_are_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_stress_levels(dir.path()).is_err());
        std::fs::write(dir.path().join("levels.json"), "[{\"factsPerSec\":-1}]").unwrap();
        assert!(read_stress_levels(dir.path()).is_err());
        // A run with nothing to do must not pass as a success.
        std::fs::write(dir.path().join("levels.json"), "[]").unwrap();
        assert!(read_stress_levels(dir.path()).is_err());
    }

    #[test]
    fn a_stress_result_with_an_error_exits_nonzero() {
        assert_eq!(stress_exit_code(r#"{"levels":[],"error":""}"#), 0);
        assert_eq!(stress_exit_code(r#"{"levels":[],"error":"boom"}"#), 1);
        assert_eq!(stress_exit_code("not json"), 1);
        assert_eq!(stress_exit_code("{}"), 1);
    }

    #[test]
    fn the_stress_result_is_written_whole_and_replaces_an_old_one() {
        let dir = tempfile::tempdir().unwrap();
        write_stress_result(dir.path(), "{\"a\":1}").unwrap();
        write_stress_result(dir.path(), "{\"a\":2}").unwrap();
        let text = std::fs::read_to_string(dir.path().join("result.json")).unwrap();
        assert_eq!(text, "{\"a\":2}");
        assert!(!dir.path().join("result.json.tmp").exists());
    }

    fn forwarded(ev: v1::Event) -> Forwarded {
        Forwarded {
            process_generation: 1,
            source_watermark: 2,
            legacy_capture_ended: false,
            restock: None,
            event: ev.encode_to_vec(),
        }
    }

    fn facts_payload(n: usize) -> Forwarded {
        let fact = v1::Fact::default();
        let ev = v1::Event {
            body: Some(v1::event::Body::Facts(v1::FactBatch {
                facts: vec![fact; n],
            })),
        };
        forwarded(ev)
    }

    #[test]
    fn the_channel_keeps_the_event_bytes_after_the_generation_tags() {
        let mut frame = facts_payload(2);
        frame.legacy_capture_ended = true;
        let event = frame.event.clone();
        let payload = channel_payload(frame);
        assert_eq!(&payload[..8], &1u64.to_le_bytes());
        assert_eq!(&payload[8..16], &2u64.to_le_bytes());
        assert_eq!(payload[16], 1);
        assert_eq!(&payload[17..], &event);
    }

    #[test]
    fn facts_discarded_without_a_subscriber_are_counted_as_dropped() {
        let credit = Arc::new(Credit::new(10));
        let s = Subscriber::new(credit.clone());
        s.deliver(facts_payload(3));
        s.deliver(facts_payload(4));
        // An event that carries no facts adds nothing.
        let ended = v1::Event {
            body: Some(v1::event::Body::CaptureEnded(v1::CaptureEnded::default())),
        };
        s.deliver(forwarded(ended));
        assert_eq!(credit.discarded_facts(), 7);
        s.set(Box::new(|_| true));
        s.deliver(facts_payload(5));
        assert_eq!(credit.discarded_facts(), 7);
    }

    #[test]
    fn deliver_without_a_channel_is_counted_and_never_parks_the_gate() {
        let credit = Arc::new(Credit::new(10));
        let s = Subscriber::new(credit.clone());
        let cancel = std::sync::atomic::AtomicBool::new(false);
        // Nobody listens yet: the gate lets everything through.
        credit.acquire(1_000, &cancel);
        credit.acquire(1_000, &cancel);
        s.deliver(facts_payload(2));
        assert_eq!(credit.discarded_facts(), 2);
        // A page subscribes and its channel then dies: the gate is released
        // again and what follows is counted.
        s.set(Box::new(|_| false));
        s.deliver(facts_payload(1));
        credit.acquire(1_000, &cancel);
        credit.acquire(1_000, &cancel);
        s.deliver(facts_payload(4));
        assert_eq!(credit.discarded_facts(), 6);
    }
}
