//! The core, `mmk_core.dll`: loaded at run time through the C ABI of `mmk_proto::abi` and spoken to with the
//! contract's messages. Where it comes from (downloaded, checked, kept) is `core_dl.rs`.
//!
//! The core hands its facts to [`Core::set_sink`]'s channel, on its own capture thread or on the thread
//! feeding it packets. It calls back for extensions' preprocessors ([`Core::set_rewriter`]) while busy: a
//! rewriter must not call the core, and nothing may call the core while holding a lock a rewriter takes (the
//! tracker's).
use libloading::Library;
use mmk_proto::abi::{self, Buf};
use mmk_proto::v1::{self, request, response};
use mmk_proto::{CONTRACT_MAJOR, CONTRACT_MINOR, Message};
use parking_lot::Mutex;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

/// Turns one game message into those to decode in its place (`None`: leave it as it is).
pub type Rewriter = Box<dyn Fn(v1::GameMessage) -> Option<Vec<v1::GameMessage>> + Send>;

/// What the core's callbacks reach (boxed: its address is the `ctx` the core keeps).
#[derive(Default)]
struct Ctx {
    sink: Mutex<Option<Sender<v1::Events>>>,
    rewriter: Mutex<Option<Rewriter>>,
    lost: Lost,
    /// The counts of `lost` as last told ([`Core::lost_news`]): kept with the core, which outlives a capture.
    lost_told: Mutex<[u64; Lost::N]>,
}

/// What a callback could not pass on, counted. The callback only counts (it may run while the core holds a lock, so
/// no file is written there); the engine's loop reads the counts ([`Core::lost_news`]) and writes what grew to the log.
#[derive(Default)]
pub struct Lost {
    /// Events from the core that did not decode as the contract's (a core of another contract).
    pub events_undecodable: AtomicU64,
    /// Events of a kind this app does not know (no kind once decoded: a core of a newer contract), dropped: nothing
    /// past here (the meter, records, replay) is given one.
    pub events_kind_unknown: AtomicU64,
    /// Events decoded, and the receiver of the sink gone (it is set again by the next start).
    pub events_undelivered: AtomicU64,
    /// A message to rewrite that did not decode: read by the core as it was.
    pub rewrite_undecodable: AtomicU64,
    /// A rewriter that panicked: the message is read by the core as it was.
    pub rewriter_panicked: AtomicU64,
}

fn lost(n: &AtomicU64) {
    n.fetch_add(1, Ordering::Relaxed);
}

impl Lost {
    /// How many counts there are (checked where they are listed, in [`Lost::news`]).
    pub const N: usize = 5;

    /// Each count that grew since `seen` (which is brought up to date), as a line: what, how many more, how many in
    /// all.
    pub fn news(&self, seen: &mut [u64; Lost::N]) -> Vec<String> {
        // Every field, by name: a count added to Lost fails to compile here until it is listed, and the list must
        // hold N of them.
        let Lost {
            events_undecodable,
            events_kind_unknown,
            events_undelivered,
            rewrite_undecodable,
            rewriter_panicked,
        } = self;
        let counts: [(&AtomicU64, &str); Lost::N] = [
            (events_undecodable, "events that do not decode, dropped"),
            (
                events_kind_unknown,
                "events of a kind this app does not know, dropped",
            ),
            (
                events_undelivered,
                "events with nobody to take them, dropped",
            ),
            (
                rewrite_undecodable,
                "messages to rewrite that do not decode, read as they were",
            ),
            (
                rewriter_panicked,
                "rewriter panicked, messages read as they were",
            ),
        ];
        let mut out = vec![];
        for ((n, what), seen) in counts.iter().zip(seen.iter_mut()) {
            let now = n.load(Ordering::Relaxed);
            if now > *seen {
                out.push(format!("{what}: {} more ({now} in all)", now - *seen));
                *seen = now;
            }
        }
        out
    }
}

unsafe extern "C" fn on_events(ctx: *mut c_void, ptr: *const u8, len: usize) {
    // SAFETY: `ctx` is the Ctx boxed in Core, alive until the core is closed; the bytes are the call's.
    let ctx = unsafe { &*(ctx as *const Ctx) };
    let Ok(mut e) = v1::Events::decode(unsafe { abi::slice(ptr, len) }) else {
        return lost(&ctx.lost.events_undecodable);
    };
    let told = e.events.len();
    e.events.retain(|x| x.kind.is_some());
    let unknown = (told - e.events.len()) as u64;
    if unknown > 0 {
        ctx.lost
            .events_kind_unknown
            .fetch_add(unknown, Ordering::Relaxed);
    }
    // No sink: nobody asked for facts (dropped by design, `set_sink`).
    if let Some(tx) = ctx.sink.lock().as_ref()
        && tx.send(e).is_err()
    {
        lost(&ctx.lost.events_undelivered);
    }
}

