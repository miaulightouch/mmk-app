//! Locating, spawning and supervising the core process.

pub mod backoff;
pub mod locate;
pub mod process;
pub mod session;

pub use backoff::Backoff;
pub use locate::core_path;
pub use process::{CoreProcess, spawn};
