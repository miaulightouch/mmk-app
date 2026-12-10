//! Finding, unpacking and loading extensions: MMK's side.
//!
//! [`Host::load`] looks in the extensions folder for `*.zip` files and folders holding a `manifest.json`. A zip
//! is unpacked into a folder of its own under the unpack folder first (each start, so a new zip replaces the
//! old); a folder is used where it is (handy while writing one). An extension that cannot be loaded is listed
//! with the reason, and not used.
//!
//! While capturing, MMK hands the host each fact ([`Host::event`]) and each game message an extension asked
//! for ([`Host::process`]); the host keeps them per extension until [`Host::flush`], which feeds each backend what it
//! got and returns what they publish.

use crate::abi::{self, Buf};
use crate::proto::{
    Call, CallReply, HookKind, Init, Input, Item, Output, RawMessage, Registration, item,
};
use mmk_proto::v1::{self, event::Kind};
use prost::Message;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "manifest.json";

/// The texts an extension shows, by language (as the app names its languages: `zh-TW`, `ja`, `en`), then by key.
/// What it shows anywhere in MMK (its name and description, its pages' titles, its hooks' names and descriptions)
/// is a key of these, never the text itself; its page gets them too (as the app's own texts are keys of the app's).
pub type Texts = BTreeMap<String, BTreeMap<String, String>>;

/// An extension's `manifest.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Lower-case letters, digits and `-`: names its folders, and its page's address.
    pub id: String,
    pub name: String,
    pub version: String,
    // shortcut-ok(F24): an extension's author writes the manifest; leaving the description out is allowed, not an old file.
    #[serde(default)]
    pub description: String,
    /// The ABI version its backend was built for ([`abi::VERSION`]): given exactly when there is a backend.
    pub abi: Option<u32>,
    /// The core contract's major version it was written for (mmk-proto `CONTRACT_MAJOR`).
    pub contract: u32,
    /// The backend library's name; none for an extension with a page only.
    pub backend: Option<String>,
    pub ui: Option<Ui>,
    /// The texts of `name`, `description`, the pages' titles and the hooks' names and descriptions, which are keys
    /// of these: every language the same keys.
    pub locales: Texts,
}