unsafe extern "C" fn on_rewrite(
    ctx: *mut c_void,
    ptr: *const u8,
    len: usize,
    put: abi::PutFn,
    out: *mut c_void,
) -> i32 {
    // SAFETY: as in `on_events`; `put` and `out` are the core's, for this call.
    let ctx = unsafe { &*(ctx as *const Ctx) };
    let Ok(m) = v1::GameMessage::decode(unsafe { abi::slice(ptr, len) }) else {
        lost(&ctx.lost.rewrite_undecodable);
        return 1;
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ctx.rewriter.lock().as_ref().and_then(|f| f(m))
    }));
    match r {
        Ok(Some(messages)) => {
            let b = v1::GameMessages { messages }.encode_to_vec();
            unsafe { put(out, b.as_ptr(), b.len()) };
            0
        }
        Ok(None) => 1,
        Err(_) => {
            lost(&ctx.lost.rewriter_panicked);
            1
        }
    }
}

/// One packet fed ([`Core::feed`]): more to come.
fn feed_request(ts: f64, data: Vec<u8>, start: bool, port: u16) -> request::Kind {
    request::Kind::FeedPackets(v1::FeedPackets {
        packets: vec![v1::RawPacket { ts, data }],
        start,
        port: port as u32,
        end: false,
    })
}

/// The end of fed packets ([`EndFeed::end_feed`]).
fn end_feed_request() -> request::Kind {
    request::Kind::FeedPackets(v1::FeedPackets {
        end: true,
        ..Default::default()
    })
}

/// Fed packets end here (FeedPackets.end): the core hands over what it held back for packets to come, as
/// StopCapture does for a capture (which the core refuses while fed packets are not ended). A trait so that what
/// is done around it can be tested without a core (rebuild.rs).
pub trait EndFeed {
    fn end_feed(&self) -> Result<(), String>;
}

impl EndFeed for Core {
    fn end_feed(&self) -> Result<(), String> {
        self.ask(end_feed_request())
    }
}

/// Requests to the core and their answers: [`Core`], or a test's stand-in where what is done with the answers is
/// tested (game.rs).
pub trait Requests {
    /// One request; an Error response is `Err`.
    fn call(&self, k: request::Kind) -> Result<response::Kind, String>;

    /// A request answered with an Ack.
    fn ask(&self, k: request::Kind) -> Result<(), String> {
        self.call(k).map(|_| ())
    }
}

impl Requests for Core {
    fn call(&self, k: request::Kind) -> Result<response::Kind, String> {
        Core::call(self, k)
    }
}

pub struct Core {
    handle: *mut c_void,
    call: abi::CallFn,
    free: abi::FreeFn,
    close: abi::CloseFn,
    ctx: Box<Ctx>,
    /// What the core said of itself.
    pub info: v1::CoreInfo,
    pub path: PathBuf,
    // Last: unloaded after the core is closed.
    _lib: Library,
}

// SAFETY: the core takes calls from any thread (abi.rs); Ctx is behind locks.
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

