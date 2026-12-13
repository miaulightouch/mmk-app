//! Diff tests of the extension host (`ext/src/host`, `ext/src/abi.rs`) against the frozen old code (oracle).
//!
//! `oracle_v0/{abi,host}.rs` are the code of commit 7e74540, never edited, except that the last lines of `host.rs`
//! (`#[cfg(test)] mod tests;` and the blank line above it) were deleted: that unit-test file is gone. The new code and
//! the old get the same inputs, in folders of their own (`v0`, `v1` of equal length, so that lengths in the bytes the
//! backend is given agree) and must give the same observable output: values returned, `list()` after every step,
//! the files left on disk, and what the test backend (`testkit-backend`) was called with, in order.
//!
//! What the old unit tests (`ext/src/host/tests.rs`, 7e74540) covered, and where it is now:
//! - `a_manifest_is_checked`, `what_a_manifest_shows_is_a_key...`: `manifest_*`, `load_*` (languages, `speaks`);
//! - `a_registration_is_checked`: `registrations_*`, `backend_start_*` (every check of `registered`, through a backend);
//! - `every_kind_has_a_name`: `kinds_and_constants` (every kind of `Event.kind`, by tag);
//! - `zips_and_folders_load_and_broken_ones_are_listed`, `a_zip_reaching_outside...`, `zips_are_not_unpacked_inside...`:
//!   `load_*` (vectors V8-V12 and generated folders and zips).
#![cfg(feature = "host")]

use mmk_ext::host as host_new;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use std::path::Path;

#[path = "oracle_v0/abi.rs"]
#[allow(dead_code)]
mod abi;
mod proto {
    include!(concat!(env!("OUT_DIR"), "/mmk.ext.v1.rs"));
}
#[path = "oracle_v0/host.rs"]
#[allow(dead_code, unused_imports)]
mod host_v0;

#[path = "oracle_host/api.rs"]
mod api;
#[path = "oracle_host/fixtures.rs"]
mod fixtures;
#[path = "oracle_host/strategies.rs"]
mod strategies;

use api::{Api, Dirs, New, Old};
use fixtures::*;
use strategies::*;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

// ---- running both ----

/// `s` with the test's root folder written as `<R>` (as text, and as it is escaped in JSON and Debug output).
fn norm(s: &str, root: &Path) -> String {
    let r = root.display().to_string();
    s.replace(&r.replace('\\', "\\\\"), "<R>")
        .replace(&r, "<R>")
}

/// One probe of the host: every answer that depends on what is loaded.
fn state<A: Api>(h: &A::Host) -> Vec<String> {
    let ids = [
        "alpha", "beta", "gamma", "zid", "e1", "e2", "e3", "a.zip", "b.zip", "Zdir", "m", "n1",
        "nope", "",
    ];
    vec![
        format!("list {}", A::list(h)),
        format!("list-debug {}", A::list_debug(h)),
        format!("order {}", A::order(h)),
        format!(
            "kinds raw {:?} rewritten {:?}",
            A::raw_kinds(h),
            A::rewritten_kinds(h)
        ),
        format!(
            "wants/rewrites {:?}",
            (0..10u32)
                .chain([u32::MAX])
                .map(|o| (A::wants_raw(h, o), A::rewrites(h, o)))
                .collect::<Vec<_>>()
        ),
        format!("ui_dirs {:?}", A::ui_dirs(h)),
        format!(
            "ui_dir {:?}",
            ids.iter().map(|i| A::ui_dir(h, i)).collect::<Vec<_>>()
        ),
    ]
}

fn apply<A: Api>(h: &mut A::Host, op: &Op) -> Vec<String> {
    match op {
        Op::Rewrite {
            t,
            flow,
            opcode,
            body,
        } => vec![format!(
            "rewrite {:?}",
            A::rewrite_message(h, *t, flow.clone(), *opcode, body.as_deref())
        )],
        Op::Process { raw, evs } => {
            let mut evs: Vec<_> = evs.iter().copied().map(to_event).collect();
            let raw = raw
                .as_ref()
                .map(|(t, f, o, b)| (*t, f.clone(), *o, b.as_deref()));
            A::process(h, raw, &mut evs);
            use prost::Message;
            vec![format!(
                "process {:?}",
                evs.iter()
                    .map(|e| hex(&e.encode_to_vec()))
                    .collect::<Vec<_>>()
            )]
        }
        Op::Event(e) => {
            A::event(h, &to_event(*e));
            vec!["event".into()]
        }
        Op::Flush => vec![format!("flush {:?}", A::flush(h))],
        Op::Call { id, method, json } => vec![format!("call {:?}", A::call(h, id, method, json))],
        Op::SetOrder(o) => {
            A::set_order(h, o);
            vec!["set_order".into()]
        }
    }
}

/// Makes `sc` under `root`, loads it, applies `ops`, drops the host; everything seen on the way.
fn run<A: Api>(root: &Path, sc: &Scenario, ops: &[Op]) -> Vec<String> {
    let p = materialise(sc, root);
    let mut log = vec![];
    {
        let mut h = A::load(
            &Dirs {
                extensions: &p.extensions,
                unpack: &p.unpack,
                data: &p.data,
            },
            &sc.app,
            &sc.langs,
            &sc.off,
            &sc.order,
        );
        log.extend(state::<A>(&h));
        for op in ops {
            log.extend(apply::<A>(&mut h, op));
            log.extend(state::<A>(&h));
        }
        log.push("dropping".into());
    }
    log.push("tree".into());
    log.extend(snapshot(root));
    log.push("trace".into());
    let trace = std::fs::read_to_string(p.data.join("trace.txt")).unwrap_or_default();
    log.extend(trace.lines().map(String::from));
    log.into_iter().map(|l| norm(&l, root)).collect()
}

fn same(what: &str, old: Vec<String>, new: Vec<String>) -> Result<(), TestCaseError> {
    if old == new {
        return Ok(());
    }
    let i = old
        .iter()
        .zip(&new)
        .position(|(a, b)| a != b)
        .unwrap_or(old.len().min(new.len()));
    let before = old[..i]
        .iter()
        .rev()
        .take(2)
        .rev()
        .cloned()
        .collect::<Vec<_>>();
    Err(TestCaseError::fail(format!(
        "{what}: old and new differ at line {i}\n  old: {:?}\n  new: {:?}\n  before: {before:#?}",
        old.get(i),
        new.get(i)
    )))
}

/// Runs `sc` and `ops` on the old and the new host (each in a folder of its own) and compares everything.
fn diff(sc: &Scenario, ops: &[Op]) -> Result<(), TestCaseError> {
    let tmp = tempfile::tempdir().unwrap();
    let (r0, r1) = (tmp.path().join("v0"), tmp.path().join("v1"));
    std::fs::create_dir(&r0).unwrap();
    std::fs::create_dir(&r1).unwrap();
    let old = run::<Old>(&r0, sc, ops);
    let new = run::<New>(&r1, sc, ops);
    same("load", old, new)
}

/// The log of the old host, for a test that also fixes what the answer is.
fn old_log(sc: &Scenario, ops: &[Op]) -> Vec<String> {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path().join("v0");
    std::fs::create_dir(&r).unwrap();
    run::<Old>(&r, sc, ops)
}

fn err_of(r: Result<String, String>) -> String {
    r.expect_err("an error")
}

// ---- constants, kinds, abi ----