/// An extension's page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ExtensionUi"))]
#[serde(rename_all = "camelCase")]
pub struct Ui {
    /// The page's entry file.
    pub entry: String,
    /// The pages it has, each an entry in MMK's menu.
    pub pages: Vec<Page>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ExtensionPage"))]
pub struct Page {
    pub id: String,
    pub title: String,
}

/// The fact kinds an extension can ask for, as named in a manifest.
pub const EVENT_KINDS: &[&str] = &[
    "status",
    "zone",
    "actor",
    "id_changed",
    "hit",
    "hit_corrected",
    "cast",
    "effect",
    "effect_end",
    "skill_grades",
    "raw_packet",
    "joined",
    "self_named",
    "missions",
    "records",
    "capture_ended",
    "guild_chat",
    "character",
    "positions",
    "party_members",
    "map_object",
    "map_object_gone",
    "position_gone",
    "place_seen",
    "core_reset",
];

/// A fact's kind, as named in a manifest. A kind added to mmk.proto has to be named here (and in
/// [`EVENT_KINDS`]).
pub fn kind_name(k: &Kind) -> &'static str {
    match k {
        Kind::Status(_) => "status",
        Kind::Zone(_) => "zone",
        Kind::Actor(_) => "actor",
        Kind::IdChanged(_) => "id_changed",
        Kind::Hit(_) => "hit",
        Kind::HitCorrected(_) => "hit_corrected",
        Kind::Cast(_) => "cast",
        Kind::Effect(_) => "effect",
        Kind::EffectEnd(_) => "effect_end",
        Kind::SkillGrades(_) => "skill_grades",
        Kind::RawPacket(_) => "raw_packet",
        Kind::Joined(_) => "joined",
        Kind::SelfNamed(_) => "self_named",
        Kind::Missions(_) => "missions",
        Kind::Records(_) => "records",
        Kind::CaptureEnded(_) => "capture_ended",
        Kind::GuildChat(_) => "guild_chat",
        Kind::Character(_) => "character",
        Kind::Positions(_) => "positions",
        Kind::PartyRoster(_) => "party_members",
        Kind::MapObject(_) => "map_object",
        Kind::MapObjectGone(_) => "map_object_gone",
        Kind::PositionGone(_) => "position_gone",
        Kind::PlaceSeen(_) => "place_seen",
        Kind::CoreReset(_) => "core_reset",
        // Whose game it is: the app's alone, never given to an extension (so not in EVENT_KINDS).
        Kind::SelfIdentity(_) => "self_identity",
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Manifest {
    pub fn parse(json: &[u8]) -> Result<Manifest, String> {
        let m: Manifest = serde_json::from_slice(json).map_err(|e| format!("{MANIFEST}: {e}"))?;
        m.check()?;
        Ok(m)
    }

    fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err(format!(
                "id {:?}: only lower-case letters, digits and -",
                self.id
            ));
        }
        if self.contract != mmk_proto::CONTRACT_MAJOR {
            return Err(format!(
                "written for core contract {}, MMK has {}",
                self.contract,
                mmk_proto::CONTRACT_MAJOR
            ));
        }
        match (&self.backend, self.abi) {
            (Some(_), None) => return Err("a backend without the ABI it was built for".into()),
            (None, Some(_)) => return Err("an ABI without a backend".into()),
            (Some(_), Some(v)) if v != abi::VERSION => {
                return Err(format!(
                    "backend built for ABI {v}, MMK has {}",
                    abi::VERSION
                ));
            }
            _ => {}
        }
        if let Some(ui) = &self.ui {
            if safe_path(&ui.entry).is_none() {
                return Err(format!("ui.entry {:?}", ui.entry));
            }
            if let Some(p) = ui.pages.iter().find(|p| !valid_id(&p.id)) {
                return Err(format!(
                    "page id {:?}: only lower-case letters, digits and -",
                    p.id
                ));
            }
        }
        if self.backend.is_none() && self.ui.is_none() {
            return Err("neither a backend nor a ui".into());
        }
        let (first, table) = self
            .locales
            .first_key_value()
            .ok_or("locales: none (what it shows is a key of its texts)")?;
        for (lang, t) in &self.locales {
            if let Some(k) = t.keys().find(|k| !table.contains_key(*k)) {
                return Err(format!("locales: {k:?} is in {lang} and not in {first}"));
            }
            if let Some(k) = table.keys().find(|k| !t.contains_key(*k)) {
                return Err(format!("locales: {k:?} is in {first} and not in {lang}"));
            }
        }
        let shown = [self.name.as_str(), self.description.as_str()]
            .into_iter()
            .chain(
                self.ui
                    .iter()
                    .flat_map(|u| u.pages.iter().map(|p| p.title.as_str())),
            );
        texts_have(&self.locales, shown)
    }

    /// Its texts are in each of `languages` (the app's).
    fn speaks(&self, languages: &[String]) -> Result<(), String> {
        match languages.iter().find(|l| !self.locales.contains_key(*l)) {
            Some(l) => Err(format!("locales: no {l}")),
            None => Ok(()),
        }
    }
}

/// Each of `keys` that is not empty (a description may be left out) is a key of `texts` ([`Manifest::check`] has
/// made sure every language has the same keys).
fn texts_have<'a>(texts: &Texts, keys: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let Some(table) = texts.values().next() else {
        return Err("locales: none".into());
    };
    match keys
        .into_iter()
        .find(|k| !k.is_empty() && !table.contains_key(*k))
    {
        Some(k) => Err(format!("{k:?}: not a key of its locales")),
        None => Ok(()),
    }
}

/// `rel` as a path inside a folder: no `..`, no root, no drive.
fn safe_path(rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    let ok = !rel.is_empty()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    ok.then(|| p.to_path_buf())
}

/// What the settings and the menu show of an extension.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ExtensionInfo"))]
#[serde(rename_all = "camelCase")]
pub struct Info {
    /// Its id, or for one that could not be read, its file's name.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// Where it was found.
    pub source: String,
    pub ui: Option<Ui>,
    /// Turned on in the settings (one turned off is listed, not loaded).
    pub enabled: bool,
    /// Its backend's hooks, as it registered them.
    pub hooks: Vec<HookInfo>,
    /// Why it is not in use.
    pub error: Option<String>,
    /// Its texts ([`Manifest::locales`]): `name`, `description`, the pages' titles and the hooks' names and
    /// descriptions are keys of these. Empty for one that could not be read, whose `name` is its file's name.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, Record<string, string>>"))]
    pub locales: Texts,
}

