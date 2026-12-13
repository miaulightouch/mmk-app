//! `fs`: old and new run the same operations (put a file there, write, read, remove, set aside, load, `Writer`, `write_latest`),
//! each over its own temporary folder. After each operation what it returned, what was logged, what was found for the page
//! (`Found::told`) and the whole folder (names, kinds, bytes) must be the same.
//!
//! The log and the `Problem` are the new code's on both sides (the seam, see `mod.rs`); `take_logged` is per thread, so a line
//! logged by `write_latest`'s own thread is not seen by either.

use super::fs as old;
use crate::fs as new;
use proptest::prelude::*;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

trait Side {
    type W;
    type F: Default;
    type P;
    fn write_atomic(p: &Path, d: &[u8]) -> std::io::Result<()>;
    fn read_file(p: &Path) -> std::io::Result<Vec<u8>>;
    fn read(p: &Path) -> Option<Vec<u8>>;
    fn read_dir(p: &Path) -> Option<Vec<String>>;
    fn modified(p: &Path) -> bool;
    fn remove(p: &Path, dir: bool) -> bool;
    fn unused(p: &Path) -> Option<PathBuf>;
    fn set_aside(p: &Path) -> Option<PathBuf>;
    fn logged(p: &Path, r: std::io::Result<()>) -> Option<()>;
    fn found(p: &Path, r: std::io::Result<()>) -> Option<()>;
    fn load(p: &Path, f: &Self::F, as_read: bool) -> String;
    fn told(f: &Self::F) -> String;
    fn writer(p: PathBuf) -> Self::W;
    fn ticket(w: &Self::W) -> u64;
    fn wwrite(w: &Self::W, n: u64, d: Vec<u8>) -> std::io::Result<()>;
    fn wpath(w: &Self::W) -> PathBuf;
    fn pending() -> Self::P;
    fn latest(p: &Self::P, path: &Path, d: Vec<u8>);
    fn settled(p: &Self::P) -> bool;
}

