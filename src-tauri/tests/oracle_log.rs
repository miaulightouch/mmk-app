//! `log`: old and new run the same operations (start over a folder, a line of some level and size, stderr on and off), each
//! in its own folder. The files `mmk.log` and `mmk.old.log` must stay the same, byte for byte, and so must what a test is told
//! (`take_logged`).
//!
//! Each copy of the module has its own statics, so the two do not meet. This is a test binary of its own: `init` chains a panic
//! hook of the process that writes to the log, and a panic of another test (some tests panic on purpose) would write to it.
//! The clock is not read: the engine's `local_time` is a fixed text here (it is not part of the module).

#![allow(dead_code)]

// What the module reaches in its crate (`crate::engine::local_time`, `crate::COMMIT`), and the two copies.
mod engine {
    pub(crate) fn local_time(_unix: f64) -> String {
        "2000-01-01 00:00:00.000".to_string()
    }
}
pub(crate) const COMMIT: &str = "oracle";
#[path = "../src/log.rs"]
mod new;
#[path = "oracle_v0/log.rs"]
mod old;

use proptest::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The size at which the file is moved (spec LOG-1).
const MAX: usize = 1 << 20;
/// The time at the start of a line, `YYYY-MM-DD hh:mm:ss.mmm `, and the space after it.
const TIME: usize = 24;

trait Side {
    fn init(dir: &Path);
    fn line(level: u8, msg: &str);
    fn set_stderr(on: bool);
    fn taken() -> Vec<String>;
}

macro_rules! side {
    ($name:ident, $m:ident) => {
        struct $name;
        impl Side for $name {
            fn init(dir: &Path) {
                $m::init(dir)
            }
            fn line(level: u8, msg: &str) {
                match level {
                    0 => $m::info(format_args!("{msg}")),
                    1 => $m::warn(format_args!("{msg}")),
                    _ => $m::error(format_args!("{msg}")),
                }
            }
            fn set_stderr(on: bool) {
                $m::set_stderr(on)
            }
            fn taken() -> Vec<String> {
                $m::take_logged()
            }
        }
    };
}
side!(Old, old);
side!(New, new);

#[derive(Clone, Debug)]
enum Folder {
    /// A folder that is there.
    Plain,
    /// One that is not there yet, two levels down.
    Missing,
    /// A file where the folder should be.
    AFile,
}

#[derive(Clone, Debug)]
enum Before {
    Nothing,
    /// A `mmk.log` of that many bytes.
    Log(usize),
}

#[derive(Clone, Debug)]
enum Size {
    Tiny(String),
    /// Some hundreds of KiB.
    Big(usize),
    /// A line that takes the file to exactly `MAX + delta` bytes (when it can).
    Exact(i32),
}

#[derive(Clone, Debug)]
enum Op {
    Init {
        folder: Folder,
        before: Before,
        old_log: bool,
    },
    Line {
        level: u8,
        size: Size,
    },
    Stderr(bool),
}

fn op() -> impl Strategy<Value = Op> {
    let before = prop_oneof![
        3 => Just(Before::Nothing),
        1 => (0usize..200).prop_map(Before::Log),
        2 => prop_oneof![Just(MAX - 1), Just(MAX), Just(MAX + 1)].prop_map(Before::Log),
    ];
    let folder =
        prop_oneof![5 => Just(Folder::Plain), 2 => Just(Folder::Missing), 1 => Just(Folder::AFile)];
    let size = prop_oneof![
        8 => "[ -~\n漢é]{0,40}".prop_map(Size::Tiny),
        2 => (300_000usize..700_000).prop_map(Size::Big),
        3 => (-2i32..=2).prop_map(Size::Exact),
        // Over the size alone (the file starts over with a line that does not fit).
        1 => Just(Size::Big(MAX + 5)),
    ];
    prop_oneof![
        2 => (folder, before, any::<bool>()).prop_map(|(folder, before, old_log)| Op::Init { folder, before, old_log }),
        10 => (0u8..3, size).prop_map(|(level, size)| Op::Line { level, size }),
        1 => any::<bool>().prop_map(Op::Stderr),
    ]
}

/// What the harness knows of a side: its folder and the folder `init` was last given.
struct Ctx {
    base: tempfile::TempDir,
    started: Option<PathBuf>,
}

fn dir_of(c: &Ctx, folder: &Folder) -> PathBuf {
    match folder {
        Folder::Plain => c.base.path().join("d"),
        Folder::Missing => c.base.path().join("m").join("n"),
        Folder::AFile => c.base.path().join("f"),
    }
}

fn prepare(c: &Ctx, folder: &Folder, before: &Before, old_log: bool) -> PathBuf {
    let d = dir_of(c, folder);
    match folder {
        Folder::Plain => {
            std::fs::create_dir_all(&d).unwrap();
        }
        Folder::Missing => {}
        Folder::AFile => std::fs::write(&d, b"not a folder").unwrap(),
    }
    if let (Folder::Plain, Before::Log(n)) = (folder, before) {
        // Ends with a newline, so that the next line starts a line of the file .
        let mut b = vec![b'x'; *n];
        if let Some(last) = b.last_mut() {
            *last = b'\n';
        }
        std::fs::write(d.join("mmk.log"), b).unwrap();
    }
    if let (Folder::Plain, true) = (folder, old_log) {
        std::fs::write(d.join("mmk.old.log"), b"older").unwrap();
    }
    d
}