impl Core {
    /// Load the core at `path` and check it speaks this contract (its major version).
    ///
    /// # Safety
    /// `path` is a core built for this ABI (its signature checked, or a local build): loading runs its code.
    pub unsafe fn load(path: &Path) -> Result<Core, String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let lib = unsafe { Library::new(path) }.map_err(|e| fail(&e))?;
        let (abi_fn, open, call, free, close) = unsafe {
            (
                *lib.get::<abi::AbiFn>(abi::SYM_ABI).map_err(|e| fail(&e))?,
                *lib.get::<abi::OpenFn>(abi::SYM_OPEN)
                    .map_err(|e| fail(&e))?,
                *lib.get::<abi::CallFn>(abi::SYM_CALL)
                    .map_err(|e| fail(&e))?,
                *lib.get::<abi::FreeFn>(abi::SYM_FREE)
                    .map_err(|e| fail(&e))?,
                *lib.get::<abi::CloseFn>(abi::SYM_CLOSE)
                    .map_err(|e| fail(&e))?,
            )
        };
        let v = unsafe { abi_fn() };
        if v != abi::VERSION {
            return Err(fail(&format!("ABI {v}, not {}", abi::VERSION)));
        }
        let ctx = Box::<Ctx>::default();
        let host = abi::Host {
            ctx: &*ctx as *const Ctx as *mut c_void,
            events: on_events,
            rewrite: on_rewrite,
        };
        let handle = unsafe { open(&host) };
        if handle.is_null() {
            return Err(fail(&"failed to open"));
        }
        let mut d = Core {
            handle,
            call,
            free,
            close,
            ctx,
            info: Default::default(),
            path: path.to_path_buf(),
            _lib: lib,
        };
        match d.call(request::Kind::Hello(v1::Hello {
            major: CONTRACT_MAJOR,
            minor: CONTRACT_MINOR,
        })) {
            Ok(response::Kind::CoreInfo(i)) if i.major == CONTRACT_MAJOR => d.info = i,
            Ok(response::Kind::CoreInfo(i)) => {
                return Err(fail(&format!(
                    "contract {}.{}, not {CONTRACT_MAJOR}.x",
                    i.major, i.minor
                )));
            }
            Ok(_) => return Err(fail(&"no CoreInfo")),
            Err(e) => return Err(fail(&e)),
        }
        Ok(d)
    }

    /// One request; an Error response is `Err`.
    pub fn call(&self, k: request::Kind) -> Result<response::Kind, String> {
        let req = v1::Request { kind: Some(k) }.encode_to_vec();
        let mut out = Buf::EMPTY;
        // SAFETY: a live handle; `out` is given back to the core that filled it.
        let code = unsafe { (self.call)(self.handle, req.as_ptr(), req.len(), &mut out) };
        let bytes = unsafe { out.as_slice() }.to_vec();
        unsafe { (self.free)(out) };
        if code != abi::OK {
            return Err(format!("core failed: {}", String::from_utf8_lossy(&bytes)));
        }
        match v1::Response::decode(&bytes[..])
            .map_err(|e| e.to_string())?
            .kind
        {
            Some(response::Kind::Error(e)) => Err(e.message),
            Some(k) => Ok(k),
            None => Err("core: unknown response".into()),
        }
    }

    /// A request answered with an Ack.
    pub fn ask(&self, k: request::Kind) -> Result<(), String> {
        self.call(k).map(|_| ())
    }

    /// Where the core's facts go (none: dropped).
    /// One captured packet (time, Ethernet frame) read as if captured; `start`: a capture of its own begins with it
    /// (connections followed so far are forgotten), on game server port `port`.
    pub fn feed(&self, ts: f64, data: Vec<u8>, start: bool, port: u16) -> Result<(), String> {
        self.ask(feed_request(ts, data, start, port))
    }

    /// What the callbacks could not pass on since this was last asked, as lines for the log ([`Lost::news`]).
    pub fn lost_news(&self) -> Vec<String> {
        self.ctx.lost.news(&mut self.ctx.lost_told.lock())
    }

    pub fn set_sink(&self, tx: Option<Sender<v1::Events>>) {
        *self.ctx.sink.lock() = tx;
    }

    pub fn set_rewriter(&self, f: Option<Rewriter>) {
        *self.ctx.rewriter.lock() = f;
    }

    pub fn devices(&self, k: request::Kind) -> Result<Vec<v1::Device>, String> {
        match self.call(k)? {
            response::Kind::Devices(d) => Ok(d.devices),
            _ => Err("core: unexpected answer".into()),
        }
    }

    /// Who is who and where, to keep for the next run.
    pub fn resume_state(&self) -> Option<v1::Resume> {
        match self.call(request::Kind::GetResume(v1::GetResume {})) {
            Ok(response::Kind::Resume(r)) => Some(r),
            _ => None,
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // SAFETY: the handle is not used after this; the library outlives it (field order).
        unsafe { (self.close)(self.handle) };
    }
}

static CORE: OnceLock<Arc<Core>> = OnceLock::new();

/// The core, once there is one (loaded at start, or as soon as it is first downloaded).
pub fn get() -> Option<Arc<Core>> {
    CORE.get().cloned()
}

/// Make `d` the core of this run (the first one only: a newer one waits for the next start).
pub fn set(d: Core) -> bool {
    CORE.set(Arc::new(d)).is_ok()
}

