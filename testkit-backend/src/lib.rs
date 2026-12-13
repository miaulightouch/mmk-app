//! A backend for the extension host's tests: the six C symbols of `mmk_ext::abi`, doing what a script tells them.
//!
//! The host's tests copy this library into an extension's folder as its backend. What it does is picked by the input, so
//! one build serves every test and nothing is global but the allocation book (below):
//!
//! - A script `<data_dir>/script.txt` (the test writes it into the extension's data folder before loading; the host
//!   creates that folder only if it is not there). Lines `key=value`, texts and bytes in hex:
//!   - `new=ok` (default) | `null` (returns null, writes `new.text` to `out`) | `nullempty` (null, nothing in `out`)
//!     | `badreg` (non-null, `out` holds an undecodable `Registration`);
//!   - `reg=<hex>`: the `Registration` bytes `new` answers with (default: hooks `l` listen `hit`, `m` middleware `hit`
//!     and opcode 5, `p` preprocessor opcode 7, all named `n`);
//!   - `feed.<hook id>=<action>,<action>,...`: what `feed` does for that hook, one action per call, in turn, again
//!     from the first when the list is over (default `echo`);
//!   - `call.<method>=<action>,...`: the same for `call` (default by the method's name, see [`call_default`]).
//! - Feed actions: `echo` (publishes `{"items":N,"kind":K}` under the hook's id; a middleware's events and a
//!   preprocessor's message are answered twice, the message with `!` added to its body), `same` (answers what it got,
//!   once), `drop` (publishes only), `bang` (one message, `!` added), `op+` (one message, opcode, time and body
//!   changed), `emit:<tag>` (the events it got, then one empty event of the `Event.kind` with that tag), `pub2` (two
//!   publishes, nothing else), `none` (OK, nothing in `out`), `empty` (OK, an empty buffer), `garbage` (OK, bytes no
//!   `Output` decodes from), `fail:<hex>` / `panic:<hex>` / `code:<n>:<hex>` (that status, the text in `out`),
//!   `fail-empty` (FAILED, nothing in `out`).
//! - Call actions: `echo` (the reply is the call's json), `json:<hex>`, `okempty`, `garbage`, and `fail`, `panic`,
//!   `code` as above.
//! - Every call is appended to `<data_dir>/../trace.txt` (one file for all the extensions of a host), with the bytes
//!   it got. `free` checks that the buffer is one it allocated and not yet freed (`free ok`, `free null`, `free bad`).
//! - Cargo features leave out or change a symbol (see Cargo.toml).
#![allow(dead_code, unused_imports)]

use mmk_ext::Message;
use mmk_ext::abi::Buf;
use mmk_ext::mmk_proto::v1;
use mmk_ext::proto::{
    Call, CallReply, Hook, HookKind, Init, Input, Item, Output, Publish, RawMessage, Registration,
    item,
};
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

/// The buffers handed out and not freed yet, by (ptr, len, cap), and where the trace goes.
static BOOK: Mutex<Option<HashMap<(usize, usize, usize), usize>>> = Mutex::new(None);
static TRACE: Mutex<Option<PathBuf>> = Mutex::new(None);