/// A hook, as the settings show it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HookInfo {
    /// `<extension id>/<hook id>`: how [`Order`] names it.
    pub key: String,
    /// `listen`, `preprocessor` or `middleware`.
    #[cfg_attr(feature = "ts", ts(type = "'listen' | 'preprocessor' | 'middleware'"))]
    pub kind: String,
    pub name: String,
    pub description: String,
}

/// The order preprocessors and middleware run in, by [`HookInfo::key`]: those listed first, in that order; the
/// others after, in load order (extensions by file name, each's hooks as registered). A key no hook has is
/// passed over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "HookOrder"))]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub preprocessor: Vec<String>,
    pub middleware: Vec<String>,
}

/// Something an extension's backend published for its page.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    pub ext: String,
    pub topic: String,
    pub json: String,
}

struct Backend {
    // Kept loaded while the functions below are used.
    _lib: libloading::Library,
    ext: *mut c_void,
    feed: abi::FeedFn,
    call: abi::CallFn,
    free: abi::FreeFn,
    drop: abi::DropFn,
}

// The backend is only ever called from one thread at a time (the host is behind MMK's lock); the ABI says a
// backend has to allow that.
unsafe impl Send for Backend {}

impl Drop for Backend {
    fn drop(&mut self) {
        unsafe { (self.drop)(self.ext) };
    }
}

impl Backend {
    /// The backend started, and what it registered.
    unsafe fn load(path: &Path, init: &Init) -> Result<(Backend, Registration), String> {
        unsafe {
            let lib = libloading::Library::new(path)
                .map_err(|e| format!("loading {}: {e}", path.display()))?;
            let sym = |name: &[u8]| String::from_utf8_lossy(&name[..name.len() - 1]).into_owned();
            let version: abi::AbiFn = *lib
                .get::<abi::AbiFn>(abi::SYM_ABI)
                .map_err(|_| format!("no {}", sym(abi::SYM_ABI)))?;
            let v = version();
            if v != abi::VERSION {
                return Err(format!("backend has ABI {v}, MMK has {}", abi::VERSION));
            }
            let new: abi::NewFn = *lib
                .get(abi::SYM_NEW)
                .map_err(|_| format!("no {}", sym(abi::SYM_NEW)))?;
            let feed: abi::FeedFn = *lib
                .get(abi::SYM_FEED)
                .map_err(|_| format!("no {}", sym(abi::SYM_FEED)))?;
            let call: abi::CallFn = *lib
                .get(abi::SYM_CALL)
                .map_err(|_| format!("no {}", sym(abi::SYM_CALL)))?;
            let free: abi::FreeFn = *lib
                .get(abi::SYM_FREE)
                .map_err(|_| format!("no {}", sym(abi::SYM_FREE)))?;
            let drop: abi::DropFn = *lib
                .get(abi::SYM_DROP)
                .map_err(|_| format!("no {}", sym(abi::SYM_DROP)))?;
            let bytes = init.encode_to_vec();
            let mut out = Buf::EMPTY;
            let ext = new(bytes.as_ptr(), bytes.len(), &mut out);
            let bytes = out.as_slice().to_vec();
            free(out);
            if ext.is_null() {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                return Err(if text.is_empty() {
                    "the backend did not start".into()
                } else {
                    text
                });
            }
            let b = Backend {
                _lib: lib,
                ext,
                feed,
                call,
                free,
                drop,
            };
            let reg =
                Registration::decode(&bytes[..]).map_err(|e| format!("bad Registration: {e}"))?;
            Ok((b, reg))
        }
    }

    /// Call `f` (feed or call) with `msg`: Ok(answer bytes), or Err((reason, panicked)).
    fn invoke(&mut self, f: abi::FeedFn, msg: &[u8]) -> Result<Vec<u8>, (String, bool)> {
        let mut out = Buf::EMPTY;
        let code = unsafe { f(self.ext, msg.as_ptr(), msg.len(), &mut out) };
        let bytes = unsafe { out.as_slice() }.to_vec();
        unsafe { (self.free)(out) };
        match code {
            abi::OK => Ok(bytes),
            c => Err((
                String::from_utf8_lossy(&bytes).into_owned(),
                c == abi::PANICKED,
            )),
        }
    }
}

