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
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

/// Turns one game message into those to decode in its place (`None`: leave it as it is).
pub type Rewriter = Box<dyn Fn(v1::GameMessage) -> Option<Vec<v1::GameMessage>> + Send>;

/// What the core's callbacks reach (boxed: its address is the `ctx` the core keeps).
#[derive(Default)]
struct Ctx {
    sink: Mutex<Option<Sender<v1::Events>>>,
    rewriter: Mutex<Option<Rewriter>>,
}

unsafe extern "C" fn on_events(ctx: *mut c_void, ptr: *const u8, len: usize) {
    // SAFETY: `ctx` is the Ctx boxed in Core, alive until the core is closed; the bytes are the call's.
    let ctx = unsafe { &*(ctx as *const Ctx) };
    let Ok(e) = v1::Events::decode(unsafe { abi::slice(ptr, len) }) else {
        return;
    };
    if let Some(tx) = ctx.sink.lock().as_ref() {
        let _ = tx.send(e);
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
        _ => 1,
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
        self.ask(request::Kind::FeedPackets(v1::FeedPackets {
            packets: vec![v1::RawPacket { ts, data }],
            start,
            port: port as u32,
        }))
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