fn trace(line: String) {
    let path = TRACE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(p) = path
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Bytes for the host, from this library's allocator, entered in the book.
fn put(out: *mut Buf, v: Vec<u8>) {
    let b = Buf::from_vec(v);
    let mut g = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    *g.get_or_insert_with(HashMap::new)
        .entry((b.ptr as usize, b.len, b.cap))
        .or_insert(0) += 1;
    // SAFETY: the host passes a valid `*mut Buf`.
    unsafe { *out = b };
}

struct Script {
    lines: HashMap<String, String>,
}

impl Script {
    fn read(dir: &Path) -> Script {
        let text = std::fs::read_to_string(dir.join("script.txt")).unwrap_or_default();
        let lines = text
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Script { lines }
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.lines.get(k).map(String::as_str)
    }
}

struct Handle {
    id: String,
    script: Script,
    /// Calls so far, by `feed.<hook>` / `call.<method>`.
    turns: HashMap<String, usize>,
}

impl Handle {
    /// The action for the next call of `key` (`feed.l`, `call.echo`).
    fn action(&mut self, key: &str, default: &str) -> String {
        let n = self.turns.entry(key.to_string()).or_insert(0);
        let i = *n;
        *n += 1;
        match self.script.get(key) {
            Some(list) if !list.is_empty() => {
                let all: Vec<&str> = list.split(',').collect();
                all[i % all.len()].to_string()
            }
            _ => default.to_string(),
        }
    }
}

fn hook(id: &str, kind: HookKind, events: &[&str], ops: &[u32]) -> Hook {
    Hook {
        id: id.into(),
        kind: kind as i32,
        events: events.iter().map(|s| s.to_string()).collect(),
        raw_opcodes: ops.to_vec(),
        name: "n".into(),
        description: String::new(),
    }
}

fn default_registration() -> Registration {
    Registration {
        hooks: vec![
            hook("l", HookKind::Listen, &["hit"], &[]),
            hook("m", HookKind::Middleware, &["hit"], &[5]),
            hook("p", HookKind::Preprocessor, &[], &[7]),
        ],
    }
}

#[cfg(not(feature = "no-abi"))]
#[unsafe(no_mangle)]
pub extern "C" fn mmk_ext_abi() -> u32 {
    if cfg!(feature = "abi2") {
        2
    } else if cfg!(feature = "abi0") {
        0
    } else {
        1
    }
}

#[cfg(not(feature = "no-new"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmk_ext_new(p: *const u8, n: usize, out: *mut Buf) -> *mut c_void {
    // SAFETY: the host passes `n` readable bytes at `p` (a dangling pointer when `n` is 0).
    let bytes: &[u8] = if n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(p, n) }
    };
    let init = Init::decode(bytes).unwrap_or_default();
    let dir = PathBuf::from(&init.data_dir);
    if let Some(parent) = dir.parent() {
        *TRACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(parent.join("trace.txt"));
    }
    // The bytes without the folder (which differs by where a test runs), so that the encoding is compared too.
    let blanked = Init {
        data_dir: String::new(),
        ..init.clone()
    };
    trace(format!(
        "new {} {} {} {} {:?} len={} {}",
        init.id,
        init.data_dir,
        init.contract_major,
        init.contract_minor,
        init.app_version,
        bytes.len(),
        hex(&blanked.encode_to_vec())
    ));
    let script = Script::read(&dir);
    match script.get("new").unwrap_or("ok") {
        "null" => {
            put(out, unhex(script.get("new.text").unwrap_or("")));
            return std::ptr::null_mut();
        }
        "nullempty" => return std::ptr::null_mut(),
        "badreg" => put(out, vec![0xff]),
        _ => {
            let reg = match script.get("reg") {
                Some(h) => unhex(h),
                None => default_registration().encode_to_vec(),
            };
            put(out, reg);
        }
    }
    Box::into_raw(Box::new(Handle {
        id: init.id,
        script,
        turns: HashMap::new(),
    })) as *mut c_void
}

/// An event of the `Event.kind` with this tag, empty.
fn event_of_tag(tag: u32) -> Option<v1::Event> {
    let mut b = vec![];
    prost_key(tag, &mut b);
    b.push(0);
    v1::Event::decode(&b[..]).ok().filter(|e| e.kind.is_some())
}

/// The key of a length-delimited field.
fn prost_key(tag: u32, o: &mut Vec<u8>) {
    let mut v = ((tag as u64) << 3) | 2;
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            o.push(b);
            break;
        }
        o.push(b | 0x80);
    }
}

fn status_with(out: *mut Buf, code: i32, text: &[u8]) -> i32 {
    put(out, text.to_vec());
    code
}

/// The status and answer of a failing action (`fail:<hex>`, `panic:<hex>`, `code:<n>:<hex>`), if it is one.
fn failure(action: &str, out: *mut Buf) -> Option<i32> {
    let mut w = action.split(':');
    match (w.next()?, w.next(), w.next()) {
        ("fail", t, None) => Some(status_with(out, 1, &unhex(t.unwrap_or("")))),
        ("panic", t, None) => Some(status_with(out, 2, &unhex(t.unwrap_or("")))),
        ("code", Some(n), t) => Some(status_with(
            out,
            n.parse().unwrap_or(7),
            &unhex(t.unwrap_or("")),
        )),
        ("fail-empty", None, None) => Some(1),
        _ => None,
    }
}

