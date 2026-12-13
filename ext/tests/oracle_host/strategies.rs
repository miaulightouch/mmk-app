//! Generators: manifests (valid ones, and one for each kind of mistake), zips, folders, registrations, scripts for the
//! test backend, and the operations of a running host.

use super::fixtures::*;
use mmk_proto::v1;
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Map, Value, json};

pub const LANGS: [&str; 3] = ["zh-TW", "ja", "en"];

pub fn langs() -> Vec<String> {
    LANGS.map(String::from).to_vec()
}

pub fn pick<T: Clone + std::fmt::Debug + 'static>(v: &[T]) -> impl Strategy<Value = T> + use<T> {
    select(v.to_vec())
}

fn s(x: &str) -> String {
    x.to_string()
}

// ---- manifests ----

fn locales(langs: &[&str], keys: &[&str]) -> Value {
    let mut m = Map::new();
    for l in langs {
        let mut t = Map::new();
        for k in keys {
            t.insert(k.to_string(), json!(format!("{k} in {l}")));
        }
        m.insert(l.to_string(), Value::Object(t));
    }
    Value::Object(m)
}

pub const IDS: [&str; 6] = ["alpha", "beta", "gamma", "zid", "e1", "e2"];

/// A valid manifest (some without a backend, some without a page, a few with a backend named `bk`).
pub fn base_manifest() -> impl Strategy<Value = Value> {
    (
        prop_oneof![8 => pick(&IDS).prop_map(String::from).boxed(), 2 => "[a-z0-9-]{1,10}".boxed()],
        any::<bool>(),
        0..3u8,
        prop_oneof![Just(None), Just(Some("d"))],
        pick(&["1", "", "1.2.3-x"]),
        prop_oneof![
            Just(vec!["n", "t"]),
            Just(vec!["n", "t", "d"]),
            Just(vec!["n", "t", "é", "q\"x"])
        ],
    )
        .prop_map(|(id, backend, ui, desc, version, keys)| {
            let mut m = Map::new();
            m.insert("id".into(), json!(id));
            m.insert("name".into(), json!("n"));
            m.insert("version".into(), json!(version));
            if let Some(d) = desc
                && keys.contains(&d)
            {
                m.insert("description".into(), json!(d));
            }
            m.insert("contract".into(), json!(mmk_proto::CONTRACT_MAJOR));
            if backend {
                m.insert("backend".into(), json!("bk"));
                m.insert("abi".into(), json!(1));
            }
            if ui > 0 || !backend {
                m.insert(
                    "ui".into(),
                    json!({"entry":"ui/index.js","pages":[{"id":"main","title":"t"}]}),
                );
            }
            m.insert("locales".into(), locales(&LANGS, &keys));
            Value::Object(m)
        })
}

