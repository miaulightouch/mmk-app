//! Tauri commands that expose the supervisor to the front end.
//!
//! The logic that does not need a running app (the channel payload layout,
//! the request round trip, the subscriber slot) lives in plain functions so
//! it can be tested directly.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mmk_proto::v1::{self, response};
use prost::Message;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State};

use super::clock::mono_ns;
use super::credit::Credit;
use super::session::{Forwarded, RequestError};
use super::supervisor::{Supervisor, SupervisorState};

/// How long `core_request` waits for the core's answer.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Name of the Tauri event that carries supervisor state changes as JSON.
pub const STATE_EVENT: &str = "core://state";

/// The supervisor, kept so the exit hook can take it out and shut it down.
/// The lock is held only to clone or take the `Arc`, never across a request,
/// so the exit hook does not wait behind requests in flight.
pub type SupervisorSlot = Mutex<Option<Arc<Supervisor>>>;

/// The current supervisor, if it has not been taken for shutdown.
fn current(slot: &SupervisorSlot) -> Option<Arc<Supervisor>> {
    slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Bytes before the event in a channel payload.
pub const HEADER_BYTES: usize = 24;

/// Flag in the header: the system clock stepped around this event.
const FLAG_CLOCK_SUSPECT: u64 = 1;

/// Payload of one forwarded event: `received_unix_ns` (i64 LE, system
/// clock), `forwarded_mono_ns` (i64 LE, the app clock of `app_clock`), flags
/// (u64 LE), then the encoded event bytes.
pub fn channel_payload(f: &Forwarded) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_BYTES + f.event.len());
    out.extend_from_slice(&f.received_unix_ns.to_le_bytes());
    out.extend_from_slice(&f.forwarded_mono_ns.to_le_bytes());
    let flags = if f.clock_suspect {
        FLAG_CLOCK_SUSPECT
    } else {
        0
    };
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&f.event);
    out
}

/// Decodes an encoded `Request`, asks the core through `ask` and encodes the
/// answer as a `Response`. The request id on either side is not used.
/// Errors are short fixed strings; nothing from the core's stderr.
pub fn round_trip(
    request: &[u8],
    ask: impl FnOnce(v1::request::Body) -> Result<response::Body, RequestError>,
) -> Result<Vec<u8>, String> {
    let req = v1::Request::decode(request).map_err(|_| "bad request".to_string())?;
    let body = req.body.ok_or_else(|| "empty request".to_string())?;
    let answer = ask(body).map_err(|e| e.to_string())?;
    let resp = v1::Response {
        id: req.id,
        body: Some(answer),
    };
    Ok(resp.encode_to_vec())
}

/// Facts carried by a channel payload (header, then an encoded event); 0 for
/// any event that is not a fact batch.
fn facts_in(payload: &[u8]) -> u64 {
    let Some(event) = payload.get(HEADER_BYTES..) else {
        return 0;
    };
    match v1::Event::decode(event) {
        Ok(v1::Event {
            body: Some(v1::event::Body::Facts(batch)),
        }) => batch.facts.len() as u64,
        _ => 0,
    }
}

type SendFn = Box<dyn Fn(Vec<u8>) -> bool + Send>;

/// The front end's event channel. A new subscription replaces the old one,
/// so a reload never delivers each event twice. A channel whose send returns
/// an error is dropped; events then go nowhere until the next subscription.
/// A send does not fail for a slow or reloaded page, so this is not how a
/// dead page is noticed: the page subscribes again when it loads, and the
/// credit gate holds the forwarder back while it does not acknowledge.
#[derive(Default)]
pub struct Subscriber {
    send: Mutex<Option<SendFn>>,
    credit: Option<Arc<Credit>>,
    discarded: AtomicU64,
}

impl Subscriber {
    /// A subscriber that tells `credit` whether anyone is listening. Starts
    /// with nobody, so the gate does not wait before the first page loads.
    pub fn with_credit(credit: Arc<Credit>) -> Self {
        credit.set_listening(false);
        Self {
            send: Mutex::new(None),
            credit: Some(credit),
            discarded: AtomicU64::new(0),
        }
    }

    fn listening(&self, on: bool) {
        if let Some(c) = &self.credit {
            c.set_listening(on);
        }
    }

