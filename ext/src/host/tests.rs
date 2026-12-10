use super::*;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mmk-ext-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Its texts in the app's languages, as [`LANGS`].
const LOCALES: &str = r#"{"zh-TW":{"n":"Name zh","t":"Page zh"},"ja":{"n":"Name ja","t":"Page ja"},"en":{"n":"Name","t":"Page"}}"#;
const LANGS: [&str; 3] = ["zh-TW", "ja", "en"];

fn langs() -> Vec<String> {
    LANGS.map(String::from).to_vec()
}

fn manifest(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"n","version":"1.0.0","contract":{},"ui":{{"entry":"ui/index.js","pages":[{{"id":"main","title":"t"}}]}},"locales":{LOCALES}}}"#,
        mmk_proto::CONTRACT_MAJOR
    )
}

#[test]
fn a_manifest_is_checked() {
    assert!(Manifest::parse(manifest("ok-1").as_bytes()).is_ok());
    assert!(
        Manifest::parse(manifest("Bad").as_bytes())
            .unwrap_err()
            .contains("id")
    );
    assert!(Manifest::parse(manifest("../x").as_bytes()).is_err());
    let other = manifest("x").replace(
        &format!("\"contract\":{}", mmk_proto::CONTRACT_MAJOR),
        "\"contract\":999",
    );
    assert!(
        Manifest::parse(other.as_bytes())
            .unwrap_err()
            .contains("contract")
    );
    let up = manifest("x").replace("ui/index.js", "../index.js");
    assert!(
        Manifest::parse(up.as_bytes())
            .unwrap_err()
            .contains("ui.entry")
    );
    let with = |extra: &str| manifest("x").replace("\"ui\"", &format!("{extra}\"ui\""));
    let parse = |extra: &str| Manifest::parse(with(extra).as_bytes());
    assert!(
        parse(r#""backend":"b","abi":99,"#)
            .unwrap_err()
            .contains("ABI 99")
    );
    assert_eq!(
        parse(r#""backend":"b","#).unwrap_err(),
        "a backend without the ABI it was built for"
    );
    assert_eq!(
        parse(r#""abi":1,"#).unwrap_err(),
        "an ABI without a backend"
    );
    let m = parse(&format!(r#""backend":"b","abi":{},"#, abi::VERSION)).unwrap();
    assert_eq!(
        (m.backend.as_deref(), m.abi),
        (Some("b"), Some(abi::VERSION))
    );
    assert_eq!(Manifest::parse(manifest("x").as_bytes()).unwrap().abi, None);
}

#[test]
fn what_a_manifest_shows_is_a_key_of_its_texts_in_every_language() {
    let err = |json: String| Manifest::parse(json.as_bytes()).unwrap_err();
    // Text where a key goes: its name, a page's title, its description.
    assert!(err(manifest("x").replace(r#""name":"n""#, r#""name":"Name""#)).contains("\"Name\""));
    assert!(err(manifest("x").replace(r#""title":"t""#, r#""title":"Page""#)).contains("\"Page\""));
    assert!(
        err(manifest("x").replace(r#""name":"n""#, r#""name":"n","description":"d""#))
            .contains("\"d\"")
    );
    // No texts; a language short of a key the others have, either way round.
    assert!(err(manifest("x").replace(LOCALES, "{}")).contains("locales"));
    let short = manifest("x").replace(r#""en":{"n":"Name","t":"Page"}"#, r#""en":{"n":"Name"}"#);
    assert!(err(short).contains("\"t\""));
    let extra = manifest("x").replace(
        r#""en":{"n":"Name","t":"Page"}"#,
        r#""en":{"n":"Name","t":"Page","x":"X"}"#,
    );
    assert!(err(extra).contains("\"x\""));
    // Read, it is not used without one of the app's languages.
    let m = Manifest::parse(manifest("x").as_bytes()).unwrap();
    assert!(m.speaks(&langs()).is_ok());
    assert_eq!(
        m.speaks(&["zh-TW".into(), "ko".into()]),
        Err("locales: no ko".into())
    );
}

#[test]
fn a_registration_is_checked() {
    use crate::proto::{Hook, HookKind, Registration};
    fn hook(id: &str, kind: HookKind) -> Hook {
        Hook {
            id: id.into(),
            kind: kind as i32,
            name: "n".into(),
            ..Default::default()
        }
    }
    fn listen(id: &str) -> Hook {
        hook(id, HookKind::Listen)
    }
    fn middleware(id: &str) -> Hook {
        hook(id, HookKind::Middleware)
    }
    fn preprocessor(id: &str) -> Hook {
        hook(id, HookKind::Preprocessor)
    }
    fn hooks(h: impl IntoIterator<Item = Hook>) -> Registration {
        Registration {
            hooks: h.into_iter().collect(),
        }
    }
    trait HookExt: Sized {
        fn name(self, n: &str) -> Self;
        fn description(self, d: &str) -> Self;
        fn events(self, k: &[&str]) -> Self;
        fn raw(self, o: &[u32]) -> Self;
    }
    impl HookExt for Hook {
        fn name(mut self, n: &str) -> Self {
            self.name = n.into();
            self
        }
        fn description(mut self, d: &str) -> Self {
            self.description = d.into();
            self
        }
        fn events(mut self, k: &[&str]) -> Self {
            self.events.extend(k.iter().map(|s| s.to_string()));
            self
        }
        fn raw(mut self, o: &[u32]) -> Self {
            self.raw_opcodes.extend_from_slice(o);
            self
        }
    }
    assert!(
        registered(&hooks([listen("a").events(&["hits"])]))
            .err()
            .unwrap()
            .contains("hits")
    );
    assert!(
        registered(&hooks([listen("a"), middleware("a")]))
            .err()
            .unwrap()
            .contains("of its own")
    );
    assert!(
        registered(&hooks([listen("")]))
            .err()
            .unwrap()
            .contains("of its own")
    );
    assert!(
        registered(&hooks([preprocessor("p").events(&["hit"])]))
            .err()
            .unwrap()
            .contains("game messages only")
    );
    let mut bad = listen("x");
    bad.kind = 9;
    assert!(registered(&hooks([bad])).is_err());
    // What the settings show of it is a key of its texts: there must be one.
    assert!(
        registered(&hooks([listen("x").name("")]))
            .err()
            .unwrap()
            .contains("a name needed")
    );
    // Any number of each kind, in the order given.
    let r = registered(&hooks([
        middleware("m1")
            .events(&["hit"])
            .name("One")
            .description("d"),
        preprocessor("p").raw(&[1]),
        middleware("m2").raw(&[2]),
        listen("l"),
    ]))
    .unwrap();
    let got: Vec<_> = r
        .iter()
        .map(|(h, i)| (i.kind.as_str(), h.id.as_str(), i.name.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("middleware", "m1", "One"),
            ("preprocessor", "p", "n"),
            ("middleware", "m2", "n"),
            ("listen", "l", "n")
        ]
    );
    assert_eq!(r[0].1.description, "d");
}

/// Every kind in mmk.proto's `Event.kind` is named as its field is named there, and every name but `self_identity`
/// (the app's alone) is in EVENT_KINDS, once. kind_name fails to compile until a new kind is named; this fails
/// until it is named right and listed.
#[test]
fn every_kind_has_a_name() {
    let proto = include_str!("../../../proto/proto/mmk.proto");
    let start = proto
        .find("message Event {")
        .expect("message Event in mmk.proto");
    let body = &proto[start..];
    let oneof = &body[body.find("oneof kind {").unwrap()..];
    let oneof = &oneof[..oneof.find('}').unwrap()];
    // `Type field = tag;` lines of the oneof.
    // Every line of the oneof, its comment cut off, is empty or `Type field = tag;`: anything else fails here, so
    // no kind is passed over unread.
    let fields: Vec<(&str, u32)> = oneof
        .lines()
        .skip(1)
        .map(|l| l.split("//").next().unwrap().trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            let w: Vec<&str> = l
                .strip_suffix(';')
                .unwrap_or("")
                .split_whitespace()
                .collect();
            match w[..] {
                [_, name, "=", tag] => {
                    (name, tag.parse().unwrap_or_else(|_| panic!("tag of `{l}`")))
                }
                _ => panic!("a line of Event.kind not read as `Type field = tag;`: `{l}`"),
            }
        })
        .collect();
    assert!(
        fields.len() >= 25,
        "read {} kinds from mmk.proto",
        fields.len()
    );
    let mut named = vec![];
    for (field, tag) in &fields {
        // An Event holding this kind, empty: its key (tag, length-delimited) and a length of 0.
        let mut b = vec![];
        prost::encoding::encode_key(*tag, prost::encoding::WireType::LengthDelimited, &mut b);
        b.push(0);
        let kind = v1::Event::decode(&b[..])
            .unwrap()
            .kind
            .unwrap_or_else(|| panic!("no kind at tag {tag}"));
        assert_eq!(kind_name(&kind), *field, "tag {tag}");
        if *field != "self_identity" {
            named.push(*field);
        }
    }
    let mut listed = EVENT_KINDS.to_vec();
    listed.sort();
    named.sort();
    assert_eq!(
        listed, named,
        "EVENT_KINDS is every kind but self_identity, once each"
    );
}

#[test]
fn zips_and_folders_load_and_broken_ones_are_listed() {
    let root = tmp("load");
    let (exts, unpack, data) = (
        root.join("extensions"),
        root.join("unpack"),
        root.join("data"),
    );
    // A folder, used in place.
    let folder = exts.join("in-place");
    std::fs::create_dir_all(folder.join("ui")).unwrap();
    std::fs::write(folder.join(MANIFEST), manifest("folder")).unwrap();
    std::fs::write(folder.join("ui/index.js"), "export function mount() {}").unwrap();
    // The same, packed (another id).
    let src = root.join("src");
    std::fs::create_dir_all(src.join("ui")).unwrap();
    std::fs::write(src.join(MANIFEST), manifest("zipped")).unwrap();
    std::fs::write(src.join("ui/index.js"), "export function mount() {}").unwrap();
    pack(&src, &exts.join("zipped.zip")).unwrap();
    // A zip that is not one, and a second with an id taken.
    std::fs::write(exts.join("broken.zip"), b"nope").unwrap();
    std::fs::copy(exts.join("zipped.zip"), exts.join("zz-again.zip")).unwrap();
    // Neither: ignored.
    std::fs::write(exts.join("notes.txt"), b"").unwrap();
    // One whose texts are not in all the app's languages.
    let no_ja = exts.join("no-ja");
    std::fs::create_dir_all(no_ja.join("ui")).unwrap();
    let m = manifest("no-ja").replace(r#""ja":{"n":"Name ja","t":"Page ja"},"#, "");
    std::fs::write(no_ja.join(MANIFEST), m).unwrap();

    let host = Host::load(
        &Folders {
            extensions: &exts,
            unpack: &unpack,
            data: &data,
        },
        "0.0.0",
        &langs(),
        &[],
        &Order::default(),
    );
    let list = host.list();
    let by = |id: &str| {
        list.iter()
            .find(|i| i.id == id)
            .unwrap_or_else(|| panic!("{id} in {list:?}"))
    };
    assert_eq!(list.len(), 5);
    assert_eq!(by("folder").error, None);
    assert_eq!(by("folder").name, "n");
    assert_eq!(by("folder").locales["en"]["n"], "Name");
    assert_eq!(by("no-ja").error.as_deref(), Some("locales: no ja"));
    assert!(host.ui_dir("no-ja").is_none());
    assert_eq!(by("zipped").error, None);
    assert!(
        by("broken.zip")
            .error
            .as_deref()
            .unwrap()
            .contains("not a zip")
    );
    assert!(
        by("zz-again.zip")
            .error
            .as_deref()
            .unwrap()
            .contains("already")
    );
    assert_eq!(host.ui_dir("folder").unwrap(), folder);
    let dir = host.ui_dir("zipped").unwrap();
    assert_eq!(dir, unpack.join("zipped"));
    assert_eq!(ui_file(&dir, "ui/index.js").unwrap().1, "text/javascript");
    assert!(ui_file(&dir, "../zipped/ui/index.js").is_none());
    assert!(ui_file(&dir, "manifest.json").is_some());
    assert_eq!(host.ui_dirs().len(), 2);
    // Without backends, nothing is wanted.
    assert!(!host.wants_raw(1));
}

#[test]
fn a_zip_reaching_outside_its_folder_is_refused() {
    let root = tmp("slip");
    let exts = root.join("extensions");
    std::fs::create_dir_all(&exts).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(exts.join("evil.zip")).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    zip.start_file(MANIFEST, o).unwrap();
    std::io::Write::write_all(&mut zip, manifest("evil").as_bytes()).unwrap();
    zip.start_file("../../outside.txt", o).unwrap();
    std::io::Write::write_all(&mut zip, b"x").unwrap();
    zip.finish().unwrap();
    let host = Host::load(
        &Folders {
            extensions: &exts,
            unpack: &root.join("unpack"),
            data: &root.join("data"),
        },
        "0",
        &langs(),
        &[],
        &Order::default(),
    );
    assert!(host.list()[0].error.as_deref().unwrap().contains("outside"));
    assert!(!root.join("outside.txt").exists());
}

/// Zips unpacked inside the extensions folder would come back as folders (and clear one of the same id): refused.
#[test]
fn zips_are_not_unpacked_inside_the_extensions_folder() {
    let root = tmp("inside");
    let exts = root.join("extensions");
    let src = root.join("src");
    std::fs::create_dir_all(src.join("ui")).unwrap();
    std::fs::write(src.join(MANIFEST), manifest("zipped")).unwrap();
    std::fs::write(src.join("ui/index.js"), "").unwrap();
    std::fs::create_dir_all(&exts).unwrap();
    pack(&src, &exts.join("zipped.zip")).unwrap();
    // A folder extension with the id the zip would unpack to.
    let mine = exts.join("zipped");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(mine.join("mine.txt"), "keep").unwrap();
    let host = Host::load(
        &Folders {
            extensions: &exts,
            unpack: &exts,
            data: &root.join("data"),
        },
        "0",
        &langs(),
        &[],
        &Order::default(),
    );
    let z = host
        .list()
        .into_iter()
        .find(|i| i.source.ends_with("zipped.zip"))
        .unwrap();
    assert!(
        z.error
            .as_deref()
            .unwrap()
            .contains("inside the extensions folder"),
        "{z:?}"
    );
    assert_eq!(
        std::fs::read_to_string(mine.join("mine.txt")).unwrap(),
        "keep"
    );
}