/// One mistake (or odd choice) in a manifest, on the JSON value.
#[derive(Clone, Debug)]
pub enum Fault {
    Set(&'static str, Value),
    Remove(&'static str),
    Page(Value),
    Locales(Value),
    LocaleKey(&'static str, &'static str, bool),
}

fn fault() -> impl Strategy<Value = Fault> {
    let id = prop_oneof![
        Just(json!("Bad_ID")),
        Just(json!("")),
        Just(json!("a".repeat(65))),
        Just(json!("a".repeat(64))),
        Just(json!("é")),
        Just(json!("-")),
        Just(json!("a b")),
        Just(json!("../x")),
        Just(json!(5)),
    ];
    let contract = prop_oneof![
        Just(json!(0)),
        Just(json!(2)),
        Just(json!(u32::MAX)),
        Just(json!(4294967296u64)),
        Just(json!(-1)),
        Just(json!(1.5)),
        Just(json!("1")),
        Just(json!(null)),
    ];
    let abi = prop_oneof![
        Just(json!(null)),
        Just(json!(0)),
        Just(json!(1)),
        Just(json!(2)),
        Just(json!("x")),
        Just(json!(-1)),
    ];
    let backend = prop_oneof![
        Just(json!(null)),
        Just(json!("b")),
        Just(json!("")),
        Just(json!("a/b")),
        Just(json!("..")),
        Just(json!("nothere")),
        Just(json!(5)),
    ];
    let text = prop_oneof![
        Just(json!("n")),
        Just(json!("t")),
        Just(json!("")),
        Just(json!("zz")),
        Just(json!("q\"x")),
        Just(json!("é")),
        Just(json!("a\nb")),
        Just(json!(null)),
        Just(json!(3)),
    ];
    let ui = prop_oneof![
        Just(json!(null)),
        Just(json!({"entry":"/abs","pages":[]})),
        Just(json!({"entry":"","pages":[]})),
        Just(json!({"entry":"a/./b","pages":[]})),
        Just(json!({"entry":"a\\..\\b","pages":[]})),
        Just(json!({"entry":"./a","pages":[]})),
        Just(json!({"entry":"a/","pages":[]})),
        Just(json!({"entry":"..","pages":[]})),
        Just(json!({"entry":"a//b","pages":[]})),
        Just(json!({"entry":"C:x","pages":[]})),
        Just(json!({"entry":"ui/i.js","pages":[{"id":"Ok","title":"t"}]})),
        Just(json!({"entry":"ui/i.js","pages":[{"id":"a","title":"t"},{"id":"A","title":"t"}]})),
        Just(json!({"entry":"ui/i.js","pages":[{"id":"a","title":"t"},{"id":"a","title":""}]})),
        Just(json!({"entry":"ui/i.js","pages":[{"id":"a","title":"zz"},{"id":"a","title":"t"}]})),
        Just(json!({"entry":"ui/i.js","pages":[{"id":"","title":"t"}]})),
        Just(json!({"entry":"ui/i.js"})),
        Just(json!({"pages":[]})),
        Just(json!({"entry":"ui/i.js","pages":[{"id":"a"}]})),
        Just(json!([])),
    ];
    let required = pick(&[
        "id",
        "name",
        "version",
        "contract",
        "locales",
        "ui",
        "backend",
        "abi",
        "description",
    ]);
    let loc = prop_oneof![
        Just(json!({})),
        Just(json!([])),
        Just(locales(&["en"], &["n"])),
        Just(locales(&["en", "ja"], &["n", "t"])),
        Just(locales(&["zh-TW", "en"], &["n", "t"])),
        Just(locales(&["ko", "ja", "en", "zh-TW"], &["n", "t"])),
        Just(json!({"en":{"n":"a"},"ja":{"n":"a","t":"b"}})),
        Just(json!({"en":{"n":"a","t":"b"},"ja":{"n":"a"}})),
        Just(json!({"en":{"n":"a","t":"b"},"ja":{"n":"a","x":"b"}})),
        Just(json!({"en":{"n":1}})),
        Just(json!({"en":5})),
    ];
    prop_oneof![
        3 => id.prop_map(|v| Fault::Set("id", v)),
        2 => contract.prop_map(|v| Fault::Set("contract", v)),
        3 => abi.prop_map(|v| Fault::Set("abi", v)),
        3 => backend.prop_map(|v| Fault::Set("backend", v)),
        2 => text.clone().prop_map(|v| Fault::Set("name", v)),
        2 => text.clone().prop_map(|v| Fault::Set("description", v)),
        1 => text.clone().prop_map(|v| Fault::Set("version", v)),
        1 => text.prop_map(|v| Fault::Set("zz-unknown", v)),
        4 => ui.prop_map(|v| Fault::Set("ui", v)),
        3 => required.prop_map(Fault::Remove),
        3 => loc.prop_map(Fault::Locales),
        1 => Just(Fault::LocaleKey("ja", "t", true)),
        1 => Just(Fault::LocaleKey("en", "x", false)),
        1 => Just(Fault::Page(json!({"id":"p","title":"t"}))),
    ]
}

fn apply(f: &Fault, v: &mut Value) {
    let Some(m) = v.as_object_mut() else { return };
    match f {
        Fault::Set(k, x) => {
            m.insert(k.to_string(), x.clone());
        }
        Fault::Remove(k) => {
            m.remove(*k);
        }
        Fault::Locales(x) => {
            m.insert("locales".into(), x.clone());
        }
        Fault::LocaleKey(lang, key, remove) => {
            if let Some(t) = m
                .get_mut("locales")
                .and_then(|l| l.get_mut(*lang))
                .and_then(Value::as_object_mut)
            {
                if *remove {
                    t.remove(*key);
                } else {
                    t.insert(key.to_string(), json!("x"));
                }
            }
        }
        Fault::Page(p) => {
            if let Some(pages) = m
                .get_mut("ui")
                .and_then(|u| u.get_mut("pages"))
                .and_then(Value::as_array_mut)
            {
                pages.push(p.clone());
            }
        }
    }
}

/// A change to the text of a manifest, below the JSON.
#[derive(Clone, Debug)]
pub enum Spoil {
    None,
    Truncate(usize),
    Bom,
    Tail(&'static str),
    DuplicateKey,
    Array,
    Empty,
    Space,
    Swap(&'static str, &'static str),
}

fn spoil() -> impl Strategy<Value = Spoil> {
    prop_oneof![
        12 => Just(Spoil::None),
        1 => (0..120usize).prop_map(Spoil::Truncate),
        1 => Just(Spoil::Bom),
        1 => pick(&["x", "{}", ",", "\u{0}"]).prop_map(Spoil::Tail),
        1 => Just(Spoil::DuplicateKey),
        1 => Just(Spoil::Array),
        1 => Just(Spoil::Empty),
        1 => Just(Spoil::Space),
        1 => pick(&[("\"id\"", "\"ID\""), (":", " : "), ("{", "{,"), ("\"", "'")]).prop_map(|(a, b)| Spoil::Swap(a, b)),
    ]
}

fn spoiled(text: String, sp: &Spoil) -> String {
    match sp {
        Spoil::None => text,
        Spoil::Truncate(n) => text.chars().take(*n).collect(),
        Spoil::Bom => format!("\u{feff}{text}"),
        Spoil::Tail(t) => format!("{text}{t}"),
        Spoil::DuplicateKey => text.replacen('{', "{\"contract\":1,", 1),
        Spoil::Array => format!("[{text}]"),
        Spoil::Empty => String::new(),
        Spoil::Space => format!("  \n{text}\n "),
        Spoil::Swap(a, b) => text.replacen(a, b, 1),
    }
}

/// The text of a manifest file: valid, or with up to two mistakes, or damaged as text.
pub fn manifest_text() -> impl Strategy<Value = String> {
    (
        base_manifest(),
        prop_oneof![4 => Just(0usize), 4 => Just(1usize), 1 => Just(2usize)],
        prop::collection::vec(fault(), 2),
        spoil(),
    )
        .prop_map(|(mut v, n, faults, sp)| {
            for f in faults.iter().take(n) {
                apply(f, &mut v);
            }
            spoiled(v.to_string(), &sp)
        })
}

/// A valid manifest for the extension `id`, with a backend named `backend` if given.
pub fn manifest_of(id: &str, backend: Option<&str>) -> String {
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("name".into(), json!("n"));
    m.insert("version".into(), json!("1"));
    m.insert("contract".into(), json!(mmk_proto::CONTRACT_MAJOR));
    if let Some(b) = backend {
        m.insert("backend".into(), json!(b));
        m.insert("abi".into(), json!(1));
    }
    m.insert(
        "ui".into(),
        json!({"entry":"ui/index.js","pages":[{"id":"main","title":"t"}]}),
    );
    m.insert("locales".into(), locales(&LANGS, &["n", "t"]));
    Value::Object(m).to_string()
}

// ---- zips and folders ----

const ZIP_NAMES: [&str; 22] = [
    "ok.txt",
    "ui/index.js",
    "ui/z/a.css",
    "a/b/c.txt",
    "d/",
    "ui/",
    "../x.txt",
    "../../evil.txt",
    "/abs/x",
    "a/../b.txt",
    "a/../../c.txt",
    "x/./y.txt",
    "d\\e.txt",
    "..\\w.txt",
    "C:evil",
    "nul\u{0}x",
    "ok.txt",
    "manifest.json/",
    "Manifest.json",
    "sub/manifest.json",
    "é/ü.txt",
    "a//b.txt",
];

fn zip_extra() -> impl Strategy<Value = ZSpec> {
    (pick(&ZIP_NAMES), prop::collection::vec(any::<u8>(), 0..8)).prop_map(|(n, b)| ZSpec {
        name: n.to_string(),
        data: Data::Bytes(if n.ends_with('/') { vec![] } else { b }),
        bad_crc: false,
    })
}

/// Entries of a zip holding the manifest `text` (somewhere in it) and a few odd ones.
pub fn zip_entries(text: impl Strategy<Value = String>) -> impl Strategy<Value = Vec<ZSpec>> {
    (
        text,
        prop::collection::vec(zip_extra(), 0..5),
        0..6usize,
        prop_oneof![8 => pick(&["manifest.json"]), 1 => pick(&["Manifest.json", "sub/manifest.json", "manifest.json/"])],
        prop_oneof![12 => Just(false), 1 => Just(true)],
    )
        .prop_map(|(text, mut extra, at, name, bad_crc)| {
            let at = at.min(extra.len());
            extra.insert(
                at,
                ZSpec {
                    name: name.to_string(),
                    data: Data::Bytes(text.into_bytes()),
                    bad_crc,
                },
            );
            extra
        })
}

pub fn ui_files() -> Vec<(String, Data)> {
    vec![(
        "ui/index.js".into(),
        Data::Bytes(b"export default {}".to_vec()),
    )]
}

fn folder(manifest: Option<String>, extra: Vec<(String, Vec<u8>)>, dirs: Vec<String>) -> Entry {
    let mut files = ui_files();
    if let Some(m) = manifest {
        files.push(("manifest.json".into(), Data::Bytes(m.into_bytes())));
    }
    files.extend(extra.into_iter().map(|(p, b)| (p, Data::Bytes(b))));
    Entry::Folder { files, dirs }
}

fn bad_zip_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        Just(vec![]),
        Just(b"nope".to_vec()),
        Just(b"PK\x05\x06".to_vec()),
        prop::collection::vec(any::<u8>(), 0..40),
        // A valid zip, cut short.
        (0..120usize).prop_map(|n| {
            let z = raw_zip(&[ZEntry::file(
                "manifest.json",
                manifest_of("cut", None).as_bytes(),
            )]);
            z[..n.min(z.len())].to_vec()
        }),
    ]
}

/// A manifest for a folder or zip in a scenario: damaged now and then.
fn some_manifest() -> impl Strategy<Value = String> {
    prop_oneof![
        8 => (pick(&IDS), prop_oneof![Just(None), Just(Some("bk"))]).prop_map(|(i, b)| manifest_of(i, b)),
        3 => manifest_text(),
    ]
}

const ENTRY_NAMES: [&str; 14] = [
    "a",
    "b",
    "Zdir",
    "m",
    "n1",
    "a.zip",
    "b.zip",
    "B.ZIP",
    "u.Zip",
    "dir.zip",
    "notes.txt",
    ".hid",
    "é",
    "sp ace.zip",
];

pub fn entry() -> impl Strategy<Value = Entry> {
    prop_oneof![
        6 => (some_manifest(), prop::collection::vec(("[a-z]{1,3}", prop::collection::vec(any::<u8>(), 0..4)), 0..2)).prop_map(|(m, ex)| folder(Some(m), ex, vec![])),
        1 => Just(folder(None, vec![], vec![])),
        1 => Just(Entry::Folder { files: vec![], dirs: vec!["manifest.json".into()] }),
        1 => Just(Entry::Folder { files: vec![], dirs: vec![] }),
        6 => zip_entries(some_manifest()).prop_map(Entry::Zip),
        1 => bad_zip_bytes().prop_map(Entry::File),
        1 => Just(Entry::File(b"hi".to_vec())),
        1 => Just(Entry::Folder { files: vec![], dirs: vec!["x/y".into()] }),
        5 => (pick(&IDS), any::<bool>()).prop_map(|(id, zipped)| backend_entry(id, zipped)),
    ]
}

/// An extension with a backend (the test backend, named `bk`), as a folder or as a zip.
pub fn backend_entry(id: &str, zipped: bool) -> Entry {
    if zipped {
        Entry::Zip(vec![
            ZSpec {
                name: "manifest.json".into(),
                data: Data::Bytes(manifest_of(id, Some("bk")).into_bytes()),
                bad_crc: false,
            },
            ZSpec {
                name: "bk".into(),
                data: Data::Lib(vec![]),
                bad_crc: false,
            },
        ])
    } else {
        backend_folder(id, "bk", Some(vec![]), 1)
    }
}

/// What the test backend does in `new`, for any extension of the generated scenarios.
pub fn backend_script() -> impl Strategy<Value = String> {
    (
        prop_oneof![8 => Just("ok"), 1 => Just("null"), 1 => Just("nullempty"), 1 => Just("badreg")],
        registration_bytes(false),
        prop::collection::vec(feed_action(true), 0..3),
    )
        .prop_map(|(new, (reg, hooks), actions)| {
            let acts: Vec<Vec<String>> = hooks.iter().map(|_| actions.clone()).collect();
            let mut s = start_script(new, "boom", &reg);
            for (h, a) in hooks.iter().zip(&acts) {
                if !a.is_empty() {
                    s += &format!("feed.{}={}\n", h.id, a.join(","));
                }
            }
            s
        })
}

pub fn entries() -> impl Strategy<Value = Vec<(String, Entry)>> {
    prop::collection::vec((pick(&ENTRY_NAMES), entry()), 0..7).prop_map(|v| {
        // One entry per name (and per name in lower case: some file systems do not tell them apart).
        let mut seen = std::collections::BTreeSet::new();
        v.into_iter()
            .filter(|(n, _)| seen.insert(n.to_lowercase()))
            .map(|(n, e)| (n.to_string(), e))
            .collect()
    })
}

fn lang_set() -> impl Strategy<Value = Vec<String>> {
    prop_oneof![
        6 => Just(langs()),
        1 => Just(vec![]),
        1 => Just(vec![s("zh-TW"), s("ko"), s("en")]),
        1 => Just(vec![s("en")]),
        1 => Just(vec![s("ja"), s("zh-TW")]),
    ]
}

pub fn scenario() -> impl Strategy<Value = Scenario> {
    (
        entries(),
        prop_oneof![8 => Just(ExtRoot::Dir), 1 => Just(ExtRoot::Missing), 1 => Just(ExtRoot::IsFile)],
        prop_oneof![4 => Just(false), 1 => Just(true)],
        prop_oneof![
            6 => Just(UnpackAt::Sibling),
            2 => Just(UnpackAt::SiblingExisting),
            1 => Just(UnpackAt::InsideSub),
            1 => Just(UnpackAt::InsideExisting),
            1 => Just(UnpackAt::SameAsExt),
            1 => Just(UnpackAt::Dotdot),
            1 => Just(UnpackAt::Parent),
            1 => Just(UnpackAt::ViaExisting),
        ],
        prop_oneof![5 => Just(DataAt::Missing), 2 => Just(DataAt::Existing), 1 => Just(DataAt::IsFile)],
        lang_set(),
        prop::collection::vec(pick(&["alpha", "zid", "e2", "nope", "a.zip", "ALPHA"]), 0..3)
            .prop_map(|v| v.into_iter().map(String::from).collect()),
        pick(&["0.0.0", "1.2.3", ""]).prop_map(String::from),
        order(),
        prop::collection::vec((pick(&IDS), backend_script()), 0..3),
    )
        .prop_map(
            |(entries, ext_root, via, unpack, data, langs, off, app, order, scripts)| Scenario {
                entries,
                ext_root,
                via,
                unpack,
                data,
                langs,
                off,
                app,
                order,
                scripts: scripts.into_iter().map(|(i, s)| (i.to_string(), s)).collect(),
            },
        )
}

/// A folder with a backend named `name` (the library file is named as the host looks for it, unless `lib` is None).
pub fn backend_folder(id: &str, name: &str, lib: Option<Vec<&'static str>>, abi: u32) -> Entry {
    let manifest = manifest_of(id, Some(name)).replace(r#""abi":1"#, &format!(r#""abi":{abi}"#));
    let mut files = vec![(
        "manifest.json".to_string(),
        Data::Bytes(manifest.into_bytes()),
    )];
    if let Some(l) = lib {
        files.push((name.to_string(), Data::Lib(l)));
    }
    files.extend(ui_files());
    Entry::Folder {
        files,
        dirs: vec![],
    }
}

pub fn start_script(new: &str, text: &str, reg: &[u8]) -> String {
    let mut s = format!("new={new}\nnew.text={}\n", hex(text.as_bytes()));
    if !reg.is_empty() {
        s += &format!("reg={}\n", hex(reg));
    }
    s
}

// ---- hooks ----

#[derive(Clone, Debug)]
pub struct HookSpec {
    pub id: String,
    pub kind: i32,
    pub events: Vec<String>,
    pub ops: Vec<u32>,
    pub name: String,
    pub description: String,
}

pub const HOOK_IDS: [&str; 5] = ["l", "m", "p", "h1", "h2"];

fn event_name() -> impl Strategy<Value = String> {
    prop_oneof![
        14 => pick(mmk_ext::host::EVENT_KINDS).prop_map(String::from),
        1 => pick(&["Hit", "self_identity", "", "hits", "hit "]).prop_map(String::from),
    ]
}

pub fn hook(valid: bool) -> impl Strategy<Value = HookSpec> {
    let w = if valid { 0 } else { 1 };
    (
        prop_oneof![20 => pick(&HOOK_IDS).prop_map(String::from), w => Just(String::new())],
        prop_oneof![20 => 0..=2i32, w => pick(&[3, 9, -1, 100])],
        prop::collection::vec(
            if valid {
                prop_oneof![
                    8 => pick(&["hit", "zone", "actor", "status"]).prop_map(String::from),
                    2 => pick(mmk_ext::host::EVENT_KINDS).prop_map(String::from),
                ]
                .boxed()
            } else {
                event_name().boxed()
            },
            0..3,
        ),
        prop::collection::vec(1..9u32, 0..3),
        prop_oneof![20 => pick(&["n", "t"]).prop_map(String::from), w => pick(&["", "zz", "q\"x"]).prop_map(String::from)],
        prop_oneof![20 => pick(&["", "n", "t"]).prop_map(String::from), w => pick(&["zz", "é"]).prop_map(String::from)],
    )
        .prop_map(|(id, kind, events, ops, name, description)| HookSpec {
            events: if kind == 1 { vec![] } else { events },
            id,
            kind,
            ops,
            name,
            description,
        })
}

/// The bytes of a `Registration` of these hooks.
pub fn registration(hooks: &[HookSpec]) -> Vec<u8> {
    use mmk_ext::Message;
    mmk_ext::proto::Registration {
        hooks: hooks
            .iter()
            .map(|h| mmk_ext::proto::Hook {
                id: h.id.clone(),
                kind: h.kind,
                events: h.events.clone(),
                raw_opcodes: h.ops.clone(),
                name: h.name.clone(),
                description: h.description.clone(),
            })
            .collect(),
    }
    .encode_to_vec()
}

/// Hooks with different ids (so the registration is accepted) when `valid`; else any, and sometimes bytes that are not a
/// registration.
pub fn registration_bytes(valid: bool) -> impl Strategy<Value = (Vec<u8>, Vec<HookSpec>)> {
    prop_oneof![
        20 => prop::collection::vec(hook(valid), 0..5).prop_map(move |mut hs| {
            if valid {
                let mut seen = std::collections::HashSet::new();
                hs.retain(|h| seen.insert(h.id.clone()));
            }
            (registration(&hs), hs)
        }),
        if valid { 0 } else { 1 } => prop::collection::vec(any::<u8>(), 0..16).prop_map(|b| (b, vec![])),
    ]
}

pub fn feed_action(code_texts: bool) -> impl Strategy<Value = String> {
    let w = if code_texts { 4 } else { 0 };
    prop_oneof![
        10 => pick(&["echo", "same", "drop", "bang", "op+", "pub2", "none", "empty"]).prop_map(String::from),
        4 => pick(&[1u32, 2, 3, 5, 12, 20, 26, 27, 99]).prop_map(|t| format!("emit:{t}")),
        w => pick(&["garbage", "fail-empty", "fail:6665656420", "panic:6f6f7073", "code:7:736576656e", "code:2:", "code:-1:78", "fail:ff"]).prop_map(String::from),
    ]
}

/// `new` of the script, and per hook the feed actions (the first of each list is the first call's).
pub fn script(
    reg: &[u8],
    hooks: &[HookSpec],
    actions: &[Vec<String>],
    call: &[(&str, String)],
) -> String {
    let mut s = format!("reg={}\n", hex(reg));
    for (h, a) in hooks.iter().zip(actions) {
        if !a.is_empty() {
            s += &format!("feed.{}={}\n", h.id, a.join(","));
        }
    }
    for (m, a) in call {
        s += &format!("call.{m}={a}\n");
    }
    s
}

pub fn call_action() -> impl Strategy<Value = String> {
    pick(&[
        "echo",
        "json:7b7d",
        "okempty",
        "garbage",
        "fail:6e6f",
        "panic:6f6f7073",
        "code:7:73",
        "fail-empty",
    ])
    .prop_map(String::from)
}

// ---- orders ----

pub const KEYS: [&str; 13] = [
    "e1/l", "e1/m", "e1/p", "e2/l", "e2/m", "e2/p", "e3/m", "e3/p", "e1/h1", "e2/h2", "nope/x", "",
    "e1/m",
];

pub fn order() -> impl Strategy<Value = (Vec<String>, Vec<String>)> {
    let keys = || prop::collection::vec(pick(&KEYS).prop_map(String::from), 0..6);
    (keys(), keys())
}

// ---- events and operations ----

/// Tags of the kinds of `mmk.proto`'s `Event.kind` (those an empty message of that tag decodes to).
pub fn event_tags() -> Vec<u32> {
    (1..60u32).filter(|t| empty_event(*t).is_some()).collect()
}

/// The event whose kind has this tag, empty, if there is one.
fn empty_event(tag: u32) -> Option<v1::Event> {
    use prost::Message;
    let mut b = vec![];
    prost::encoding::encode_key(tag, prost::encoding::WireType::LengthDelimited, &mut b);
    b.push(0);
    v1::Event::decode(&b[..]).ok().filter(|e| e.kind.is_some())
}

/// An event of the kind with this tag, made to tell from the others by `n` where there is a field for it.
pub fn make_event(tag: u32, n: u32) -> v1::Event {
    use v1::event::Kind;
    let kind = match tag {
        2 => Kind::Zone(v1::Zone {
            t: n as f64,
            zone: n,
        }),
        3 => Kind::Actor(v1::Actor {
            id: n as u64,
            ..Default::default()
        }),
        5 => Kind::Hit(v1::Hit {
            seq: n as u64,
            ..Default::default()
        }),
        _ => return empty_event(tag).expect("a tag of Event.kind"),
    };
    v1::Event { kind: Some(kind) }
}

/// An event: the tag of its kind (0: no kind) and a number.
pub fn event() -> impl Strategy<Value = (u32, u32)> {
    let tags = event_tags();
    (
        prop_oneof![1 => Just(0u32), 8 => pick(&[1u32, 2, 3, 5]), 4 => select(tags)],
        0..1000u32,
    )
}

pub fn to_event((tag, n): (u32, u32)) -> v1::Event {
    if tag == 0 {
        v1::Event { kind: None }
    } else {
        make_event(tag, n)
    }
}

pub fn flow() -> impl Strategy<Value = v1::Flow> {
    let endpoint = prop_oneof![
        Just(None),
        (any::<u32>(), 0..70000u32).prop_map(|(a, port)| Some(v1::Endpoint {
            addr: Some(v1::endpoint::Addr::V4(a)),
            port
        })),
        (prop::collection::vec(any::<u8>(), 16), 0..70000u32).prop_map(|(a, port)| Some(
            v1::Endpoint {
                addr: Some(v1::endpoint::Addr::V6(a)),
                port
            }
        )),
    ];
    (endpoint.clone(), endpoint).prop_map(|(server, client)| v1::Flow { server, client })
}

#[derive(Clone, Debug)]
pub enum Op {
    Rewrite {
        t: f64,
        flow: v1::Flow,
        opcode: u32,
        body: Option<Vec<u8>>,
    },
    Process {
        raw: Option<(f64, v1::Flow, u32, Option<Vec<u8>>)>,
        evs: Vec<(u32, u32)>,
    },
    Event((u32, u32)),
    Flush,
    Call {
        id: &'static str,
        method: &'static str,
        json: String,
    },
    SetOrder((Vec<String>, Vec<String>)),
}

fn body() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop_oneof![
        1 => Just(None),
        8 => prop::collection::vec(any::<u8>(), 0..4).prop_map(Some),
    ]
}

fn opcode() -> impl Strategy<Value = u32> {
    prop_oneof![10 => 1..10u32, 1 => Just(0u32), 1 => Just(u32::MAX)]
}

pub fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0.0..100.0f64, flow(), opcode(), body()).prop_map(|(t, flow, opcode, body)| Op::Rewrite { t, flow, opcode, body }),
        5 => (
            prop::option::of((0.0..100.0f64, flow(), opcode(), body())),
            prop::collection::vec(event(), 0..6),
        ).prop_map(|(raw, evs)| Op::Process { raw, evs }),
        5 => event().prop_map(Op::Event),
        4 => Just(Op::Flush),
        3 => (
            pick(&["e1", "e2", "e3", "nope", "e1"]),
            pick(&["echo", "fail", "panic", "garbage", "code7", "silent", "other"]),
            "[a-z0-9\"{}:]{0,6}",
        ).prop_map(|(id, method, json)| Op::Call { id, method, json }),
        2 => order().prop_map(Op::SetOrder),
    ]
}