    /// Replaces the channel. The credit restarts under the same lock, so no
    /// delivery sees the new channel with the old count.
    pub fn set(&self, send: SendFn) {
        let mut slot = self.send.lock().unwrap_or_else(|e| e.into_inner());
        self.listening(true);
        *slot = Some(send);
    }

    /// Removes the channel: events are discarded and counted until the next
    /// subscription, and the credit gate stops waiting.
    pub fn clear(&self) {
        let mut slot = self.send.lock().unwrap_or_else(|e| e.into_inner());
        *slot = None;
        self.listening(false);
    }

    /// Events that arrived with no channel to take them.
    pub fn discarded(&self) -> u64 {
        self.discarded.load(Ordering::SeqCst)
    }

    /// Delivers a payload to the current channel, if any.
    pub fn deliver(&self, payload: Vec<u8>) {
        let mut slot = self.send.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            Some(send) => {
                if !send(payload) {
                    *slot = None;
                    self.listening(false);
                }
            }
            None => {
                self.discarded.fetch_add(1, Ordering::SeqCst);
                if let Some(c) = &self.credit {
                    c.add_discarded_facts(facts_in(&payload));
                }
            }
        }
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
) {
    // The credit restarts inside `set`: the new page owes no acknowledgements.
    subscriber.set(Box::new(move |payload| {
        channel.send(InvokeResponseBody::Raw(payload)).is_ok()
    }));
}

/// The front end is going away for good: stop forwarding to it.
#[tauri::command]
pub fn core_unsubscribe(subscriber: State<'_, Arc<Subscriber>>) {
    subscriber.clear();
}

/// The front end has applied `bytes` of forwarded event payload.
#[tauri::command]
pub fn core_ack(bytes: u64, credit: State<'_, Arc<Credit>>) {
    credit.ack(usize::try_from(bytes).unwrap_or(usize::MAX));
}

#[tauri::command]
pub async fn core_request(
    request: Vec<u8>,
    sup: State<'_, SupervisorSlot>,
) -> Result<Vec<u8>, String> {
    let Some(s) = current(sup.inner()) else {
        return Err("core is shutting down".to_string());
    };
    // The wait is blocking, so it must not run on the async executor.
    tauri::async_runtime::spawn_blocking(move || {
        round_trip(&request, |body| s.request(body, REQUEST_TIMEOUT))
    })
    .await
    .map_err(|_| "request failed".to_string())?
}

/// The app's monotonic clock in nanoseconds, as a decimal string. The page
/// reads it to line its own clock up with the `forwarded_mono_ns` stamps.
#[tauri::command]
pub fn app_clock() -> String {
    mono_ns().to_string()
}