fn feed_output(action: &str, kind: HookKind, hook: &str, input: &Input) -> Option<Output> {
    let publish = |extra: &str| Publish {
        topic: hook.to_string(),
        json: format!(
            "{{\"items\":{},\"kind\":{}{extra}}}",
            input.items.len(),
            input.kind
        ),
    };
    let events = || {
        input
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                Some(item::Kind::Event(e)) => Some(e.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let raws = || {
        input
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                Some(item::Kind::Raw(m)) => Some(m.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let banged = |m: &RawMessage| {
        let mut m = m.clone();
        m.body.push(b'!');
        m
    };
    let (act, arg) = action.split_once(':').unwrap_or((action, ""));
    let mut o = Output {
        publish: vec![publish("")],
        ..Default::default()
    };
    match act {
        "echo" => {
            if kind == HookKind::Middleware {
                o.events = events().into_iter().flat_map(|e| [e.clone(), e]).collect();
            }
            if kind == HookKind::Preprocessor {
                o.messages = raws().iter().flat_map(|m| [banged(m), banged(m)]).collect();
            }
        }
        "same" => {
            o.events = events();
            o.messages = raws();
        }
        "drop" => {}
        "bang" => o.messages = raws().iter().map(banged).collect(),
        "op+" => {
            o.messages = raws()
                .into_iter()
                .map(|mut m| {
                    m.opcode = m.opcode.wrapping_add(1);
                    m.t += 1.0;
                    m.body.extend_from_slice(b"+");
                    m
                })
                .collect()
        }
        "emit" => {
            o.events = events();
            o.events
                .extend(event_of_tag(arg.parse().unwrap_or(0)).into_iter());
        }
        "pub2" => {
            o.publish = vec![
                Publish {
                    topic: "a".into(),
                    json: "1".into(),
                },
                Publish {
                    topic: "b".into(),
                    json: "2".into(),
                },
            ]
        }
        _ => return None,
    }
    Some(o)
}

#[cfg(not(feature = "no-feed"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmk_ext_feed(
    h: *mut c_void,
    p: *const u8,
    n: usize,
    out: *mut Buf,
) -> i32 {
    // SAFETY: `h` is what `new` returned, and `n` bytes are readable at `p`.
    let h = unsafe { &mut *(h as *mut Handle) };
    let bytes: &[u8] = if n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(p, n) }
    };
    let Ok(input) = Input::decode(bytes) else {
        trace(format!("feed {} bad-input {}", h.id, hex(bytes)));
        return status_with(out, 1, b"bad input");
    };
    let kind = HookKind::try_from(input.kind).unwrap_or(HookKind::Listen);
    trace(format!(
        "feed {} {} {} {} {}",
        h.id,
        input.hook,
        input.kind,
        input.items.len(),
        hex(bytes)
    ));
    let action = h.action(&format!("feed.{}", input.hook), "echo");
    if let Some(code) = failure(&action, out) {
        return code;
    }
    match action.as_str() {
        "none" => return 0,
        "empty" => {
            put(out, vec![]);
            return 0;
        }
        "garbage" => {
            put(out, vec![0xff]);
            return 0;
        }
        _ => {}
    }
    match feed_output(&action, kind, &input.hook, &input) {
        Some(o) => {
            put(out, o.encode_to_vec());
            0
        }
        None => status_with(out, 1, format!("no action {action}").as_bytes()),
    }
}

/// What `call` does for a method that the script does not name.
fn call_default(method: &str) -> &'static str {
    match method {
        "echo" => "echo",
        "fail" => "fail:6e6f7065",
        "panic" => "panic:6f6f7073",
        "garbage" => "garbage",
        "code7" => "code:7:736576656e",
        "silent" => "fail-empty",
        _ => "okempty",
    }
}

#[cfg(not(feature = "no-call"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmk_ext_call(
    h: *mut c_void,
    p: *const u8,
    n: usize,
    out: *mut Buf,
) -> i32 {
    // SAFETY: as in `mmk_ext_feed`.
    let h = unsafe { &mut *(h as *mut Handle) };
    let bytes: &[u8] = if n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(p, n) }
    };
    let Ok(call) = Call::decode(bytes) else {
        trace(format!("call {} bad-call {}", h.id, hex(bytes)));
        return status_with(out, 1, b"bad call");
    };
    trace(format!("call {} {:?} {}", h.id, call.method, hex(bytes)));
    let action = h.action(&format!("call.{}", call.method), call_default(&call.method));
    if let Some(code) = failure(&action, out) {
        return code;
    }
    let (act, arg) = action.split_once(':').unwrap_or((&action, ""));
    let reply = match act {
        "echo" => CallReply { json: call.json },
        "json" => CallReply {
            json: String::from_utf8_lossy(&unhex(arg)).into_owned(),
        },
        "garbage" => {
            put(out, vec![0xff]);
            return 0;
        }
        _ => CallReply::default(),
    };
    put(out, reply.encode_to_vec());
    0
}

#[cfg(not(feature = "no-free"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmk_ext_free(b: Buf) {
    if b.ptr.is_null() {
        trace(format!("free null {} {}", b.len, b.cap));
        return;
    }
    let known = {
        let mut g = BOOK.lock().unwrap_or_else(|e| e.into_inner());
        let book = g.get_or_insert_with(HashMap::new);
        let key = (b.ptr as usize, b.len, b.cap);
        match book.get_mut(&key) {
            Some(c) if *c > 0 => {
                *c -= 1;
                true
            }
            _ => false,
        }
    };
    if known {
        trace(format!("free ok {}", b.len));
        // SAFETY: made by `put` (`Buf::from_vec`) in this library, and entered in the book once.
        drop(unsafe { b.into_vec() });
    } else {
        // Not ours (or freed before): left alone rather than corrupting the heap.
        trace(format!("free bad {} {}", b.len, b.cap));
    }
}

#[cfg(not(feature = "no-drop"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmk_ext_drop(h: *mut c_void) {
    // SAFETY: `h` is what `new` returned, given back once.
    let h = unsafe { Box::from_raw(h as *mut Handle) };
    trace(format!("drop {}", h.id));
}