macro_rules! side {
    ($name:ident, $m:ident) => {
        struct $name;
        impl Side for $name {
            type W = $m::Writer;
            type F = $m::Found;
            type P = $m::Pending;
            fn write_atomic(p: &Path, d: &[u8]) -> std::io::Result<()> {
                $m::write_atomic(p, d)
            }
            fn read_file(p: &Path) -> std::io::Result<Vec<u8>> {
                $m::read_file(p)
            }
            fn read(p: &Path) -> Option<Vec<u8>> {
                $m::read("read", p)
            }
            fn read_dir(p: &Path) -> Option<Vec<String>> {
                $m::read_dir("dir", p).map(|d| {
                    let mut v: Vec<String> = d
                        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                        .collect();
                    v.sort();
                    v
                })
            }
            fn modified(p: &Path) -> bool {
                $m::modified("modified", p).is_some()
            }
            fn remove(p: &Path, dir: bool) -> bool {
                $m::remove("remove", p, dir)
            }
            fn unused(p: &Path) -> Option<PathBuf> {
                $m::unused(p)
            }
            fn set_aside(p: &Path) -> Option<PathBuf> {
                $m::set_aside(p, "aside", &"why not")
            }
            fn logged(p: &Path, r: std::io::Result<()>) -> Option<()> {
                $m::logged("logged", p, r)
            }
            fn found(p: &Path, r: std::io::Result<()>) -> Option<()> {
                $m::found("found", p, r)
            }
            fn load(p: &Path, f: &Self::F, as_read: bool) -> String {
                let k = $m::load_json::<Vec<u32>>("load", p, f);
                if as_read {
                    return format!("read: {:?}", k.read());
                }
                let writable = k.writable();
                let shown = match &k {
                    $m::Kept::Read(v) => format!("Read({v:?})"),
                    $m::Kept::Missing => "Missing".to_string(),
                    $m::Kept::SetAside(a) => format!("SetAside({})", a.display()),
                    $m::Kept::Unreadable => "Unreadable".to_string(),
                };
                let or_default = k.or_default();
                format!("{shown} writable={writable} or_default={or_default:?}")
            }
            fn told(f: &Self::F) -> String {
                serde_json::to_string(
                    &f.told()
                        .iter()
                        .map(|p| (&p.r#where, &p.message))
                        .collect::<Vec<_>>(),
                )
                .unwrap()
            }
            fn writer(p: PathBuf) -> Self::W {
                $m::Writer::new(p)
            }
            fn ticket(w: &Self::W) -> u64 {
                w.ticket()
            }
            fn wwrite(w: &Self::W, n: u64, d: Vec<u8>) -> std::io::Result<()> {
                w.write(n, d)
            }
            fn wpath(w: &Self::W) -> PathBuf {
                w.path().to_path_buf()
            }
            fn pending() -> Self::P {
                Arc::new(parking_lot::Mutex::new((None, false)))
            }
            fn latest(p: &Self::P, path: &Path, d: Vec<u8>) {
                $m::write_latest(p, path, d, "latest")
            }
            fn settled(p: &Self::P) -> bool {
                !p.lock().1
            }
        }
    };
}
side!(Old, old);
side!(New, new);

#[derive(Clone, Copy, Debug)]
enum Cont {
    Valid,
    Empty,
    Truncated,
    WrongShape,
    Bom,
    NonUtf8,
    TrailingSpace,
    TrailingGarbage,
}

impl Cont {
    fn bytes(self) -> &'static [u8] {
        match self {
            Cont::Valid => b"[1,2]",
            Cont::Empty => b"",
            Cont::Truncated => b"[1,",
            Cont::WrongShape => b"{\"a\":1}",
            Cont::Bom => b"\xEF\xBB\xBF[1]",
            Cont::NonUtf8 => b"[\xFF\xFE]",
            Cont::TrailingSpace => b"[3] \n\t",
            Cont::TrailingGarbage => b"[1] x",
        }
    }
}

#[derive(Clone, Debug)]
enum Op {
    /// A file put there by the test (not by the code under test).
    Put(&'static str, Cont),
    MkDir(&'static str),
    /// The first `k` names `set_aside` would move `name` to.
    TakeNames(&'static str, u8),
    Write(&'static str, Vec<u8>),
    ReadFile(&'static str),
    Read(&'static str),
    ReadDir(&'static str),
    Modified(&'static str),
    Remove(&'static str, bool),
    Unused(&'static str),
    SetAside(&'static str),
    Logged(&'static str, bool),
    Found(&'static str, bool),
    /// `load_json`; and what `or_default` gives (false) or what `read` gives (true).
    Load(&'static str, bool),
    Ticket,
    /// A write by the writer of `w.dat`: with a new ticket (0), the last one (1), 0 (2) or the first (3).
    WWrite(u8, Vec<u8>),
    Latest(&'static str, Vec<u8>),
}

const NAMES: &[&str] = &[
    "a.json",
    "b.json",
    "d",
    "d/e.json",
    "sub/c.json",
    "a.json.bad",
    "a.json.bad.2",
    "w.dat",
    "x/y/z.json",
    "a.json.5",
];

fn name() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(NAMES)
}

fn cont() -> impl Strategy<Value = Cont> {
    proptest::sample::select(
        &[
            Cont::Valid,
            Cont::Empty,
            Cont::Truncated,
            Cont::WrongShape,
            Cont::Bom,
            Cont::NonUtf8,
            Cont::TrailingSpace,
            Cont::TrailingGarbage,
        ][..],
    )
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => proptest::collection::vec(any::<u8>(), 0..24),
        1 => Just(Vec::new()),
        1 => proptest::collection::vec(any::<u8>(), 1000..5000),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (name(), cont()).prop_map(|(n, c)| Op::Put(n, c)),
        2 => name().prop_map(Op::MkDir),
        2 => (name(), 0u8..4).prop_map(|(n, k)| Op::TakeNames(n, k)),
        6 => (name(), bytes()).prop_map(|(n, b)| Op::Write(n, b)),
        3 => name().prop_map(Op::ReadFile),
        3 => name().prop_map(Op::Read),
        // Reading a folder as a file takes ~100 ms on Windows (the refused-read retries): not often.
        1 => name().prop_map(Op::ReadDir),
        2 => name().prop_map(Op::Modified),
        4 => (name(), any::<bool>()).prop_map(|(n, d)| Op::Remove(n, d)),
        3 => name().prop_map(Op::Unused),
        4 => name().prop_map(Op::SetAside),
        2 => (name(), any::<bool>()).prop_map(|(n, e)| Op::Logged(n, e)),
        2 => (name(), any::<bool>()).prop_map(|(n, e)| Op::Found(n, e)),
        8 => name().prop_map(|n| Op::Load(n, false)),
        4 => name().prop_map(|n| Op::Load(n, true)),
        2 => Just(Op::Ticket),
        4 => (0u8..4, bytes()).prop_map(|(s, b)| Op::WWrite(s, b)),
        3 => (name(), bytes()).prop_map(|(n, b)| Op::Latest(n, b)),
    ]
}

struct Ctx<S: Side> {
    dir: tempfile::TempDir,
    found: S::F,
    writer: S::W,
    pending: S::P,
    tickets: Vec<u64>,
}

impl<S: Side> Ctx<S> {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let writer = S::writer(dir.path().join("w.dat"));
        Ctx {
            dir,
            found: S::F::default(),
            writer,
            pending: S::pending(),
            tickets: vec![],
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn io<T: std::fmt::Debug>(r: &std::io::Result<T>) -> String {
    format!("{:?}", r.as_ref().map_err(|e| (e.kind(), e.to_string())))
}

/// Everything under `dir`: names, whether a folder, the bytes of a file.
fn snapshot(dir: &Path) -> String {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let rel = e
                .path()
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if e.path().is_dir() {
                out.push(format!("{rel}/"));
                walk(base, &e.path(), out);
            } else {
                out.push(format!("{rel} = {:?}", std::fs::read(e.path()).unwrap()));
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.join("\n")
}

fn run<S: Side>(c: &mut Ctx<S>, op: &Op, taken: &dyn Fn() -> Vec<String>) -> String {
    let mut o = String::new();
    // What the op returned.
    match op {
        Op::Put(n, k) => {
            let p = c.path(n);
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(p, k.bytes());
        }
        Op::MkDir(n) => {
            let _ = std::fs::create_dir_all(c.path(n));
        }
        Op::TakeNames(n, k) => {
            for i in 1..=*k {
                let mut p = c.path(n).into_os_string();
                p.push(".bad");
                if i > 1 {
                    p.push(format!(".{i}"));
                }
                let _ = std::fs::write(p, b"kept before");
            }
        }
        Op::Write(n, b) => write!(o, "{}", io(&S::write_atomic(&c.path(n), b))).unwrap(),
        Op::ReadFile(n) => write!(o, "{}", io(&S::read_file(&c.path(n)))).unwrap(),
        Op::Read(n) => write!(o, "{:?}", S::read(&c.path(n))).unwrap(),
        Op::ReadDir(n) => write!(o, "{:?}", S::read_dir(&c.path(n))).unwrap(),
        Op::Modified(n) => write!(o, "{}", S::modified(&c.path(n))).unwrap(),
        Op::Remove(n, d) => write!(o, "{}", S::remove(&c.path(n), *d)).unwrap(),
        Op::Unused(n) => write!(
            o,
            "{:?}",
            S::unused(&c.path(n)).map(|p| p.display().to_string())
        )
        .unwrap(),
        Op::SetAside(n) => write!(
            o,
            "{:?}",
            S::set_aside(&c.path(n)).map(|p| p.display().to_string())
        )
        .unwrap(),
        Op::Logged(n, ok) => {
            let r = if *ok {
                Ok(())
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "refused",
                ))
            };
            write!(o, "{:?}", S::logged(&c.path(n), r)).unwrap()
        }
        Op::Found(n, ok) => {
            let r = if *ok {
                Ok(())
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::NotFound))
            };
            let r2 = if *ok {
                Ok(())
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::Other, "boom"))
            };
            write!(
                o,
                "{:?} {:?}",
                S::found(&c.path(n), r),
                S::found(&c.path(n), r2)
            )
            .unwrap()
        }
        Op::Load(n, r) => write!(o, "{}", S::load(&c.path(n), &c.found, *r)).unwrap(),
        Op::Ticket => {
            let t = S::ticket(&c.writer);
            c.tickets.push(t);
            write!(o, "{t}").unwrap()
        }
        Op::WWrite(sel, b) => {
            let n = match sel {
                0 => {
                    let t = S::ticket(&c.writer);
                    c.tickets.push(t);
                    t
                }
                1 => c.tickets.last().copied().unwrap_or(0),
                2 => 0,
                _ => c.tickets.first().copied().unwrap_or(0),
            };
            write!(o, "{n} {}", io(&S::wwrite(&c.writer, n, b.clone()))).unwrap()
        }
        Op::Latest(n, b) => {
            S::latest(&c.pending, &c.path(n), b.clone());
            let t = std::time::Instant::now();
            while !S::settled(&c.pending) {
                assert!(t.elapsed().as_secs() < 20, "write_latest does not end");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }
    // What was logged, what the page was told, and the folder.
    write!(
        o,
        "\nlogged: {:?}\ntold: {}\nwriter: {}\n{}",
        taken(),
        S::told(&c.found),
        S::wpath(&c.writer).display(),
        snapshot(c.dir.path())
    )
    .unwrap();
    // The two folders differ in their name only.
    o.replace(&c.dir.path().to_string_lossy().into_owned(), "<D>")
        .replace(&c.dir.path().to_string_lossy().replace('\\', "\\\\"), "<D>")
        .replace('\\', "/")
}

proptest! {
    #[test]
    fn the_same_results_logs_findings_and_files(ops in proptest::collection::vec(op(), 1..14)) {
        let mut o: Ctx<Old> = Ctx::new();
        let mut n: Ctx<New> = Ctx::new();
        let _ = crate::log::take_logged();
        for (i, op) in ops.iter().enumerate() {
            let a = run(&mut o, op, &crate::log::take_logged);
            let b = run(&mut n, op, &crate::log::take_logged);
            prop_assert_eq!(a, b, "after step {} {:?}", i, op);
        }
    }
}

/// `unused` and `set_aside` at the end of their names: the 9998th and 9999th are free or taken.
#[test]
fn the_last_names_of_set_aside_are_the_same() {
    fn go<S: Side>() -> Vec<String> {
        let c: Ctx<S> = Ctx::new();
        let a = c.path("a.json");
        let mut seen = vec![];
        seen.push(format!(
            "{:?}",
            S::unused(&a.with_file_name("a.json.bad")).map(|p| p
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned())
        ));
        for n in 1..10_000u32 {
            let mut p = a.clone().into_os_string();
            p.push(".bad");
            if n > 1 {
                p.push(format!(".{n}"));
            }
            std::fs::write(&p, b"kept before").unwrap();
            if matches!(n, 1 | 2 | 9997 | 9998 | 9999) {
                seen.push(format!(
                    "{n}: {:?}",
                    S::unused(&a.with_file_name("a.json.bad")).map(|p| p
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned())
                ));
            }
        }
        std::fs::write(&a, b"{").unwrap();
        let _ = crate::log::take_logged();
        seen.push(format!(
            "{:?}",
            S::set_aside(&a).map(|p| p.display().to_string())
        ));
        seen.push(c.dir.path().display().to_string());
        let dir = c.dir.path().to_string_lossy().into_owned();
        seen.push(S::load(&a, &c.found, false));
        seen.push(S::told(&c.found));
        seen.push(format!("{:?}", crate::log::take_logged()));
        seen.into_iter()
            .map(|s| s.replace(&dir, "<D>").replace('\\', "/"))
            .collect()
    }
    let (o, n) = (go::<Old>(), go::<New>());
    assert_eq!(o[..o.len() - 1], n[..n.len() - 1]);
}

/// Many writers of one file, the tickets handed in the opposite order (the fixed case of the module's tests): the file ends
/// with the newest.
#[test]
fn tickets_handed_in_backwards_end_with_the_newest() {
    fn go<S: Side>() -> (Vec<String>, Vec<u8>)
    where
        S::W: Send + Sync + 'static,
    {
        let dir = tempfile::tempdir().unwrap();
        let w = Arc::new(S::writer(dir.path().join("f")));
        let tickets: Vec<u64> = (0..64).map(|_| S::ticket(&w)).collect();
        let hs: Vec<_> = tickets
            .iter()
            .rev()
            .map(|&t| {
                let w = w.clone();
                std::thread::spawn(move || io(&S::wwrite(&w, t, t.to_string().into_bytes())))
            })
            .collect();
        let rs: Vec<String> = hs.into_iter().map(|h| h.join().unwrap()).collect();
        let later = io(&S::wwrite(&w, 3, b"3".to_vec()));
        let mut rs = rs;
        rs.push(later);
        (rs, std::fs::read(dir.path().join("f")).unwrap())
    }
    let (o, n) = (go::<Old>(), go::<New>());
    assert_eq!(o.1, b"64");
    assert_eq!(o, n);
}

/// A name with no folder (`x`, written in the working folder): its parent is empty, which means the working folder.
#[test]
fn a_bare_name_is_written_in_the_working_folder_by_both() {
    fn go<S: Side>(tag: &str) -> String {
        let name = format!(".oracle-v0-{}-{tag}.tmp-test", std::process::id());
        let r = io(&S::write_atomic(Path::new(&name), b"bare"));
        let back = std::fs::read(&name).ok();
        let _ = std::fs::remove_file(&name);
        format!("{r} {back:?}")
    }
    let (o, n) = (go::<Old>("old"), go::<New>("new"));
    assert_eq!(o, n);
    assert!(o.contains("Ok(())") && o.contains("Some("), "{o}");
}
