//! The old implementation of `fs`, `log` and `msg`, frozen at the tag `oracle-v0` (commit 7e74540), and the tests
//! that compare it with the new modules (`spec/README.md`, `spec/fs-log-msg.md`).
//!
//! `fs.rs`, `log.rs` and `msg.rs` here are the old files as they were at that tag, with one change: the `tests` module at the
//! end is removed (the new tests replace it). The test-only hooks outside it stay. Never edit them.
//!
//! The copies are compiled inside the library's own test build (`lib.rs`), so what they reach through `crate::` (the log, the
//! `Msg`, the web view's `Problem`, the engine's `local_time`) is the real, new code: the seam is shared, the module under test
//! is the one compared.
#![allow(dead_code, unused_imports)]

mod fs;
mod msg;

mod diff_fs;
mod diff_msg;