/// The two files of a started log.
fn files(c: &Ctx) -> Vec<(String, Vec<u8>)> {
    let Some(d) = &c.started else { return vec![] };
    ["mmk.log", "mmk.old.log"]
        .iter()
        .filter_map(|n| std::fs::read(d.join(n)).ok().map(|b| (n.to_string(), b)))
        .collect()
}

fn level_name(level: u8) -> &'static str {
    ["INFO", "WARN", "ERROR"][level as usize]
}

/// The text of a line of `size` for a log that holds `len` bytes now.
fn text_of(size: &Size, level: u8, len: usize) -> String {
    match size {
        Size::Tiny(s) => s.clone(),
        Size::Big(n) => "b".repeat(*n),
        Size::Exact(delta) => {
            // time, space, level, space, message, newline.
            let overhead = TIME + level_name(level).len() + 1 + 1;
            let want = (MAX as i64 + *delta as i64) - len as i64 - overhead as i64;
            "e".repeat(want.max(0) as usize)
        }
    }
}

fn apply<S: Side>(c: &mut Ctx, op: &Op, msg: &str) {
    match op {
        Op::Init {
            folder,
            before,
            old_log,
        } => {
            let d = prepare(c, folder, before, *old_log);
            S::init(&d);
            c.started = Some(d);
        }
        Op::Line { level, .. } => S::line(*level, msg),
        Op::Stderr(on) => S::set_stderr(*on),
    }
}

fn current_len(c: &Ctx) -> usize {
    c.started
        .as_ref()
        .and_then(|d| std::fs::metadata(d.join("mmk.log")).ok())
        .map_or(0, |m| m.len() as usize)
}

/// The two copies' statics are shared by the tests of this file: one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    #[test]
    fn the_same_files_and_lines_come_out(ops in proptest::collection::vec(op(), 1..10)) {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut o = Ctx { base: tempfile::tempdir().unwrap(), started: None };
        let mut n = Ctx { base: tempfile::tempdir().unwrap(), started: None };
        // Anything left from another test on this thread.
        let _ = (Old::taken(), New::taken());
        for (i, op) in ops.iter().enumerate() {
            // The size of an exact line is worked out from the old side's file; the new side must have the same length.
            let msg = match op {
                Op::Line { level, size } => text_of(size, *level, current_len(&o)),
                _ => String::new(),
            };
            apply::<Old>(&mut o, op, &msg);
            apply::<New>(&mut n, op, &msg);
            prop_assert_eq!(Old::taken(), New::taken(), "lines noted after step {} {:?}", i, op);
            let (fo, fn_) = (files(&o), files(&n));
            prop_assert_eq!(
                fo.iter().map(|(a, b)| (a.clone(), b.len())).collect::<Vec<_>>(),
                fn_.iter().map(|(a, b)| (a.clone(), b.len())).collect::<Vec<_>>(),
                "files after step {} {:?}", i, op
            );
            // Byte for byte (compared as a flag: a failing message of a megabyte is no use).
            prop_assert!(fo == fn_, "contents differ after step {} {:?}", i, op);
        }
    }
}

/// A log near the limit when the app starts: the sizes either side of it, with and without an older one to replace. (The
/// check in `init` and the one in the writing of a line move the file in the same cases once `init` has written its lines.)
#[test]
fn a_log_at_the_limit_is_kept_and_one_over_is_moved() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for len in [MAX - 300, MAX - 1, MAX, MAX + 1] {
        for old_log in [false, true] {
            let before = Before::Log(len);
            let mut seen = vec![];
            for side in 0..2 {
                let mut c = Ctx {
                    base: tempfile::tempdir().unwrap(),
                    started: None,
                };
                let op = Op::Init {
                    folder: Folder::Plain,
                    before: before.clone(),
                    old_log,
                };
                if side == 0 {
                    apply::<Old>(&mut c, &op, "");
                    let _ = Old::taken();
                } else {
                    apply::<New>(&mut c, &op, "");
                    let _ = New::taken();
                }
                seen.push(files(&c));
            }
            assert!(seen[0] == seen[1], "log of {len} bytes, old log {old_log}");
            let older = seen[0]
                .iter()
                .find(|(n, _)| n == "mmk.old.log")
                .map(|(_, b)| b.len());
            // The two lines `init` writes (about 130 bytes) do not fit after the last three: the first of them moves the file.
            let expected = if len > MAX - 300 {
                Some(len)
            } else if old_log {
                Some(5)
            } else {
                None
            };
            assert_eq!(older, expected, "log of {len} bytes, old log {old_log}");
        }
    }
}