#[test]
fn kinds_and_constants() {
    assert_eq!(Old::manifest_name(), New::manifest_name());
    assert_eq!(Old::event_kinds(), New::event_kinds());
    assert_eq!(Old::event_kinds().len(), 25);
    // Every kind of `Event.kind`, by its tag in mmk.proto.
    let tags = event_tags();
    assert!(tags.len() >= 26, "{tags:?}");
    let mut named = vec![];
    for t in tags {
        let e = make_event(t, 0);
        let k = e.kind.as_ref().unwrap();
        assert_eq!(Old::kind_name(k), New::kind_name(k), "tag {t}");
        named.push(New::kind_name(k));
    }
    named.retain(|n| *n != "self_identity");
    named.sort_unstable();
    let mut listed = New::event_kinds();
    listed.sort_unstable();
    assert_eq!(named, listed);
    // Send and Sync: as the old.
    assert_eq!(Old::send_sync(), New::send_sync());
    // No extensions, and the default host.
    let (o, n) = (Old::none(), New::none());
    assert_eq!(state::<Old>(&o), state::<New>(&n));
    let (o, n) = (Old::default_host(), New::default_host());
    assert_eq!(state::<Old>(&o), state::<New>(&n));
}

#[test]
fn abi_constants_and_buf() {
    use mmk_ext::abi as new;
    assert_eq!(abi::VERSION, new::VERSION);
    assert_eq!(
        (abi::OK, abi::FAILED, abi::PANICKED),
        (new::OK, new::FAILED, new::PANICKED)
    );
    for (a, b) in [
        (abi::SYM_ABI, new::SYM_ABI),
        (abi::SYM_NEW, new::SYM_NEW),
        (abi::SYM_FEED, new::SYM_FEED),
        (abi::SYM_CALL, new::SYM_CALL),
        (abi::SYM_FREE, new::SYM_FREE),
        (abi::SYM_DROP, new::SYM_DROP),
    ] {
        assert_eq!(a, b);
    }
    assert_eq!(
        std::mem::size_of::<abi::Buf>(),
        std::mem::size_of::<new::Buf>()
    );
    assert_eq!(
        std::mem::align_of::<abi::Buf>(),
        std::mem::align_of::<new::Buf>()
    );
    let (e0, e1) = (abi::Buf::EMPTY, new::Buf::EMPTY);
    assert_eq!((e0.ptr, e0.len, e0.cap), (e1.ptr, e1.len, e1.cap));
    // The field order is the C layout.
    let b = new::Buf {
        ptr: 1 as *mut u8,
        len: 2,
        cap: 3,
    };
    let words: [usize; 3] = unsafe { std::mem::transmute(b) };
    assert_eq!(words, [1, 2, 3]);
    let b = abi::Buf {
        ptr: 1 as *mut u8,
        len: 2,
        cap: 3,
    };
    let words: [usize; 3] = unsafe { std::mem::transmute(b) };
    assert_eq!(words, [1, 2, 3]);
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn buf_round_trips(bytes in prop::collection::vec(any::<u8>(), 0..40), extra in 0..20usize, junk in any::<(usize, usize)>()) {
        let made = || {
            let mut v = Vec::with_capacity(bytes.len() + extra);
            v.extend_from_slice(&bytes);
            v
        };
        let (o, n) = (abi::Buf::from_vec(made()), mmk_ext::abi::Buf::from_vec(made()));
        prop_assert_eq!(o.ptr.is_null(), n.ptr.is_null());
        prop_assert_eq!((o.len, o.cap), (n.len, n.cap));
        prop_assert_eq!(unsafe { o.as_slice() }, unsafe { n.as_slice() });
        prop_assert_eq!(unsafe { o.as_slice() }, &bytes[..]);
        let (ov, nv) = (unsafe { o.into_vec() }, unsafe { n.into_vec() });
        prop_assert_eq!(&ov, &nv);
        prop_assert_eq!(ov.capacity(), nv.capacity());
        // A null pointer is no bytes, whatever the length and capacity say.
        let (o, n) = (
            abi::Buf { ptr: std::ptr::null_mut(), len: junk.0, cap: junk.1 },
            mmk_ext::abi::Buf { ptr: std::ptr::null_mut(), len: junk.0, cap: junk.1 },
        );
        let (os, ns) = (unsafe { o.as_slice() }.is_empty(), unsafe { n.as_slice() }.is_empty());
        prop_assert!(os && ns);
        let (ov, nv) = (unsafe { o.into_vec() }.is_empty(), unsafe { n.into_vec() }.is_empty());
        prop_assert!(ov && nv);
        // Made by one, taken back by the other (the same allocator here).
        let o = abi::Buf::from_vec(bytes.clone());
        let n = mmk_ext::abi::Buf { ptr: o.ptr, len: o.len, cap: o.cap };
        prop_assert_eq!(unsafe { n.into_vec() }, bytes);
    }
}

// ---- manifests ----

fn parse_both(bytes: &[u8]) -> Result<(), TestCaseError> {
    same(
        "Manifest::parse",
        vec![format!("{:?}", Old::parse(bytes))],
        vec![format!("{:?}", New::parse(bytes))],
    )?;
    same(
        "serde Manifest",
        vec![Old::serde_manifest(&String::from_utf8_lossy(bytes))],
        vec![New::serde_manifest(&String::from_utf8_lossy(bytes))],
    )
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn manifest_generated(text in manifest_text()) {
        parse_both(text.as_bytes())?;
    }

    #[test]
    fn manifest_bytes(bytes in prop::collection::vec(any::<u8>(), 0..60)) {
        parse_both(&bytes)?;
    }
}

