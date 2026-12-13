//! The old and the new host behind one interface: what a test observes is turned into plain values (strings, bytes), so
//! that the two can be compared with `==` and a difference reads as text.

use crate::{host_new, host_v0};
use mmk_proto::v1;
use std::path::{Path, PathBuf};

/// (preprocessor keys, middleware keys).
pub type Order = (Vec<String>, Vec<String>);

pub struct Dirs<'a> {
    pub extensions: &'a Path,
    pub unpack: &'a Path,
    pub data: &'a Path,
}

pub type Raw<'a> = Option<(f64, v1::Flow, u32, Option<&'a [u8]>)>;

pub trait Api {
    type Host;

    fn manifest_name() -> &'static str;
    fn event_kinds() -> Vec<&'static str>;
    fn kind_name(k: &v1::event::Kind) -> &'static str;
    /// The manifest as JSON and as Debug, or the error.
    fn parse(json: &[u8]) -> Result<String, String>;
    fn zip_manifest(bytes: &[u8]) -> Result<String, String>;
    fn zip_manifest_file(path: &Path) -> Result<String, String>;
    fn pack(dir: &Path, to: &Path) -> Result<String, String>;
    fn ui_file(dir: &Path, rel: &str) -> Option<(Vec<u8>, &'static str)>;
    /// What deserialising `json` into each of the serde types gives, serialised again.
    fn serde_info(json: &str) -> String;
    fn serde_order(json: &str) -> String;
    fn serde_manifest(json: &str) -> String;
    fn send_sync() -> (bool, bool);

    fn none() -> Self::Host;
    fn default_host() -> Self::Host;
    fn load(d: &Dirs, app: &str, langs: &[String], off: &[String], order: &Order) -> Self::Host;
    fn set_order(h: &mut Self::Host, o: &Order);
    fn order(h: &Self::Host) -> String;
    fn list(h: &Self::Host) -> String;
    fn list_debug(h: &Self::Host) -> String;
    fn rewrites(h: &Self::Host, op: u32) -> bool;
    fn wants_raw(h: &Self::Host, op: u32) -> bool;
    fn rewritten_kinds(h: &Self::Host) -> Vec<u32>;
    fn raw_kinds(h: &Self::Host) -> Vec<u32>;
    fn rewrite_message(
        h: &mut Self::Host,
        t: f64,
        flow: v1::Flow,
        opcode: u32,
        body: Option<&[u8]>,
    ) -> Vec<(u32, Vec<u8>)>;
    fn process(h: &mut Self::Host, raw: Raw, evs: &mut Vec<v1::Event>);
    fn event(h: &mut Self::Host, e: &v1::Event);
    fn flush(h: &mut Self::Host) -> Vec<(String, String, String)>;
    fn call(h: &mut Self::Host, id: &str, method: &str, json: &str) -> Result<String, String>;
    fn ui_dir(h: &Self::Host, id: &str) -> Option<PathBuf>;
    fn ui_dirs(h: &Self::Host) -> Vec<(String, PathBuf)>;
}

/// `(is Send, is Sync)` of a type, as values: the inherent method exists only for a `Sync` one and wins over the trait's.
macro_rules! send_sync {
    ($t:ty) => {{
        #![allow(dead_code)]
        struct W<T>(std::marker::PhantomData<T>);
        trait Not {
            fn sync(&self) -> bool {
                false
            }
        }
        impl<T> Not for W<T> {}
        impl<T: Sync> W<T> {
            fn sync(&self) -> bool {
                true
            }
        }
        struct S<T>(std::marker::PhantomData<T>);
        trait NotSend {
            fn send(&self) -> bool {
                false
            }
        }
        impl<T> NotSend for S<T> {}
        impl<T: Send> S<T> {
            fn send(&self) -> bool {
                true
            }
        }
        (
            S::<$t>(std::marker::PhantomData).send(),
            W::<$t>(std::marker::PhantomData).sync(),
        )
    }};
}

macro_rules! implement {
    ($ty:ident, $m:ident) => {
        pub struct $ty;

        impl $ty {
            fn order_of(o: &Order) -> $m::Order {
                $m::Order {
                    preprocessor: o.0.clone(),
                    middleware: o.1.clone(),
                }
            }
        }

        impl Api for $ty {
            type Host = $m::Host;

            fn manifest_name() -> &'static str {
                $m::MANIFEST
            }
            fn event_kinds() -> Vec<&'static str> {
                $m::EVENT_KINDS.to_vec()
            }
            fn kind_name(k: &v1::event::Kind) -> &'static str {
                $m::kind_name(k)
            }
            fn parse(json: &[u8]) -> Result<String, String> {
                $m::Manifest::parse(json)
                    .map(|m| format!("{}\n{m:?}", serde_json::to_string(&m).unwrap()))
            }
            fn zip_manifest(bytes: &[u8]) -> Result<String, String> {
                $m::zip_manifest(std::io::Cursor::new(bytes.to_vec()))
                    .map(|m| serde_json::to_string(&m).unwrap())
            }
            fn zip_manifest_file(path: &Path) -> Result<String, String> {
                match std::fs::File::open(path) {
                    Ok(f) => $m::zip_manifest(f).map(|m| serde_json::to_string(&m).unwrap()),
                    Err(e) => Err(format!("open: {e}")),
                }
            }
            fn pack(dir: &Path, to: &Path) -> Result<String, String> {
                $m::pack(dir, to).map(|m| serde_json::to_string(&m).unwrap())
            }
            fn ui_file(dir: &Path, rel: &str) -> Option<(Vec<u8>, &'static str)> {
                $m::ui_file(dir, rel)
            }
            fn serde_info(json: &str) -> String {
                match serde_json::from_str::<Vec<$m::Info>>(json) {
                    Ok(v) => format!("{}\n{v:?}", serde_json::to_string(&v).unwrap()),
                    Err(e) => format!("error: {e}"),
                }
            }
            fn serde_order(json: &str) -> String {
                match serde_json::from_str::<$m::Order>(json) {
                    Ok(v) => format!("{}\n{v:?}", serde_json::to_string(&v).unwrap()),
                    Err(e) => format!("error: {e}"),
                }
            }
            fn serde_manifest(json: &str) -> String {
                match serde_json::from_str::<$m::Manifest>(json) {
                    Ok(v) => format!("{}\n{v:?}", serde_json::to_string(&v).unwrap()),
                    Err(e) => format!("error: {e}"),
                }
            }
            fn send_sync() -> (bool, bool) {
                send_sync!($m::Host)
            }