struct Loaded {
    info: Info,
    /// Where its files are (the unpacked folder for a zip).
    dir: PathBuf,
    backend: Option<Backend>,
}

impl Loaded {
    fn fail(&mut self, e: String) {
        self.backend = None;
        self.info.error = Some(e);
    }

    fn broken(file_name: String, source: String, e: String) -> Loaded {
        Loaded {
            info: Info {
                id: file_name.clone(),
                name: file_name,
                version: String::new(),
                description: String::new(),
                source,
                ui: None,
                enabled: true,
                hooks: vec![],
                error: Some(e),
                locales: Texts::new(),
            },
            dir: PathBuf::new(),
            backend: None,
        }
    }
}

/// One hook a backend registered.
struct HookRef {
    /// Its extension (index).
    ext: usize,
    /// As registered, and `<extension id>/<id>`.
    id: String,
    key: String,
    /// Where it was loaded: the order it runs in when [`Order`] does not name it.
    loaded: usize,
    kind: HookKind,
    events: HashSet<&'static str>,
    opcodes: HashSet<u32>,
    /// Listen: what it got since the last flush.
    pending: Vec<Item>,
}

impl HookRef {
    fn wants(&self, e: &v1::Event) -> bool {
        e.kind
            .as_ref()
            .is_some_and(|k| self.events.contains(kind_name(k)))
    }
}

/// The extensions loaded.
#[derive(Default)]
pub struct Host {
    exts: Vec<Loaded>,
    /// Every hook registered, by kind, in the order they run: extensions in the order they were loaded, each's
    /// hooks in the order it registered them.
    listen: Vec<HookRef>,
    preprocessors: Vec<HookRef>,
    middleware: Vec<HookRef>,
    /// Opcodes some hook gets whole (listen or middleware), and some preprocessor rewrites.
    raw: HashSet<u32>,
    pre: HashSet<u32>,
    /// Published while preprocessing or as middleware, given out at the next flush.
    published: Vec<Published>,
}

/// Where extensions are and where they go.
pub struct Folders<'a> {
    /// Where the user puts them.
    pub extensions: &'a Path,
    /// Where zips are unpacked (each into `<id>/`); its contents are replaced. Not inside `extensions`, where an
    /// unpacked folder would be loaded again as a folder extension (and one of the user's cleared).
    pub unpack: &'a Path,
    /// Where each gets a folder of its own to keep things in (`<id>/`).
    pub data: &'a Path,
}

/// A Registration, checked: its hooks (without their extension), and what the settings show of them.
fn registered(r: &Registration) -> Result<Vec<(HookRef, HookInfo)>, String> {
    let mut ids = HashSet::new();
    let mut out = vec![];
    for h in &r.hooks {
        if h.id.is_empty() || !ids.insert(h.id.as_str()) {
            return Err(format!("hook {:?}: an id of its own needed", h.id));
        }
        let kind = HookKind::try_from(h.kind)
            .map_err(|_| format!("hook {:?}: no kind {}", h.id, h.kind))?;
        let mut events = HashSet::new();
        for k in &h.events {
            events.insert(
                *EVENT_KINDS
                    .iter()
                    .find(|n| **n == k)
                    .ok_or_else(|| format!("hook {:?}: no fact kind {k:?}", h.id))?,
            );
        }
        if h.name.is_empty() {
            return Err(format!(
                "hook {:?}: a name needed (a key of its locales)",
                h.id
            ));
        }
        if kind == HookKind::Preprocessor && !events.is_empty() {
            return Err(format!(
                "hook {:?}: a preprocessor gets game messages only",
                h.id
            ));
        }
        let info = HookInfo {
            key: String::new(),
            kind: kind_label(kind).into(),
            name: h.name.clone(),
            description: h.description.clone(),
        };
        let r = HookRef {
            ext: 0,
            id: h.id.clone(),
            key: String::new(),
            loaded: 0,
            kind,
            events,
            opcodes: h.raw_opcodes.iter().copied().collect(),
            pending: vec![],
        };
        out.push((r, info));
    }
    Ok(out)
}

