//! Extensions for MMK: the host that finds and loads them, and the messages and C symbols they speak.

pub mod abi;
#[cfg(feature = "host")]
pub mod host;

/// Messages between MMK and a backend (`mmk.ext.v1`).
pub mod proto {
    include!(concat!(env!("OUT_DIR"), "/mmk.ext.v1.rs"));
}

pub use mmk_proto;
pub use prost::Message;