            fn none() -> $m::Host {
                $m::Host::none()
            }
            fn default_host() -> $m::Host {
                $m::Host::default()
            }
            fn load(
                d: &Dirs,
                app: &str,
                langs: &[String],
                off: &[String],
                order: &Order,
            ) -> $m::Host {
                $m::Host::load(
                    &$m::Folders {
                        extensions: d.extensions,
                        unpack: d.unpack,
                        data: d.data,
                    },
                    app,
                    langs,
                    off,
                    &Self::order_of(order),
                )
            }
            fn set_order(h: &mut $m::Host, o: &Order) {
                h.set_order(&Self::order_of(o))
            }
            fn order(h: &$m::Host) -> String {
                serde_json::to_string(&h.order()).unwrap()
            }
            fn list(h: &$m::Host) -> String {
                serde_json::to_string(&h.list()).unwrap()
            }
            fn list_debug(h: &$m::Host) -> String {
                format!("{:?}", h.list())
            }
            fn rewrites(h: &$m::Host, op: u32) -> bool {
                h.rewrites(op)
            }
            fn wants_raw(h: &$m::Host, op: u32) -> bool {
                h.wants_raw(op)
            }
            fn rewritten_kinds(h: &$m::Host) -> Vec<u32> {
                h.rewritten_kinds()
            }
            fn raw_kinds(h: &$m::Host) -> Vec<u32> {
                h.raw_kinds()
            }
            fn rewrite_message(
                h: &mut $m::Host,
                t: f64,
                flow: v1::Flow,
                opcode: u32,
                body: Option<&[u8]>,
            ) -> Vec<(u32, Vec<u8>)> {
                h.rewrite_message(t, flow, opcode, body)
            }
            fn process(h: &mut $m::Host, raw: Raw, evs: &mut Vec<v1::Event>) {
                h.process(raw, evs)
            }
            fn event(h: &mut $m::Host, e: &v1::Event) {
                h.event(e)
            }
            fn flush(h: &mut $m::Host) -> Vec<(String, String, String)> {
                h.flush()
                    .into_iter()
                    .map(|p| (p.ext, p.topic, p.json))
                    .collect()
            }
            fn call(
                h: &mut $m::Host,
                id: &str,
                method: &str,
                json: &str,
            ) -> Result<String, String> {
                h.call(id, method, json)
            }
            fn ui_dir(h: &$m::Host, id: &str) -> Option<PathBuf> {
                h.ui_dir(id)
            }
            fn ui_dirs(h: &$m::Host) -> Vec<(String, PathBuf)> {
                let mut v: Vec<_> = h.ui_dirs().into_iter().collect();
                v.sort();
                v
            }
        }
    };
}

implement!(Old, host_v0);
implement!(New, host_new);