#[tauri::command]
pub fn core_data_dir(app: AppHandle) -> Result<String, String> {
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
pub struct StressDir(pub Option<PathBuf>);

const LEVELS_FILE: &str = "levels.json";
const RESULT_FILE: &str = "result.json";

/// Reads `levels.json` from the stress folder.
pub fn read_stress_levels(dir: &Path) -> Result<StressConfig, String> {
    let text = std::fs::read_to_string(dir.join(LEVELS_FILE))
        .map_err(|_| "cannot read the levels file".to_string())?;
    let levels: Vec<StressLevel> =
        serde_json::from_str(&text).map_err(|_| "the levels file is not valid".to_string())?;
    Ok(StressConfig { levels })
}

/// Writes `result.json` in one step, so a reader never sees half of it.
pub fn write_stress_result(dir: &Path, result: &str) -> std::io::Result<()> {
    let tmp = dir.join(format!("{RESULT_FILE}.tmp"));
    std::fs::write(&tmp, result)?;
    std::fs::rename(&tmp, dir.join(RESULT_FILE))
}

/// The exit code for a stress result: nonzero if it carries an error.
pub fn stress_exit_code(result: &str) -> i32 {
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
    fn payload_is_two_le_timestamps_flags_then_the_event() {
        let f = Forwarded {
            received_unix_ns: 0x0102_0304_0506_0708,
            forwarded_mono_ns: -2,
            clock_suspect: true,
            event: vec![9, 8, 7],
        };
        let p = channel_payload(&f);
        assert_eq!(p.len(), 27);
        assert_eq!(p[..8], [8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(p[8..16], (-2i64).to_le_bytes());
        assert_eq!(p[16..24], 1u64.to_le_bytes());
        assert_eq!(p[24..], [9, 8, 7]);
    }

    #[test]
    fn an_event_without_a_clock_step_has_no_flag() {
        let f = Forwarded {
            received_unix_ns: 1,
            forwarded_mono_ns: 2,
            clock_suspect: false,
            event: vec![],
        };
        assert_eq!(channel_payload(&f)[16..24], 0u64.to_le_bytes());
    }

    #[test]
    fn payload_of_an_empty_event_is_just_the_header() {
        let f = Forwarded {
            received_unix_ns: 1,
            forwarded_mono_ns: 2,
            clock_suspect: false,
            event: vec![],
        };
        assert_eq!(channel_payload(&f).len(), HEADER_BYTES);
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

    #[test]
    fn subscriber_replaces_the_old_channel() {
        let a = Arc::new(AtomicUsize::new(0));
        let b = Arc::new(AtomicUsize::new(0));
        let s = Subscriber::default();
        let a2 = a.clone();
        s.set(Box::new(move |_| {
            a2.fetch_add(1, Ordering::SeqCst);
            true
        }));
        s.deliver(vec![1]);
        let b2 = b.clone();
        s.set(Box::new(move |_| {
            b2.fetch_add(1, Ordering::SeqCst);
            true
        }));
        s.deliver(vec![2]);
        assert_eq!((a.load(Ordering::SeqCst), b.load(Ordering::SeqCst)), (1, 1));
    }

    #[test]
    fn a_dead_channel_is_dropped_and_forwarding_continues_after_resubscribe() {
        let calls = Arc::new(AtomicUsize::new(0));
        let s = Subscriber::default();
        let c = calls.clone();
        s.set(Box::new(move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            false
        }));
        s.deliver(vec![1]);
        s.deliver(vec![2]); // dropped after the first failure
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let c = calls.clone();
        s.set(Box::new(move |_| {
            c.fetch_add(10, Ordering::SeqCst);
            true
        }));
        s.deliver(vec![3]);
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

    fn facts_payload(n: usize) -> Vec<u8> {
        let fact = v1::Fact {
            ts_ns: 0,
            body: None,
        };
        let ev = v1::Event {
            body: Some(v1::event::Body::Facts(v1::FactBatch {
                sent_unix_ns: 0,
                facts: vec![fact; n],
            })),
        };
        channel_payload(&Forwarded {
            received_unix_ns: 0,
            forwarded_mono_ns: 0,
            clock_suspect: false,
            event: ev.encode_to_vec(),
        })
    }

    #[test]
    fn facts_discarded_without_a_subscriber_are_counted_as_dropped() {
        let credit = Arc::new(Credit::new(10));
        let s = Subscriber::with_credit(credit.clone());
        s.deliver(facts_payload(3));
        s.deliver(facts_payload(4));
        // An event that carries no facts adds nothing.
        let hello = v1::Event {
            body: Some(v1::event::Body::CaptureEnded(v1::CaptureEnded {})),
        };
        s.deliver(channel_payload(&Forwarded {
            received_unix_ns: 0,
            forwarded_mono_ns: 0,
            clock_suspect: false,
            event: hello.encode_to_vec(),
        }));
        assert_eq!(credit.discarded_facts(), 7);
        s.set(Box::new(|_| true));
        s.deliver(facts_payload(5));
        assert_eq!(credit.discarded_facts(), 7);
    }

    #[test]
    fn deliver_without_a_channel_is_counted_and_never_parks_the_gate() {
        let credit = Arc::new(Credit::new(10));
        let s = Subscriber::with_credit(credit.clone());
        let cancel = std::sync::atomic::AtomicBool::new(false);
        credit.acquire(1_000, &cancel);
        credit.acquire(1_000, &cancel);
        s.deliver(vec![1]);
        assert_eq!(s.discarded(), 1);
        s.set(Box::new(|_| true));
        s.deliver(vec![2]);
        assert_eq!(s.discarded(), 1);
        s.clear();
        credit.acquire(1_000, &cancel);
        s.deliver(vec![3]);
        assert_eq!(s.discarded(), 2);
    }
}