#[test]
fn manifest_vectors() {
    // The vectors of spec section 7 (V1-V7), with the answers the old code gives.
    let l = |keys: &str| format!(r#""locales":{{"zh-TW":{keys},"ja":{keys},"en":{keys}}}"#,);
    let m = |id: &str, extra: &str| {
        format!(
            r#"{{"id":{id:?},"name":"n","version":"1","contract":1,{extra}{}}}"#,
            l(r#"{"n":"a","t":"b"}"#)
        )
    };
    let ui = r#""ui":{"entry":"ui/i.js","pages":[{"id":"main","title":"t"}]},"#;
    let cases: Vec<(String, Option<&str>)> = vec![
        (
            String::new(),
            Some("manifest.json: EOF while parsing a value at line 1 column 0"),
        ),
        (
            "{}".into(),
            Some("manifest.json: missing field `id` at line 1 column 2"),
        ),
        (
            r#"{"id":"x"}"#.into(),
            Some("manifest.json: missing field `name` at line 1 column 10"),
        ),
        (
            m("Bad_ID", ui),
            Some(r#"id "Bad_ID": only lower-case letters, digits and -"#),
        ),
        (
            m("", ui),
            Some(r#"id "": only lower-case letters, digits and -"#),
        ),
        (m(&"a".repeat(65), ui), None),
        (
            m("é", ui),
            Some(r#"id "é": only lower-case letters, digits and -"#),
        ),
        (m(&"a".repeat(64), ui), Some("")),
        (
            m("x", ui).replace("\"contract\":1", "\"contract\":2"),
            Some("written for core contract 2, MMK has 1"),
        ),
        (
            m("x", &format!(r#""backend":"b",{ui}"#)),
            Some("a backend without the ABI it was built for"),
        ),
        (
            m("x", &format!(r#""abi":1,{ui}"#)),
            Some("an ABI without a backend"),
        ),
        (
            m("x", &format!(r#""backend":"b","abi":2,{ui}"#)),
            Some("backend built for ABI 2, MMK has 1"),
        ),
        (
            m("x", &format!(r#""backend":"b","abi":null,{ui}"#)),
            Some("a backend without the ABI it was built for"),
        ),
        (m("x", ""), Some("neither a backend nor a ui")),
        (
            m("x", r#""ui":{"entry":"/abs","pages":[]},"#),
            Some(r#"ui.entry "/abs""#),
        ),
        (
            m("x", r#""ui":{"entry":"","pages":[]},"#),
            Some(r#"ui.entry """#),
        ),
        (m("x", r#""ui":{"entry":"a/./b","pages":[]},"#), Some("")),
        (m("x", r#""ui":{"entry":"a\\..\\b","pages":[]},"#), None),
        (
            format!(
                r#"{{"id":"x","name":"n","version":"1","contract":1,{ui}"locales":{{"en":{{"n":"a"}},"ja":{{"n":"a","t":"b"}}}}}}"#
            ),
            Some(r#"locales: "t" is in ja and not in en"#),
        ),
        (
            format!(
                r#"{{"id":"x","name":"n","version":"1","contract":1,{ui}"locales":{{"en":{{"n":"a","t":"b"}},"ja":{{"n":"a"}}}}}}"#
            ),
            Some(r#"locales: "t" is in en and not in ja"#),
        ),
        (
            format!(r#"{{"id":"x","name":"n","version":"1","contract":1,{ui}"locales":{{}}}}"#),
            Some("locales: none (what it shows is a key of its texts)"),
        ),
        (
            m("x", ui).replace(r#""name":"n""#, r#""name":"""#),
            Some(""),
        ),
        (
            m("x", ui).replace(r#""name":"n""#, r#""name":"n","description":"q""#),
            Some(r#""q": not a key of its locales"#),
        ),
        (
            m("x", ui).replace(r#""title":"t""#, r#""title":"zz""#),
            Some(r#""zz": not a key of its locales"#),
        ),
        (
            m("x", ui).replace(r#""title":"t""#, r#""title":"""#),
            Some(""),
        ),
    ];
    for (text, expected) in cases {
        let (old, new) = (Old::parse(text.as_bytes()), New::parse(text.as_bytes()));
        assert_eq!(format!("{old:?}"), format!("{new:?}"), "{text}");
        match expected {
            // `Some("")`: valid (the text is not an error); `None`: no claim about the text.
            Some("") => assert!(old.is_ok(), "{text}: {old:?}"),
            Some(e) => assert_eq!(err_of(old), e, "{text}"),
            None => {}
        }
    }
}

// ---- directories, zips, unpacking ----

proptest! {
    #![proptest_config(cfg())]

    /// Everything `Host::load` reads: folders and zips of every shape, the folders around them, the options.
    #[test]
    fn load_generated(sc in scenario()) {
        diff(&sc, &[])?;
    }
}

fn zspec(entries: &[(&str, &[u8])]) -> Vec<ZSpec> {
    entries
        .iter()
        .map(|(n, b)| ZSpec {
            name: n.to_string(),
            data: Data::Bytes(b.to_vec()),
            bad_crc: false,
        })
        .collect()
}

fn plain(entries: Vec<(&str, Entry)>) -> Scenario {
    Scenario {
        entries: entries
            .into_iter()
            .map(|(n, e)| (n.to_string(), e))
            .collect(),
        ext_root: ExtRoot::Dir,
        via: false,
        unpack: UnpackAt::Sibling,
        data: DataAt::Missing,
        langs: langs(),
        off: vec![],
        app: "1.0".into(),
        order: (vec![], vec![]),
        scripts: vec![],
    }
}

fn folder(manifest: &str) -> Entry {
    Entry::Folder {
        files: vec![
            (
                "manifest.json".into(),
                Data::Bytes(manifest.as_bytes().to_vec()),
            ),
            (
                "ui/index.js".into(),
                Data::Bytes(b"export default {}".to_vec()),
            ),
        ],
        dirs: vec![],
    }
}

fn ids(log: &[String]) -> Vec<String> {
    let list = log.iter().find(|l| l.starts_with("list ")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&list[5..]).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .map(|i| {
            format!(
                "{}:{}",
                i["id"].as_str().unwrap(),
                i["error"].as_str().unwrap_or("-")
            )
        })
        .collect()
}

#[test]
fn load_directory_vector() {
    // V8: sorting, the `.zip` case, a folder named `x.zip`, broken manifests, ids taken.
    let mf = |id: &str| manifest_of(id, None);
    let mut sc = plain(vec![
        (
            "a.zip",
            Entry::Zip(zspec(&[
                ("manifest.json", mf("zid").as_bytes()),
                ("a.txt", b"a"),
            ])),
        ),
        (
            "b.zip",
            Entry::Zip(zspec(&[
                ("manifest.json", mf("zid").as_bytes()),
                ("b.txt", b"b"),
            ])),
        ),
        ("Zdir", folder(&mf("zid"))),
        (
            "U.ZIP",
            Entry::Zip(zspec(&[("manifest.json", mf("upper").as_bytes())])),
        ),
        (
            "nomanifest.zip",
            Entry::Zip(zspec(&[("sub/manifest.json", mf("q").as_bytes())])),
        ),
        ("empty.zip", Entry::File(vec![])),
        (
            "dir.zip",
            Entry::Folder {
                files: vec![],
                dirs: vec![],
            },
        ),
        ("badmf", folder("{")),
        (
            "nomf",
            Entry::Folder {
                files: vec![],
                dirs: vec![],
            },
        ),
        ("notes.txt", Entry::File(b"hi".to_vec())),
    ]);
    diff(&sc, &[]).unwrap();
    let got = ids(&old_log(&sc, &[]));
    assert_eq!(
        got,
        [
            "upper:-",
            "zid:-",
            "a.zip:another extension already has id zid",
            "b.zip:another extension already has id zid",
            "badmf:manifest.json: EOF while parsing an object at line 1 column 1",
            // A folder named `x.zip` fails with the OS's text, whatever it is.
            got[5].as_str(),
            "empty.zip:not a zip: invalid Zip archive: Could not find EOCD",
            "nomanifest.zip:no manifest.json at the top of the zip",
        ]
    );
    // V11: unpack inside the extensions folder, and the folder missing.
    for (at, via) in [
        (UnpackAt::InsideSub, false),
        (UnpackAt::SameAsExt, false),
        (UnpackAt::Dotdot, false),
        (UnpackAt::InsideExisting, false),
        // The extensions folder under a name that is not its real path, the unpack folder not made yet: only the names
        // tell that one is inside the other.
        (UnpackAt::ViaExisting, false),
        (UnpackAt::InsideSub, true),
        (UnpackAt::SameAsExt, true),
        (UnpackAt::Dotdot, true),
    ] {
        sc.unpack = at;
        sc.via = via;
        diff(&sc, &[]).unwrap();
        let got = ids(&old_log(&sc, &[]));
        assert!(
            got.iter()
                .any(|i| i.starts_with("a.zip:not unpacked: the unpack folder ")),
            "{at:?} {via}: {got:?}"
        );
    }
    sc.via = false;
    sc.ext_root = ExtRoot::Missing;
    diff(&sc, &[]).unwrap();
    assert!(ids(&old_log(&sc, &[])).is_empty());
}

#[test]
fn load_unpack_vectors() {
    let mf = |id: &str| manifest_of(id, None);
    // V9: a refused entry leaves what came before it; V10: another, and one that stays inside.
    for entries in [
        vec![
            ("manifest.json", mf("slipid").into_bytes()),
            ("ok.txt", b"ok".to_vec()),
            ("../../evil.txt", b"x".to_vec()),
            ("later.txt", b"l".to_vec()),
        ],
        vec![
            ("manifest.json", mf("abs").into_bytes()),
            ("/etc/x", b"x".to_vec()),
        ],
        vec![
            ("manifest.json", mf("abs").into_bytes()),
            ("a/../b.txt", b"b".to_vec()),
            ("d/", vec![]),
        ],
        vec![
            ("manifest.json", mf("dup").into_bytes()),
            ("x.txt", b"first".to_vec()),
            ("x.txt", b"second".to_vec()),
        ],
        vec![
            ("manifest.json", mf("bs").into_bytes()),
            ("a\\b.txt", b"x".to_vec()),
            ("c\\", vec![]),
            ("..\\up.txt", b"x".to_vec()),
        ],
        vec![
            ("manifest.json", mf("odd").into_bytes()),
            ("C:evil", b"x".to_vec()),
            ("nul\0x", b"x".to_vec()),
            ("manifest.json/", vec![]),
        ],
    ] {
        let spec: Vec<ZSpec> = entries
            .iter()
            .map(|(n, b)| ZSpec {
                name: n.to_string(),
                data: Data::Bytes(b.clone()),
                bad_crc: false,
            })
            .collect();
        let mut sc = plain(vec![("s.zip", Entry::Zip(spec))]);
        sc.unpack = UnpackAt::SiblingExisting;
        diff(&sc, &[]).unwrap();
    }
    // The refusal text and the partial folder.
    let sc = plain(vec![(
        "s.zip",
        Entry::Zip(zspec(&[
            ("manifest.json", mf("slipid").as_bytes()),
            ("ok.txt", b"ok"),
            ("../../evil.txt", b"x"),
            ("later.txt", b"l"),
        ])),
    )]);
    let log = old_log(&sc, &[]);
    assert_eq!(
        ids(&log),
        ["s.zip:../../evil.txt points outside the zip's folder"]
    );
    assert!(
        log.iter()
            .any(|l| l.starts_with("F unpack") && l.contains("ok.txt"))
    );
    assert!(
        !log.iter()
            .any(|l| l.starts_with("F ") && (l.contains("later.txt") || l.contains("evil.txt")))
    );
    // A zip whose entry has a wrong checksum.
    let mut bad = zspec(&[("manifest.json", mf("crc").as_bytes()), ("x.txt", b"abc")]);
    bad[1].bad_crc = true;
    diff(&plain(vec![("c.zip", Entry::Zip(bad))]), &[]).unwrap();
    let mut bad = zspec(&[("manifest.json", mf("crc").as_bytes())]);
    bad[0].bad_crc = true;
    diff(&plain(vec![("c.zip", Entry::Zip(bad))]), &[]).unwrap();
    // The same extension from a zip and a folder, a zip unpacked over an earlier unpack, disabled, short of a language.
    let mut sc = plain(vec![
        (
            "a.zip",
            Entry::Zip(zspec(&[
                ("manifest.json", mf("zid").as_bytes()),
                ("a.txt", b"a"),
            ])),
        ),
        ("zid", folder(&mf("zid"))),
        (
            "z2.zip",
            Entry::Zip(zspec(&[
                ("manifest.json", mf("off1").as_bytes()),
                ("o.txt", b"o"),
            ])),
        ),
        (
            "z3.zip",
            Entry::Zip(zspec(&[(
                "manifest.json",
                mf("lang")
                    .replace(r#""ja":{"n":"n in ja","t":"t in ja"},"#, "")
                    .as_bytes(),
            )])),
        ),
    ]);
    sc.off = vec!["off1".into()];
    sc.unpack = UnpackAt::SiblingExisting;
    diff(&sc, &[]).unwrap();
    let got = ids(&old_log(&sc, &[]));
    assert!(got.contains(&"lang:locales: no ja".to_string()), "{got:?}");
}

#[test]
fn languages_and_off() {
    // V12.
    let mf = |id: &str| manifest_of(id, None);
    let mut sc = plain(vec![
        (
            "lang",
            folder(&mf("lang").replace(r#""ja":{"n":"n in ja","t":"t in ja"},"#, "")),
        ),
        ("off1", folder(&mf("off1"))),
    ]);
    sc.off = vec!["off1".into()];
    diff(&sc, &[]).unwrap();
    let log = old_log(&sc, &[]);
    assert_eq!(ids(&log), ["lang:locales: no ja", "off1:-"]);
    assert!(
        log.iter()
            .any(|l| l.contains(r#""id":"off1""#) && l.contains(r#""enabled":false"#))
    );
    sc.off = vec!["lang".into(), "off1".into()];
    diff(&sc, &[]).unwrap();
    for langs in [
        vec![],
        vec!["ko".to_string()],
        vec!["en".to_string(), "ko".to_string(), "xx".to_string()],
    ] {
        sc.langs = langs;
        diff(&sc, &[]).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn symlinks() {
    // L4, F6, F8: links are followed by `is_file`, `read`, `is_dir`.
    let tmp = tempfile::tempdir().unwrap();
    let mf = manifest_of("lnk", None);
    let mut logs = vec![];
    for (name, root) in [
        ("old", tmp.path().join("v0")),
        ("new", tmp.path().join("v1")),
    ] {
        let ext = root.join("ext");
        std::fs::create_dir_all(root.join("real/ui")).unwrap();
        std::fs::write(root.join("real/manifest.json"), &mf).unwrap();
        std::fs::write(root.join("real/ui/index.js"), "js").unwrap();
        std::fs::write(root.join("outside.txt"), "secret").unwrap();
        std::fs::create_dir_all(&ext).unwrap();
        std::os::unix::fs::symlink(root.join("real"), ext.join("link")).unwrap();
        std::os::unix::fs::symlink("nowhere", ext.join("dangling")).unwrap();
        std::os::unix::fs::symlink(root.join("outside.txt"), root.join("real/ui/out.txt")).unwrap();
        std::os::unix::fs::symlink(root.join("real/ui"), root.join("real/uilink")).unwrap();
        std::os::unix::fs::symlink("nowhere", root.join("real/ui/broken")).unwrap();
        let unpack = root.join("unpack");
        let data = root.join("data");
        let d = Dirs {
            extensions: &ext,
            unpack: &unpack,
            data: &data,
        };
        let lines = if name == "old" {
            let h = Old::load(&d, "1", &langs(), &[], &(vec![], vec![]));
            let mut v = state::<Old>(&h);
            v.push(format!(
                "{:?}",
                Old::ui_file(&root.join("real"), "uilink/index.js")
            ));
            v.push(format!(
                "{:?}",
                Old::ui_file(&root.join("real"), "ui/out.txt")
            ));
            v.push(format!(
                "{:?}",
                Old::ui_file(&root.join("real"), "ui/broken")
            ));
            v.push(format!(
                "{:?}",
                Old::pack(&root.join("real"), &root.join("o.zip"))
            ));
            v
        } else {
            let h = New::load(&d, "1", &langs(), &[], &(vec![], vec![]));
            let mut v = state::<New>(&h);
            v.push(format!(
                "{:?}",
                New::ui_file(&root.join("real"), "uilink/index.js")
            ));
            v.push(format!(
                "{:?}",
                New::ui_file(&root.join("real"), "ui/out.txt")
            ));
            v.push(format!(
                "{:?}",
                New::ui_file(&root.join("real"), "ui/broken")
            ));
            v.push(format!(
                "{:?}",
                New::pack(&root.join("real"), &root.join("o.zip"))
            ));
            v
        };
        let mut zip_names: Vec<String> = vec![];
        if let Ok(f) = std::fs::File::open(root.join("o.zip")) {
            let mut z = zip::ZipArchive::new(f).unwrap();
            zip_names = (0..z.len())
                .map(|i| z.by_index(i).unwrap().name().to_string())
                .collect();
        }
        let mut lines: Vec<String> = lines.into_iter().map(|l| norm(&l, &root)).collect();
        lines.push(format!("{zip_names:?}"));
        logs.push(lines);
    }
    let new = logs.pop().unwrap();
    same("symlinks", logs.pop().unwrap(), new).unwrap();
}

// ---- zip_manifest and pack ----

fn zip_both(bytes: &[u8]) -> Result<(), TestCaseError> {
    same(
        "zip_manifest",
        vec![format!("{:?}", Old::zip_manifest(bytes))],
        vec![format!("{:?}", New::zip_manifest(bytes))],
    )?;
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("z.zip");
    std::fs::write(&p, bytes).unwrap();
    same(
        "zip_manifest of a file",
        vec![format!("{:?}", Old::zip_manifest_file(&p))],
        vec![format!("{:?}", New::zip_manifest_file(&p))],
    )?;
    let missing = tmp.path().join("missing.zip");
    same(
        "zip_manifest of a missing file",
        vec![norm(
            &format!("{:?}", Old::zip_manifest_file(&missing)),
            tmp.path(),
        )],
        vec![norm(
            &format!("{:?}", New::zip_manifest_file(&missing)),
            tmp.path(),
        )],
    )
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn zip_manifest_generated(entries in zip_entries(manifest_text())) {
        zip_both(&zip_bytes(&entries))?;
    }

    #[test]
    fn zip_manifest_damaged(entries in zip_entries(manifest_text()), cut in 0..400usize, flip in any::<(usize, u8)>(), how in 0..3u8) {
        let mut b = zip_bytes(&entries);
        match how {
            0 => b.truncate(cut.min(b.len())),
            1 => {
                let i = flip.0 % b.len();
                b[i] ^= flip.1 | 1;
            }
            _ => b.splice(0..0, flip.1.to_le_bytes()).for_each(drop),
        }
        zip_both(&b)?;
    }

    #[test]
    fn zip_manifest_bytes(bytes in prop::collection::vec(any::<u8>(), 0..60)) {
        zip_both(&bytes)?;
    }
}

#[test]
fn zip_manifest_vectors() {
    let mf = manifest_of("zm", None);
    // Entries as the `zip` crate's own writer makes them (compressed), the way a release carries them.
    let made = mmk_testkit::ext::zip_bytes("ok-2");
    zip_both(&made).unwrap();
    assert_eq!(
        Old::zip_manifest(&made).map(|m| m.contains("ok-2")),
        Ok(true)
    );
    zip_both(&[]).unwrap();
    assert_eq!(
        err_of(Old::zip_manifest(&[])),
        "not a zip: invalid Zip archive: Could not find EOCD"
    );
    zip_both(&raw_zip(&[ZEntry::file(
        "sub/manifest.json",
        mf.as_bytes(),
    )]))
    .unwrap();
    assert_eq!(
        err_of(Old::zip_manifest(&raw_zip(&[ZEntry::file(
            "sub/manifest.json",
            mf.as_bytes()
        )]))),
        "no manifest.json at the top of the zip"
    );
    zip_both(&raw_zip(&[ZEntry::file("manifest.json", b"{")])).unwrap();
    // The same name twice.
    zip_both(&raw_zip(&[
        ZEntry::file("manifest.json", b"{"),
        ZEntry::file("manifest.json", mf.as_bytes()),
    ]))
    .unwrap();
}

/// A folder to pack: files by path, empty folders, and its manifest.
#[derive(Clone, Debug)]
struct PackCase {
    manifest: Option<String>,
    files: Vec<(String, Vec<u8>)>,
    dirs: Vec<String>,
    to: u8,
}

fn pack_case() -> impl Strategy<Value = PackCase> {
    let names = [
        "B", "a b", "ui.txt", "ui/i.js", "ui/z/a", "ui/z/b/c", "A.txt", "é.txt", "d/e.txt", "ui-x",
    ];
    (
        prop_oneof![
            6 => pick(&IDS).prop_map(|i| Some(manifest_of(i, None))),
            2 => manifest_text().prop_map(Some),
            1 => Just(None),
        ],
        prop::collection::vec(
            (pick(&names), prop::collection::vec(any::<u8>(), 0..6)),
            0..8,
        ),
        prop::collection::vec(pick(&["empty", "ui/e", "x/y/z", "ui"]), 0..3),
        0..5u8,
    )
        .prop_map(|(manifest, files, dirs, to)| PackCase {
            manifest,
            files: files.into_iter().map(|(n, b)| (n.to_string(), b)).collect(),
            dirs: dirs.into_iter().map(String::from).collect(),
            to,
        })
}

/// Packs the case in `root`; the zip's entries (names, in order, and contents) or the error.
fn pack_in<A: Api>(root: &Path, c: &PackCase) -> Vec<String> {
    let dir = root.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    // A file under a name that is also a folder's: the later wins; only what can exist is written.
    for (p, b) in &c.files {
        let at = dir.join(p);
        if std::fs::create_dir_all(at.parent().unwrap()).is_ok() {
            let _ = std::fs::write(at, b);
        }
    }
    for d in &c.dirs {
        let _ = std::fs::create_dir_all(dir.join(d));
    }
    if let Some(m) = &c.manifest {
        std::fs::write(dir.join("manifest.json"), m).unwrap();
    }
    let to = match c.to {
        0 | 1 => root.join("out.zip"),
        2 => root.join("missing-folder/out.zip"),
        3 => dir.join("inside.zip"),
        _ => root.join("src"),
    };
    let mut log = vec![format!("{:?}", A::pack(&dir, &to))];
    log.extend(snapshot(root));
    if let Ok(f) = std::fs::File::open(&to) {
        if let Ok(mut z) = zip::ZipArchive::new(f) {
            for i in 0..z.len() {
                let mut e = z.by_index(i).unwrap();
                let mut b = vec![];
                std::io::Read::read_to_end(&mut e, &mut b).unwrap();
                log.push(format!("entry {:?} {}", e.name(), hex(&b)));
            }
        }
    }
    // What the extension folder of a zip made by `pack` is.
    log.push(format!("{:?}", A::zip_manifest_file(&to)));
    log.into_iter().map(|l| norm(&l, root)).collect()
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn pack_generated(c in pack_case()) {
        let tmp = tempfile::tempdir().unwrap();
        let (r0, r1) = (tmp.path().join("v0"), tmp.path().join("v1"));
        std::fs::create_dir(&r0).unwrap();
        std::fs::create_dir(&r1).unwrap();
        same("pack", pack_in::<Old>(&r0, &c), pack_in::<New>(&r1, &c))?;
    }
}

#[test]
fn pack_vector() {
    // V24.
    let c = PackCase {
        manifest: Some(manifest_of("pk", None)),
        files: ["B", "a b", "ui.txt", "ui/i.js", "ui/z/a"]
            .iter()
            .map(|f| (f.to_string(), f.as_bytes().to_vec()))
            .collect(),
        dirs: vec!["empty".into()],
        to: 0,
    };
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path().join("v0");
    std::fs::create_dir(&r).unwrap();
    let log = pack_in::<Old>(&r, &c);
    let names: Vec<&str> = log
        .iter()
        .filter_map(|l| l.strip_prefix("entry \""))
        .map(|l| l.split('"').next().unwrap())
        .collect();
    assert_eq!(
        names,
        ["B", "a b", "manifest.json", "ui/i.js", "ui/z/a", "ui.txt"]
    );
    // A missing folder, and a missing place for the zip.
    let mut c = c;
    c.manifest = None;
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path().join("v0");
    std::fs::create_dir(&r).unwrap();
    let log = pack_in::<Old>(&r, &c);
    assert!(log[0].starts_with(r#"Err("manifest.json: "#), "{}", log[0]);
    assert!(!log.iter().any(|l| l.contains("out.zip")));
}

// ---- page files ----

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn ui_file_generated(
        files in prop::collection::vec(pick(&[
            "ui/i.js", "ui/z/a.css", "x.JSON", "json", "js", "noext", "a.b.html", "a.mjs", "p.PNG", "q.jpeg", "r.jpg",
            "s.svg", "t.webp", "u.woff2", "v.txt", "w.", ".js", "é.js", "sp ace.css", "ui/.hid", "Z.Html",
        ]), 0..12),
        queries in prop::collection::vec(prop_oneof![
            8 => pick(&[
                "ui/i.js", "ui//i.js", "./ui/i.js", "a/../ui/i.js", "ui", "ui/", "", "x.JSON", "json", "noext", "a.b.html",
                "ui/z/../i.js", "ui/./i.js", "/ui/i.js", "ui\\i.js", "..\\x", "C:x", "a.js/", "ui/z/a.css", "js", "w.", ".js",
                "..", ".", "ui/..", "p.PNG", "q.jpeg", "é.js", "sp ace.css", "s.svg", "ui/z",
            ]).prop_map(String::from),
            4 => "[a-zA-Z0-9./\\\\_-]{0,12}",
        ], 1..12),
    ) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("e");
        for f in &files {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, f.as_bytes()).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        for q in &queries {
            prop_assert_eq!(Old::ui_file(&dir, q), New::ui_file(&dir, q), "{:?}", q);
            // A name as a file's whole path or as the part after a dot, the way `mime` reads it.
        }
        for f in &files {
            prop_assert_eq!(Old::ui_file(&dir, f), New::ui_file(&dir, f), "{:?}", f);
        }
    }
}

#[test]
fn ui_file_vector() {
    // V23.
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path().join("e");
    std::fs::create_dir_all(d.join("ui/z")).unwrap();
    std::fs::write(d.join("ui/i.js"), "js").unwrap();
    std::fs::write(d.join("json"), "{}").unwrap();
    std::fs::write(d.join("x.JSON"), "{}").unwrap();
    assert_eq!(
        Old::ui_file(&d, "ui/i.js"),
        Some((b"js".to_vec(), "text/javascript"))
    );
    assert_eq!(
        New::ui_file(&d, "ui/i.js"),
        Some((b"js".to_vec(), "text/javascript"))
    );
    assert_eq!(Old::ui_file(&d, "json").unwrap().1, "application/json");
    assert_eq!(New::ui_file(&d, "x.JSON").unwrap().1, "application/json");
    for bad in ["./ui/i.js", "a/../ui/i.js", "ui", "ui/", ""] {
        assert!(
            Old::ui_file(&d, bad).is_none() && New::ui_file(&d, bad).is_none(),
            "{bad:?}"
        );
    }
}

// ---- the backend ----

fn with_scripts(mut sc: Scenario, scripts: &[(&str, String)]) -> Scenario {
    sc.scripts = scripts
        .iter()
        .map(|(i, s)| (i.to_string(), s.clone()))
        .collect();
    sc
}

fn error_of(log: &[String], id: &str) -> Option<String> {
    ids(log)
        .into_iter()
        .find_map(|i| i.strip_prefix(&format!("{id}:")).map(String::from))
}

#[test]
fn backend_cannot_load() {
    // V13, V14 and B1-B3: no file, a name with a folder, other ABI versions, a missing symbol (the first of them, in the
    // order the host looks).
    let lib = || Some(vec![]);
    let variants: [(&str, &[&str]); 12] = [
        ("abi2", &["abi2"]),
        ("abi0", &["abi0"]),
        ("noabi", &["no-abi"]),
        ("nonew", &["no-new"]),
        ("nofeed", &["no-feed"]),
        ("nocall", &["no-call"]),
        ("nofree", &["no-free"]),
        ("nodrop", &["no-drop"]),
        ("feedcall", &["no-feed", "no-call"]),
        ("abi2new", &["abi2", "no-new"]),
        ("callfree", &["no-call", "no-free", "no-drop"]),
        (
            "all",
            &[
                "no-abi", "no-new", "no-feed", "no-call", "no-free", "no-drop",
            ],
        ),
    ];
    let mut entries = vec![
        ("nothere", backend_folder("nothere", "nothere", None, 1)),
        ("slash", backend_folder("slash", "a/b", lib(), 1)),
        ("dotdot", backend_folder("dotdot", "..", lib(), 1)),
        ("empty", backend_folder("empty", "", lib(), 1)),
        ("abs", backend_folder("abs", "/x", lib(), 1)),
        ("trail", backend_folder("trail", "b/", lib(), 1)),
        ("dot", backend_folder("dot", "b/.", lib(), 1)),
        ("ok", backend_folder("ok", "bk", lib(), 1)),
        ("space", backend_folder("space", "sp ace", lib(), 1)),
        ("wrongabi", backend_folder("wrongabi", "bk", lib(), 2)),
    ];
    for (id, f) in variants {
        entries.push((id, backend_folder(id, "bk", Some(f.to_vec()), 1)));
    }
    let sc = plain(entries);
    diff(&sc, &[]).unwrap();
    let log = old_log(&sc, &[]);
    let e = |id: &str| error_of(&log, id).unwrap_or_else(|| panic!("{id}"));
    assert!(e("nothere").starts_with("loading <R>"), "{}", e("nothere"));
    assert_eq!(e("slash"), r#"backend "a/b": a file name only"#);
    assert_eq!(e("dotdot"), r#"backend "..": a file name only"#);
    assert_eq!(e("empty"), r#"backend "": a file name only"#);
    assert_eq!(e("abs"), r#"backend "/x": a file name only"#);
    assert_eq!(e("ok"), "-");
    assert_eq!(e("wrongabi"), "backend built for ABI 2, MMK has 1");
    assert_eq!(e("abi2"), "backend has ABI 2, MMK has 1");
    assert_eq!(e("abi0"), "backend has ABI 0, MMK has 1");
    assert_eq!(e("noabi"), "no mmk_ext_abi");
    assert_eq!(e("nonew"), "no mmk_ext_new");
    assert_eq!(e("nofeed"), "no mmk_ext_feed");
    assert_eq!(e("nocall"), "no mmk_ext_call");
    assert_eq!(e("nofree"), "no mmk_ext_free");
    assert_eq!(e("nodrop"), "no mmk_ext_drop");
    assert_eq!(e("feedcall"), "no mmk_ext_feed");
    assert_eq!(e("abi2new"), "backend has ABI 2, MMK has 1");
    assert_eq!(e("callfree"), "no mmk_ext_call");
    assert_eq!(e("all"), "no mmk_ext_abi");
    // The data folder was made for each, and `new` ran only for the ones that got that far.
    assert!(
        log.iter()
            .any(|l| l.starts_with("D data") && l.ends_with("nothere"))
    );
    assert!(
        log.iter()
            .any(|l| l.starts_with("D data") && l.ends_with("abi2"))
    );
}

#[test]
fn backend_start_vector() {
    // V15 and B4-B6: `new` null with a text, null and empty, a registration that is not one, two hooks of one id;
    // `drop` runs for the ones that started.
    let ids = [
        "nullnew",
        "nullempty",
        "badreg",
        "dup",
        "nokey",
        "okay",
        "emptyreg",
        "multi",
        "bothbad",
        "descbad",
        "badthenempty",
    ];
    let hook = |id: &str, name: &str| HookSpec {
        id: id.into(),
        kind: 0,
        events: vec![],
        ops: vec![],
        name: name.into(),
        description: String::new(),
    };
    let scripts = [
        ("nullnew", start_script("null", "boom", &[])),
        ("nullempty", start_script("nullempty", "", &[])),
        ("badreg", start_script("badreg", "", &[])),
        (
            "dup",
            start_script("ok", "", &registration(&[hook("a", "n"), hook("a", "n")])),
        ),
        (
            "nokey",
            start_script("ok", "", &registration(&[hook("a", "zz")])),
        ),
        (
            "okay",
            start_script("ok", "", &registration(&[hook("a", "n")])),
        ),
        ("emptyreg", "new=ok\nreg=\n".to_string()),
        ("multi", start_script("null", "two\nlines é", &[])),
        // The first of a hook's name and description that is not a key; a later hook's text is looked at after.
        (
            "bothbad",
            start_script(
                "ok",
                "",
                &registration(&[HookSpec {
                    description: "yy".into(),
                    ..hook("a", "zz")
                }]),
            ),
        ),
        (
            "descbad",
            start_script(
                "ok",
                "",
                &registration(&[
                    hook("a", "n"),
                    HookSpec {
                        description: "yy".into(),
                        ..hook("b", "t")
                    },
                    hook("c", "zz"),
                ]),
            ),
        ),
        (
            "badthenempty",
            start_script("ok", "", &registration(&[hook("a", "zz"), hook("a", "")])),
        ),
    ];
    let sc = with_scripts(
        plain(
            ids.iter()
                .map(|i| (*i, backend_folder(i, "bk", Some(vec![]), 1)))
                .collect(),
        ),
        &scripts
            .iter()
            .map(|(i, s)| (*i, s.clone()))
            .collect::<Vec<_>>(),
    );
    diff(&sc, &[]).unwrap();
    let log = old_log(&sc, &[]);
    let e = |id: &str| error_of(&log, id).unwrap_or_default();
    assert_eq!(e("nullnew"), "boom");
    assert_eq!(e("nullempty"), "the backend did not start");
    assert_eq!(
        e("badreg"),
        "bad Registration: failed to decode Protobuf message: invalid varint"
    );
    assert_eq!(e("dup"), r#"hook "a": an id of its own needed"#);
    assert_eq!(e("nokey"), r#""zz": not a key of its locales"#);
    assert_eq!(e("okay"), "-");
    assert_eq!(e("bothbad"), r#""zz": not a key of its locales"#);
    assert_eq!(e("descbad"), r#""yy": not a key of its locales"#);
    assert_eq!(e("badthenempty"), r#"hook "a": an id of its own needed"#);
    // `drop` ran for the ones that returned a handle, and not for the two that returned null.
    let drops: Vec<&String> = log.iter().filter(|l| l.starts_with("drop ")).collect();
    assert!(drops.iter().any(|l| l.as_str() == "drop badreg"));
    assert!(!drops.iter().any(|l| l.as_str() == "drop nullnew"));
}

proptest! {
    #![proptest_config(cfg())]

    /// Every check of a registration (R1-R5), in the order of its hooks, and the texts the hooks show.
    #[test]
    fn registrations_generated(regs in prop::collection::vec(registration_bytes(false), 1..4)) {
        let ids = ["e1", "e2", "e3"];
        let entries = regs.iter().enumerate().map(|(i, _)| (ids[i], backend_folder(ids[i], "bk", Some(vec![]), 1))).collect();
        let scripts: Vec<(&str, String)> = regs
            .iter()
            .enumerate()
            .map(|(i, (bytes, _))| (ids[i], start_script("ok", "", bytes)))
            .collect();
        let sc = with_scripts(plain(entries), &scripts);
        diff(&sc, &[])?;
    }

    /// The same with registrations that mostly pass, so that the hooks are registered and ordered.
    #[test]
    fn registrations_valid(regs in prop::collection::vec(registration_bytes(true), 1..4), order in order()) {
        let ids = ["e1", "e2", "e3"];
        let entries = regs.iter().enumerate().map(|(i, _)| (ids[i], backend_folder(ids[i], "bk", Some(vec![]), 1))).collect();
        let scripts: Vec<(&str, String)> = regs
            .iter()
            .enumerate()
            .map(|(i, (bytes, _))| (ids[i], start_script("ok", "", bytes)))
            .collect();
        let mut sc = with_scripts(plain(entries), &scripts);
        sc.order = order;
        diff(&sc, &[])?;
    }
}

/// An extension with a backend, a script and a registration; the strategy of the runtime tests.
/// (hooks, script, form: 0 a folder, 1 a zip, 2 a zip and, before it in the list, a broken folder of the same name as its id)
fn backend_ext() -> impl Strategy<Value = (Vec<HookSpec>, String, u8)> {
    (
        registration_bytes(true),
        prop::collection::vec(prop::collection::vec(feed_action(true), 0..3), 5),
        prop::collection::vec(
            ("echo|fail|panic|garbage|code7|silent|other", call_action()),
            0..3,
        ),
        prop_oneof![8 => Just(0u8), 1 => Just(1u8), 1 => Just(2u8)],
    )
        .prop_map(|((reg, hooks), actions, calls, form)| {
            let calls: Vec<(&str, String)> = calls
                .iter()
                .map(|(m, a)| {
                    (
                        [
                            "echo", "fail", "panic", "garbage", "code7", "silent", "other",
                        ]
                        .iter()
                        .find(|x| **x == m)
                        .copied()
                        .unwrap_or("echo"),
                        a.clone(),
                    )
                })
                .collect();
            (hooks.clone(), script(&reg, &hooks, &actions, &calls), form)
        })
}

fn runtime_case() -> impl Strategy<Value = (Scenario, Vec<Op>)> {
    (
        prop::collection::vec(backend_ext(), 1..4),
        order(),
        prop::collection::vec(pick(&["e1", "e2", "nope"]), 0..2),
        prop::collection::vec(op(), 1..16),
    )
        .prop_map(|(exts, order, off, ops)| {
            let ids = ["e1", "e2", "e3"];
            let mut entries = vec![];
            let mut scripts = vec![];
            for (i, (_, script, form)) in exts.iter().enumerate() {
                let id = ids[i];
                if *form == 2 {
                    entries.push((
                        id.to_string(),
                        Entry::Folder {
                            files: vec![("manifest.json".into(), Data::Bytes(b"{".to_vec()))],
                            dirs: vec![],
                        },
                    ));
                }
                if *form > 0 {
                    let m = manifest_of(id, Some("bk"));
                    entries.push((
                        format!("{id}.zip"),
                        Entry::Zip(vec![
                            ZSpec {
                                name: "manifest.json".into(),
                                data: Data::Bytes(m.into_bytes()),
                                bad_crc: false,
                            },
                            ZSpec {
                                name: "bk".into(),
                                data: Data::Lib(vec![]),
                                bad_crc: false,
                            },
                        ]),
                    ));
                } else {
                    entries.push((id.to_string(), backend_folder(id, "bk", Some(vec![]), 1)));
                }
                scripts.push((id.to_string(), script.clone()));
            }
            let mut sc = plain(vec![]);
            sc.entries = entries;
            sc.scripts = scripts;
            sc.order = order;
            sc.off = off.into_iter().map(String::from).collect();
            (sc, ops)
        })
}

proptest! {
    #![proptest_config(cfg())]

    /// The state machine: a few backends with scripted answers, and a random sequence of what the app does with the host.
    /// After each step the values returned, `list()`, the order and the opcode sets; at the end the backends' trace
    /// (every call with its bytes, the frees, the drops in order).
    #[test]
    fn runtime_sequences((sc, ops) in runtime_case()) {
        diff(&sc, &ops)?;
    }
}

#[test]
fn runtime_vectors() {
    // V16-V22 with the default hooks of the test backend: `l` listens to `hit`, `m` is middleware for `hit` and opcode 5,
    // `p` rewrites opcode 7.
    let mut sc = plain(vec![
        ("echo-a", backend_folder("echo-a", "bk", Some(vec![]), 1)),
        ("echo-h", backend_folder("echo-h", "bk", Some(vec![]), 1)),
        ("fl-f", backend_folder("fl-f", "bk", Some(vec![]), 1)),
        ("pn-g", backend_folder("pn-g", "bk", Some(vec![]), 1)),
        (
            "nullnew-b",
            backend_folder("nullnew-b", "bk", Some(vec![]), 1),
        ),
        ("gb-i", backend_folder("gb-i", "bk", Some(vec![]), 1)),
    ]);
    let hook = |id: &str, ev: &str| HookSpec {
        id: id.into(),
        kind: 0,
        events: vec![ev.into()],
        ops: vec![],
        name: "n".into(),
        description: String::new(),
    };
    sc.scripts = vec![
        (
            "fl-f".into(),
            format!(
                "reg={}\nfeed.fail=fail:66656564206661696c6564\n",
                hex(&registration(&[hook("fail", "hit")]))
            ),
        ),
        (
            "pn-g".into(),
            format!(
                "reg={}\nfeed.panic=panic:6f6f7073\n",
                hex(&registration(&[hook("panic", "hit")]))
            ),
        ),
        ("nullnew-b".into(), "new=nullempty\n".into()),
        // Bytes that are not an `Output`, then an answer that is one.
        (
            "gb-i".into(),
            format!(
                "reg={}\nfeed.garbage=garbage,echo\n",
                hex(&registration(&[hook("garbage", "hit")]))
            ),
        ),
    ];
    let hit = || Op::Event((5, 1));
    let ops = vec![
        // V20.
        Op::Call {
            id: "echo-a",
            method: "echo",
            json: r#"{"x":1}"#.into(),
        },
        Op::Call {
            id: "echo-a",
            method: "fail",
            json: String::new(),
        },
        Op::Call {
            id: "echo-a",
            method: "garbage",
            json: String::new(),
        },
        Op::Call {
            id: "echo-a",
            method: "code7",
            json: String::new(),
        },
        Op::Call {
            id: "echo-a",
            method: "silent",
            json: String::new(),
        },
        Op::Call {
            id: "zzz",
            method: "echo",
            json: String::new(),
        },
        Op::Call {
            id: "nullnew-b",
            method: "echo",
            json: String::new(),
        },
        // V16.
        Op::SetOrder((
            vec![],
            vec!["echo-h/m".into(), "nope/x".into(), "echo-h/m".into()],
        )),
        // V17, V18.
        Op::Process {
            raw: None,
            evs: vec![(1, 0), (5, 1), (2, 2), (5, 3)],
        },
        Op::Process {
            raw: Some((0.0, Default::default(), 5, Some(b"x".to_vec()))),
            evs: vec![(1, 0)],
        },
        Op::Process {
            raw: Some((0.0, Default::default(), 6, Some(b"x".to_vec()))),
            evs: vec![],
        },
        // V19.
        Op::Rewrite {
            t: 1.0,
            flow: Default::default(),
            opcode: 7,
            body: Some(b"ab".to_vec()),
        },
        Op::Rewrite {
            t: 1.0,
            flow: Default::default(),
            opcode: 7,
            body: None,
        },
        Op::Rewrite {
            t: 1.0,
            flow: Default::default(),
            opcode: 8,
            body: None,
        },
        Op::Rewrite {
            t: 1.0,
            flow: Default::default(),
            opcode: 8,
            body: Some(b"z".to_vec()),
        },
        // V21.
        hit(),
        Op::Flush,
        hit(),
        Op::Flush,
        Op::Call {
            id: "echo-a",
            method: "panic",
            json: String::new(),
        },
        Op::Call {
            id: "echo-a",
            method: "echo",
            json: String::new(),
        },
    ];
    diff(&sc, &ops).unwrap();
    let log = old_log(&sc, &ops);
    let text = log.join("\n");
    assert!(text.contains(r#"call Ok("{\"x\":1}")"#));
    assert!(text.contains(r#"call Err("nope")"#));
    assert!(text.contains(
        r#"call Err("bad CallReply: failed to decode Protobuf message: invalid varint")"#
    ));
    assert!(text.contains(r#"call Err("seven")"#));
    assert!(text.contains(r#"call Err("no extension zzz")"#));
    assert!(text.contains(r#"call Err("nullnew-b has no backend running")"#));
    assert!(text.contains(r#"call Err("oops")"#));
    assert!(text.contains(r#"call Err("echo-a has no backend running")"#));
    assert!(text.contains(r#""error":"panicked: oops""#));
    assert!(text.contains(r#""error":"feed failed""#));
    assert!(text.contains(r#""error":"bad Output: failed to decode Protobuf message: "#));
    // The drops, in the order of the list, the panicked one where it panicked.
    let drops: Vec<&str> = log
        .iter()
        .skip_while(|l| *l != "trace")
        .filter(|l| l.starts_with("drop "))
        .map(String::as_str)
        .collect();
    assert_eq!(
        drops,
        [
            "drop pn-g",
            "drop echo-a",
            "drop echo-h",
            "drop fl-f",
            "drop gb-i"
        ]
    );
}

// ---- serde ----

proptest! {
    #![proptest_config(cfg())]

    /// `Info` and `Order` as JSON: what the old writes, the new reads and writes back the same, and the other way.
    #[test]
    fn serde_of_infos_and_orders(sc in scenario(), order in order(), junk in "[\\[\\]{}\",:a-z0-9 -]{0,30}") {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path().join("v0");
        std::fs::create_dir(&r).unwrap();
        let p = materialise(&sc, &r);
        let d = Dirs { extensions: &p.extensions, unpack: &p.unpack, data: &p.data };
        let h = Old::load(&d, "1", &sc.langs, &sc.off, &sc.order);
        let json = Old::list(&h);
        prop_assert_eq!(Old::serde_info(&json), New::serde_info(&json));
        // Read and written back as it was.
        let back = Old::serde_info(&json);
        prop_assert_eq!(back.lines().next().unwrap(), json.as_str());
        let o = Old::order(&h);
        prop_assert_eq!(Old::serde_order(&o), New::serde_order(&o));
        let own = serde_json::json!({"preprocessor": order.0, "middleware": order.1}).to_string();
        prop_assert_eq!(Old::serde_order(&own), New::serde_order(&own));
        for text in [junk.clone(), format!("[{junk}]"), format!("{{\"preprocessor\":[{junk}]}}")] {
            prop_assert_eq!(Old::serde_order(&text), New::serde_order(&text));
            prop_assert_eq!(Old::serde_info(&text), New::serde_info(&text));
        }
    }
}

// ---- generated TypeScript ----

/// The declarations `src/types.ts` is made of (`ExtensionInfo`, `ExtensionUi`, `ExtensionPage`, `HookInfo`, `HookOrder`):
/// their docs and their text, as the old types make them.
#[cfg(feature = "ts")]
#[test]
fn typescript_declarations() {
    use ts_rs::{Config, TS};
    let cfg = Config::new().with_large_int("number");
    macro_rules! decl {
        ($m:ident) => {{
            let mut out = String::new();
            out += &format!("{:?}\n", <$m::Info as TS>::docs());
            out += &<$m::Info as TS>::decl(&cfg);
            out += &format!("{:?}\n", <$m::Ui as TS>::docs());
            out += &<$m::Ui as TS>::decl(&cfg);
            out += &format!("{:?}\n", <$m::Page as TS>::docs());
            out += &<$m::Page as TS>::decl(&cfg);
            out += &format!("{:?}\n", <$m::HookInfo as TS>::docs());
            out += &<$m::HookInfo as TS>::decl(&cfg);
            out += &format!("{:?}\n", <$m::Order as TS>::docs());
            out += &<$m::Order as TS>::decl(&cfg);
            out
        }};
    }
    let (old, new) = (decl!(host_v0), decl!(host_new));
    assert!(
        old.contains("ExtensionInfo") && old.contains("HookOrder"),
        "{old}"
    );
    assert_eq!(old, new);
}