fn kind_label(k: HookKind) -> &'static str {
    match k {
        HookKind::Listen => "listen",
        HookKind::Preprocessor => "preprocessor",
        HookKind::Middleware => "middleware",
    }
}

impl Host {
    /// No extensions.
    pub fn none() -> Host {
        Host::default()
    }

    /// Load every extension in `f.extensions` (none if it does not exist) but those `off` names (by id: listed,
    /// not loaded), preprocessors and middleware in `order`. One whose texts are not in each of `languages` (the
    /// app's) is listed and not used.
    pub fn load(
        f: &Folders,
        app_version: &str,
        languages: &[String],
        off: &[String],
        order: &Order,
    ) -> Host {
        let mut host = Host::default();
        let Ok(rd) = std::fs::read_dir(f.extensions) else {
            return host;
        };
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        let mut ids = HashSet::new();
        // Compared as the system has them, in case of links or `..`.
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let unpack_inside =
            real(f.unpack).starts_with(real(f.extensions)) || f.unpack.starts_with(f.extensions);
        for path in paths {
            let is_zip = path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("zip"));
            if !is_zip && !path.join(MANIFEST).is_file() {
                continue;
            }
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let source = path.display().to_string();
            let read = if is_zip && unpack_inside {
                Err(format!(
                    "not unpacked: the unpack folder {} is inside the extensions folder",
                    f.unpack.display()
                ))
            } else if is_zip {
                unpack(&path, f.unpack)
            } else {
                read_dir_manifest(&path)
            };
            let (manifest, dir) = match read {
                Ok(x) => x,
                Err(e) => {
                    host.exts.push(Loaded::broken(file_name, source, e));
                    continue;
                }
            };
            if !ids.insert(manifest.id.clone()) {
                host.exts.push(Loaded::broken(
                    file_name,
                    source,
                    format!("another extension already has id {}", manifest.id),
                ));
                continue;
            }
            let mut l = Loaded {
                info: Info {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    description: manifest.description.clone(),
                    source,
                    ui: manifest.ui.clone(),
                    enabled: !off.contains(&manifest.id),
                    hooks: vec![],
                    error: manifest.speaks(languages).err(),
                    locales: manifest.locales.clone(),
                },
                dir: dir.clone(),
                backend: None,
            };
            let i = host.exts.len();
            if !l.info.enabled || l.info.error.is_some() {
                host.exts.push(l);
                continue;
            }
            if let Some(name) = &manifest.backend {
                let data_dir = f.data.join(&manifest.id);
                let _ = std::fs::create_dir_all(&data_dir);
                let init = Init {
                    id: manifest.id.clone(),
                    data_dir: data_dir.display().to_string(),
                    contract_major: mmk_proto::CONTRACT_MAJOR,
                    contract_minor: mmk_proto::CONTRACT_MINOR,
                    app_version: app_version.into(),
                };
                let started = match safe_path(name).filter(|p| p.components().count() == 1) {
                    None => Err(format!("backend {name:?}: a file name only")),
                    Some(_) => unsafe {
                        Backend::load(&dir.join(libloading::library_filename(name)), &init)
                    }
                    .and_then(|(b, reg)| registered(&reg).map(|h| (b, h)))
                    .and_then(|(b, hooks)| {
                        let shown = hooks
                            .iter()
                            .flat_map(|(_, i)| [i.name.as_str(), i.description.as_str()]);
                        texts_have(&manifest.locales, shown).map(|()| (b, hooks))
                    }),
                };
                match started {
                    Ok((b, hooks)) => {
                        l.backend = Some(b);
                        for (mut h, mut info) in hooks {
                            h.ext = i;
                            h.key = format!("{}/{}", manifest.id, h.id);
                            h.loaded = host.listen.len()
                                + host.preprocessors.len()
                                + host.middleware.len();
                            info.key = h.key.clone();
                            l.info.hooks.push(info);
                            match h.kind {
                                HookKind::Listen => {
                                    host.raw.extend(&h.opcodes);
                                    host.listen.push(h);
                                }
                                HookKind::Preprocessor => {
                                    host.pre.extend(&h.opcodes);
                                    host.preprocessors.push(h);
                                }
                                HookKind::Middleware => {
                                    host.raw.extend(&h.opcodes);
                                    host.middleware.push(h);
                                }
                            }
                        }
                    }
                    Err(e) => l.info.error = Some(e),
                }
            }
            host.exts.push(l);
        }
        host.set_order(order);
        host
    }

    /// Run preprocessors and middleware in `order` from now on.
    pub fn set_order(&mut self, order: &Order) {
        fn sort(hooks: &mut [HookRef], keys: &[String]) {
            let at = |h: &HookRef| keys.iter().position(|k| *k == h.key).unwrap_or(usize::MAX);
            hooks.sort_by_key(|h| (at(h), h.loaded));
        }
        sort(&mut self.preprocessors, &order.preprocessor);
        sort(&mut self.middleware, &order.middleware);
    }

    /// The preprocessors and middleware, by key, in the order they run.
    pub fn order(&self) -> Order {
        let keys = |hooks: &[HookRef]| hooks.iter().map(|h| h.key.clone()).collect();
        Order {
            preprocessor: keys(&self.preprocessors),
            middleware: keys(&self.middleware),
        }
    }

    /// The extensions found, loaded or not.
    pub fn list(&self) -> Vec<Info> {
        self.exts.iter().map(|l| l.info.clone()).collect()
    }

    /// Some preprocessor rewrites game messages of this kind before the core reads them.
    pub fn rewrites(&self, opcode: u32) -> bool {
        self.pre.contains(&opcode)
    }

    /// A game message of a kind [`Host::rewrites`], through the preprocessors that get its kind, in order (each
    /// message one passes on goes on to the next): the messages the core is to read in place of it, as
    /// (opcode, body). One that fails passes on what it was given.
    pub fn rewrite_message(
        &mut self,
        t: f64,
        flow: v1::Flow,
        opcode: u32,
        body: Option<&[u8]>,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut msgs = vec![RawMessage {
            t,
            flow: Some(flow),
            opcode,
            body: body.map(<[u8]>::to_vec).unwrap_or_default(),
            unreadable: body.is_none(),
        }];
        for h in &self.preprocessors {
            let l = &mut self.exts[h.ext];
            if l.backend.is_none() || !msgs.iter().any(|m| h.opcodes.contains(&m.opcode)) {
                continue;
            }
            let mut out = Vec::with_capacity(msgs.len());
            for m in msgs {
                if !h.opcodes.contains(&m.opcode) {
                    out.push(m);
                    continue;
                }
                let input = Input {
                    items: vec![Item {
                        kind: Some(item::Kind::Raw(m.clone())),
                    }],
                    kind: HookKind::Preprocessor as i32,
                    hook: h.id.clone(),
                };
                match call_backend(l, &input.encode_to_vec(), &mut self.published) {
                    Some(o) => out.extend(o.messages.into_iter().map(|mut n| {
                        n.unreadable = false;
                        n
                    })),
                    None => out.push(m),
                }
            }
            msgs = out;
        }
        // One the core could not decompress and no preprocessor replaced stays unreadable: nothing to read.
        msgs.into_iter()
            .filter(|m| !m.unreadable)
            .map(|m| (m.opcode, m.body))
            .collect()
    }

    /// The kinds of game message some preprocessor rewrites (for the core's `SetOptions.rewrite`), in order.
    pub fn rewritten_kinds(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.pre.iter().copied().collect();
        v.sort_unstable();
        v
    }

    /// The kinds of game message some hook gets whole (for the core's `SetOptions.raw`), in order.
    pub fn raw_kinds(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.raw.iter().copied().collect();
        v.sort_unstable();
        v
    }

    /// Some hook gets game messages of this kind whole.
    pub fn wants_raw(&self, opcode: u32) -> bool {
        self.raw.contains(&opcode)
    }

    /// One game message and the facts the core read from it (`evs`, in order; `raw` only when
    /// [`Host::wants_raw`] its opcode, `body` None if it would not decompress), or facts that come from no message
    /// (`raw` None).
    ///
    /// Each middleware hook, in order, gets in one call the message (first, if of a kind it registered) and those
    /// of the facts of the kinds it registered: what it passes on replaces them, where the first of them was (at
    /// the end if none); the other facts stay where they are; the next hook gets the result. One that fails
    /// leaves them as they were. Listen hooks get the message at the next flush, and the facts after MMK counted
    /// them ([`Host::event`]).
    pub fn process(
        &mut self,
        raw: Option<(f64, v1::Flow, u32, Option<&[u8]>)>,
        evs: &mut Vec<v1::Event>,
    ) {
        let raw = raw.and_then(|(t, flow, opcode, body)| {
            self.wants_raw(opcode).then(|| RawMessage {
                t,
                flow: Some(flow),
                opcode,
                body: body.map(<[u8]>::to_vec).unwrap_or_default(),
                unreadable: body.is_none(),
            })
        });
        if let Some(m) = &raw {
            for h in &mut self.listen {
                if h.opcodes.contains(&m.opcode) && self.exts[h.ext].backend.is_some() {
                    h.pending.push(Item {
                        kind: Some(item::Kind::Raw(m.clone())),
                    });
                }
            }
        }
        if raw.is_none() && evs.is_empty() {
            return;
        }
        for h in &self.middleware {
            let l = &mut self.exts[h.ext];
            if l.backend.is_none() {
                continue;
            }
            let gets_raw = raw.as_ref().filter(|m| h.opcodes.contains(&m.opcode));
            let at = evs.iter().position(|e| h.wants(e));
            if at.is_none() && gets_raw.is_none() {
                continue;
            }
            let mut items = vec![];
            if let Some(m) = gets_raw {
                items.push(Item {
                    kind: Some(item::Kind::Raw(m.clone())),
                });
            }
            let (taken, kept): (Vec<v1::Event>, Vec<v1::Event>) =
                std::mem::take(evs).into_iter().partition(|e| h.wants(e));
            items.extend(taken.iter().map(|e| Item {
                kind: Some(item::Kind::Event(e.clone())),
            }));
            let input = Input {
                items,
                kind: HookKind::Middleware as i32,
                hook: h.id.clone(),
            };
            let passed = call_backend(l, &input.encode_to_vec(), &mut self.published)
                .map(|o| o.events)
                .unwrap_or(taken);
            let at = at.unwrap_or(kept.len());
            let mut out = kept;
            let tail = out.split_off(at.min(out.len()));
            out.extend(passed);
            out.extend(tail);
            *evs = out;
        }
    }

    /// A fact MMK counted, for the listen hooks that registered its kind.
    pub fn event(&mut self, e: &v1::Event) {
        for h in &mut self.listen {
            if h.wants(e) && self.exts[h.ext].backend.is_some() {
                h.pending.push(Item {
                    kind: Some(item::Kind::Event(e.clone())),
                });
            }
        }
    }

    /// Feed each listen hook what it got since the last flush; what all hooks published since, in order. A backend
    /// that fails is listed with the reason; one that panicked is not used any more.
    pub fn flush(&mut self) -> Vec<Published> {
        for h in &mut self.listen {
            if h.pending.is_empty() {
                continue;
            }
            let items = std::mem::take(&mut h.pending);
            let l = &mut self.exts[h.ext];
            if l.backend.is_none() {
                continue;
            }
            let input = Input {
                items,
                kind: HookKind::Listen as i32,
                hook: h.id.clone(),
            };
            call_backend(l, &input.encode_to_vec(), &mut self.published);
        }
        std::mem::take(&mut self.published)
    }

    pub fn call(&mut self, id: &str, method: &str, json: &str) -> Result<String, String> {
        let l = self
            .exts
            .iter_mut()
            .find(|l| l.info.id == id)
            .ok_or_else(|| format!("no extension {id}"))?;
        let b = l
            .backend
            .as_mut()
            .ok_or_else(|| format!("{id} has no backend running"))?;
        let msg = Call {
            method: method.into(),
            json: json.into(),
        }
        .encode_to_vec();
        let f = b.call;
        match b.invoke(f, &msg) {
            Ok(bytes) => CallReply::decode(&bytes[..])
                .map(|r| r.json)
                .map_err(|e| format!("bad CallReply: {e}")),
            Err((e, true)) => {
                l.fail(format!("panicked: {e}"));
                Err(e)
            }
            Err((e, false)) => Err(e),
        }
    }

    /// Where extension `id`'s files are, for serving its page; None if it has no page or is not in use.
    pub fn ui_dir(&self, id: &str) -> Option<PathBuf> {
        self.exts
            .iter()
            .find(|l| {
                l.info.id == id && l.info.ui.is_some() && l.info.enabled && l.info.error.is_none()
            })
            .map(|l| l.dir.clone())
    }

    /// The folders of the extensions with a page, by id (for serving them without the host).
    pub fn ui_dirs(&self) -> HashMap<String, PathBuf> {
        self.exts
            .iter()
            .filter(|l| l.info.ui.is_some() && l.info.enabled && l.info.error.is_none())
            .map(|l| (l.info.id.clone(), l.dir.clone()))
            .collect()
    }
}