/// What the UI says while there is no core.
pub fn missing() -> crate::msg::Msg {
    crate::msg::Msg::key("err.core.missing")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fed_packets_say_whether_more_come() {
        let fed = |k| match k {
            request::Kind::FeedPackets(f) => f,
            k => panic!("{k:?}"),
        };
        let f = fed(feed_request(1.5, vec![7], true, 16000));
        assert_eq!(
            (f.packets.len(), f.start, f.port, f.end),
            (1, true, 16000, false)
        );
        let f = fed(end_feed_request());
        assert!(f.end && f.packets.is_empty() && !f.start);
    }

    fn events(ctx: &Ctx, bytes: &[u8]) {
        // SAFETY: `ctx` lives for the call; the bytes are this call's.
        unsafe {
            on_events(
                ctx as *const Ctx as *mut c_void,
                bytes.as_ptr(),
                bytes.len(),
            )
        }
    }

    unsafe extern "C" fn put(_: *mut c_void, _: *const u8, _: usize) {}

    fn rewrite(ctx: &Ctx, bytes: &[u8]) -> i32 {
        // SAFETY: as in `events`; `put` ignores what it is given.
        unsafe {
            on_rewrite(
                ctx as *const Ctx as *mut c_void,
                bytes.as_ptr(),
                bytes.len(),
                put,
                std::ptr::null_mut(),
            )
        }
    }

    #[test]
    fn what_a_callback_cannot_pass_on_is_counted() {
        let ctx = Ctx::default();
        // 0xFF…: not a protobuf message.
        events(&ctx, &[0xff; 8]);
        assert_eq!(ctx.lost.events_undecodable.load(Ordering::Relaxed), 1);
        // A kind this app does not know (field 999 of the oneof: decoded with no kind) is dropped and counted; the
        // others in the same call go on.
        let zone = v1::Event {
            kind: Some(v1::event::Kind::Zone(v1::Zone { t: 1.0, zone: 3 })),
        };
        let mut odd = v1::Events {
            events: vec![zone.clone()],
            ..Default::default()
        }
        .encode_to_vec();
        // events = 2 (length-delimited): an Event holding only field 999 (varint 1).
        let unknown_event = [0xb8, 0x3e, 0x01];
        odd.extend([0x12, unknown_event.len() as u8]);
        odd.extend(unknown_event);
        let (tx, rx) = std::sync::mpsc::channel();
        *ctx.sink.lock() = Some(tx);
        events(&ctx, &odd);
        assert_eq!(rx.try_recv().unwrap().events, [zone]);
        assert_eq!(ctx.lost.events_kind_unknown.load(Ordering::Relaxed), 1);
        *ctx.sink.lock() = None;
        // No sink: nobody asked, nothing lost.
        let ok = v1::Events::default().encode_to_vec();
        events(&ctx, &ok);
        assert_eq!(ctx.lost.events_undelivered.load(Ordering::Relaxed), 0);
        // A sink whose receiver is gone.
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        *ctx.sink.lock() = Some(tx);
        events(&ctx, &ok);
        events(&ctx, &ok);
        assert_eq!(ctx.lost.events_undelivered.load(Ordering::Relaxed), 2);
        // A receiver: delivered, nothing counted.
        let (tx, rx) = std::sync::mpsc::channel();
        *ctx.sink.lock() = Some(tx);
        events(&ctx, &ok);
        assert!(rx.try_recv().is_ok());
        assert_eq!(ctx.lost.events_undelivered.load(Ordering::Relaxed), 2);

        assert_eq!(rewrite(&ctx, &[0xff; 8]), 1);
        assert_eq!(ctx.lost.rewrite_undecodable.load(Ordering::Relaxed), 1);
        let m = v1::GameMessage::default().encode_to_vec();
        // No rewriter, or one that leaves it: read as it was, nothing lost.
        assert_eq!(rewrite(&ctx, &m), 1);
        *ctx.rewriter.lock() = Some(Box::new(|_| panic!("a broken preprocessor")));
        assert_eq!(rewrite(&ctx, &m), 1);
        assert_eq!(ctx.lost.rewriter_panicked.load(Ordering::Relaxed), 1);
        *ctx.rewriter.lock() = Some(Box::new(|m| Some(vec![m])));
        assert_eq!(rewrite(&ctx, &m), 0);
        assert_eq!(ctx.lost.rewriter_panicked.load(Ordering::Relaxed), 1);

        // What the engine reads and logs: every count that grew, once.
        let mut seen = [0; Lost::N];
        let news = ctx.lost.news(&mut seen);
        assert_eq!(news.len(), 5, "{news:?}");
        assert_eq!(
            news[1],
            "events of a kind this app does not know, dropped: 1 more (1 in all)"
        );
        assert!(news[2].ends_with(": 2 more (2 in all)"), "{news:?}");
        assert_eq!(seen, [1, 1, 2, 1, 1]);
        assert!(ctx.lost.news(&mut seen).is_empty());
        events(&ctx, &[0xff; 8]);
        assert_eq!(
            ctx.lost.news(&mut seen),
            ["events that do not decode, dropped: 1 more (2 in all)"]
        );
    }
}