/// `input` to `l`'s backend: its Output (what it publishes taken into `published`), or None if it failed (listed
/// with the reason; a panic ends the extension).
fn call_backend(l: &mut Loaded, input: &[u8], published: &mut Vec<Published>) -> Option<Output> {
    let b = l.backend.as_mut()?;
    let f = b.feed;
    match b.invoke(f, input) {
        Ok(bytes) => {
            match Output::decode(&bytes[..]) {
                Ok(mut o) => {
                    published.extend(std::mem::take(&mut o.publish).into_iter().map(|p| {
                        Published {
                            ext: l.info.id.clone(),
                            topic: p.topic,
                            json: p.json,
                        }
                    }));
                    Some(o)
                }
                Err(e) => {
                    l.info.error = Some(format!("bad Output: {e}"));
                    None
                }
            }
        }
        Err((e, true)) => {
            l.fail(format!("panicked: {e}"));
            None
        }
        Err((e, false)) => {
            l.info.error = Some(e);
            None
        }
    }
}

/// A file of an extension's page: `rel` inside `dir`, if it is there and inside. With its MIME type.
pub fn ui_file(dir: &Path, rel: &str) -> Option<(Vec<u8>, &'static str)> {
    let p = dir.join(safe_path(rel)?);
    let bytes = std::fs::read(&p).ok()?;
    Some((bytes, mime(rel)))
}

fn mime(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .map(|x| x.to_ascii_lowercase())
        .as_deref()
    {
        Some("js" | "mjs") => "text/javascript",
        Some("css") => "text/css",
        Some("json") => "application/json",
        Some("html") => "text/html",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn read_dir_manifest(dir: &Path) -> Result<(Manifest, PathBuf), String> {
    let bytes = std::fs::read(dir.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
    Ok((Manifest::parse(&bytes)?, dir.to_path_buf()))
}

/// The manifest at the top of a zip, read without unpacking it.
pub fn zip_manifest(zip: impl Read + std::io::Seek) -> Result<Manifest, String> {
    let mut zip = zip::ZipArchive::new(zip).map_err(|e| format!("not a zip: {e}"))?;
    let mut m = zip
        .by_name(MANIFEST)
        .map_err(|_| format!("no {MANIFEST} at the top of the zip"))?;
    let mut b = vec![];
    m.read_to_end(&mut b).map_err(|e| e.to_string())?;
    Manifest::parse(&b)
}

/// Unpack zip `path` into `<root>/<id>/` (emptied first).
fn unpack(path: &Path, root: &Path) -> Result<(Manifest, PathBuf), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a zip: {e}"))?;
    let manifest = {
        let mut m = zip
            .by_name(MANIFEST)
            .map_err(|_| format!("no {MANIFEST} at the top of the zip"))?;
        let mut b = vec![];
        m.read_to_end(&mut b).map_err(|e| e.to_string())?;
        Manifest::parse(&b)?
    };
    let dir = root.join(&manifest.id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("clearing {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(format!("{} points outside the zip's folder", entry.name()));
        };
        let to = dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok((manifest, dir))
}

/// Pack folder `dir` (with its manifest.json at the top) into zip `to`; the manifest is checked first.
pub fn pack(dir: &Path, to: &Path) -> Result<Manifest, String> {
    let (manifest, _) = read_dir_manifest(dir)?;
    let file = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut stack = vec![dir.to_path_buf()];
    let mut files = vec![];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p)
            } else {
                files.push(p)
            }
        }
    }
    files.sort();
    for p in files {
        let rel = p.strip_prefix(dir).map_err(|e| e.to_string())?;
        let name = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        let mut f = std::fs::File::open(&p).map_err(|e| e.to_string())?;
        std::io::copy(&mut f, &mut zip).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(manifest)
}

#[cfg(test)]
mod tests;
