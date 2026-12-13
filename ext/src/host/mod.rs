//! The host: finds extensions (folders and zips), reads their manifests, loads their backends and feeds them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};

use libloading::Library;
use mmk_proto::v1;
use serde::{Deserialize, Serialize};

use crate::Message;
use crate::abi::{self, AbiFn, Buf, CallFn, DropFn, FeedFn, FreeFn, NewFn};
use crate::proto::{
    Call, CallReply, Hook, HookKind, Init, Input, Item, Output, Publish, RawMessage, Registration,
    item,
};

/// The manifest's file name.
pub const MANIFEST: &str = "manifest.json";

/// Texts by language, then by key.
pub type Texts = BTreeMap<String, BTreeMap<String, String>>;

/// The names of the facts a hook can ask for (`mmk.proto`'s `Event.kind`), without the app's own `self_identity`.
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
    "party_roster",
    "map_object",
    "map_object_gone",
    "position_gone",
    "place_seen",
    "core_reset",
];

/// The name of a fact's kind, as `mmk.proto` names it. Exhaustive: a new kind does not compile until named here.
pub fn kind_name(k: &v1::event::Kind) -> &'static str {
    use v1::event::Kind as K;
    match k {
        K::Status(_) => "status",
        K::Zone(_) => "zone",
        K::Actor(_) => "actor",
        K::IdChanged(_) => "id_changed",
        K::Hit(_) => "hit",
        K::HitCorrected(_) => "hit_corrected",
        K::Cast(_) => "cast",
        K::Effect(_) => "effect",
        K::EffectEnd(_) => "effect_end",
        K::SkillGrades(_) => "skill_grades",
        K::RawPacket(_) => "raw_packet",
        K::Joined(_) => "joined",
        K::SelfNamed(_) => "self_named",
        K::Missions(_) => "missions",
        K::Records(_) => "records",
        K::CaptureEnded(_) => "capture_ended",
        K::GuildChat(_) => "guild_chat",
        K::Character(_) => "character",
        K::SelfIdentity(_) => "self_identity",
        K::Positions(_) => "positions",
        K::PartyRoster(_) => "party_roster",
        K::MapObject(_) => "map_object",
        K::MapObjectGone(_) => "map_object_gone",
        K::PlaceSeen(_) => "place_seen",
        K::PositionGone(_) => "position_gone",
        K::CoreReset(_) => "core_reset",
    }
}

fn kind_label(k: HookKind) -> &'static str {
    match k {
        HookKind::Listen => "listen",
        HookKind::Preprocessor => "preprocessor",
        HookKind::Middleware => "middleware",
    }
}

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

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// `rel` as a path that stays inside the folder it is joined to: only plain names (textual check).
fn safe_path(rel: &str) -> Option<PathBuf> {
    if rel.is_empty()
        || !Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    Some(PathBuf::from(rel))
}

/// The first of `keys` (empty ones are skipped) that is not a key of the first language's texts.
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

impl Manifest {
    /// Reads and checks a `manifest.json`.
    pub fn parse(json: &[u8]) -> Result<Manifest, String> {
        let m: Manifest =
            serde_json::from_slice(json).map_err(|e| format!("manifest.json: {e}"))?;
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
        let Some((first, table)) = self.locales.iter().next() else {
            return Err("locales: none (what it shows is a key of its texts)".into());
        };
        for (lang, t) in &self.locales {
            if let Some(k) = t.keys().find(|k| !table.contains_key(*k)) {
                return Err(format!("locales: {k:?} is in {lang} and not in {first}"));
            }
            if let Some(k) = table.keys().find(|k| !t.contains_key(*k)) {
                return Err(format!("locales: {k:?} is in {first} and not in {lang}"));
            }
        }
        let titles = self
            .ui
            .iter()
            .flat_map(|u| u.pages.iter().map(|p| p.title.as_str()));
        texts_have(
            &self.locales,
            [self.name.as_str(), self.description.as_str()]
                .into_iter()
                .chain(titles),
        )
    }

    /// Whether `locales` has every language asked for: the first one missing is the error.
    fn speaks(&self, languages: &[String]) -> Result<(), String> {
        match languages.iter().find(|l| !self.locales.contains_key(*l)) {
            Some(l) => Err(format!("locales: no {l}")),
            None => Ok(()),
        }
    }
}

// ---- Files ----

fn read_dir_manifest(dir: &Path) -> Result<(Manifest, PathBuf), String> {
    let bytes = std::fs::read(dir.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
    Ok((Manifest::parse(&bytes)?, dir.to_path_buf()))
}

fn manifest_of<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<Manifest, String> {
    let mut f = z
        .by_name(MANIFEST)
        .map_err(|_| "no manifest.json at the top of the zip".to_string())?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Manifest::parse(&bytes)
}

/// The manifest at the top of a zip; nothing is unpacked.
pub fn zip_manifest(zip: impl Read + Seek) -> Result<Manifest, String> {
    let mut z = zip::ZipArchive::new(zip).map_err(|e| format!("not a zip: {e}"))?;
    manifest_of(&mut z)
}

/// Unpacks a zip into `<root>/<id>` (cleared first); gives its manifest and that folder.
fn unpack(path: &Path, root: &Path) -> Result<(Manifest, PathBuf), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| format!("not a zip: {e}"))?;
    let manifest = manifest_of(&mut z)?;
    let dir = root.join(&manifest.id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("clearing {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(format!("{} points outside the zip's folder", entry.name()));
        };
        let to = dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out =
                std::fs::File::create(&to).map_err(|e| format!("{}: {e}", to.display()))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("{}: {e}", to.display()))?;
        }
    }
    Ok((manifest, dir))
}

/// Packs the folder of an extension into a zip (the manifest is read first); gives the manifest.
pub fn pack(dir: &Path, to: &Path) -> Result<Manifest, String> {
    let (manifest, _) = read_dir_manifest(dir)?;
    let out = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut zw = zip::ZipWriter::new(out);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for p in &files {
        let rel = p.strip_prefix(dir).unwrap_or(p);
        let name = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        zw.start_file(name, opts).map_err(|e| e.to_string())?;
        let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
        std::io::copy(&mut f, &mut zw).map_err(|e| e.to_string())?;
    }
    zw.finish().map_err(|e| e.to_string())?;
    Ok(manifest)
}

fn mime(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase()
        .as_str()
    {
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "html" => "text/html",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// A file of an extension's page: its bytes and content type; none for a path that leaves the folder or a file
/// that cannot be read.
pub fn ui_file(dir: &Path, rel: &str) -> Option<(Vec<u8>, &'static str)> {
    let p = safe_path(rel)?;
    let bytes = std::fs::read(dir.join(p)).ok()?;
    Some((bytes, mime(rel)))
}

// ---- Backend ----

/// A loaded backend library and its instance. Field order matters: the library is unloaded after `drop` ran.
struct Backend {
    _lib: Library,
    ext: *mut c_void,
    feed: FeedFn,
    call: CallFn,
    free: FreeFn,
    drop: DropFn,
}

// SAFETY: the backend is only used by one thread at a time (the app keeps the host in a mutex).
unsafe impl Send for Backend {}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: `ext` is a non-null handle from `new`, dropped exactly once, here.
        unsafe { (self.drop)(self.ext) }
    }
}

fn symbol<T: Copy>(lib: &Library, name: &[u8]) -> Result<T, String> {
    // SAFETY: the type `T` is the ABI's signature of that symbol.
    unsafe { lib.get::<T>(name) }
        .map(|s| *s)
        .map_err(|_| format!("no {}", String::from_utf8_lossy(&name[..name.len() - 1])))
}

/// Copies what the backend wrote into `out`, then gives it back to the backend to free (always, also when empty).
fn take_out(free: FreeFn, out: Buf) -> Vec<u8> {
    // SAFETY: `out` was written by the backend (or is empty): `len` readable bytes at `ptr`.
    let bytes = unsafe { out.as_slice() }.to_vec();
    // SAFETY: the backend's own buffer, given back by value to its own `free`, once.
    unsafe { free(out) };
    bytes
}

impl Backend {
    /// Loads the library at `path`, starts the backend and reads its registration. Every failure unloads the
    /// library, and drops the instance if one was made.
    ///
    /// # Safety
    /// `path` is a library implementing the ABI of [`abi`]; loading it runs its initialisers.
    unsafe fn load(path: &Path, init: &Init) -> Result<(Backend, Registration), String> {
        // SAFETY: as the caller promises.
        let lib = unsafe { Library::new(path) }
            .map_err(|e| format!("loading {}: {e}", path.display()))?;
        let abi_fn: AbiFn = symbol(&lib, abi::SYM_ABI)?;
        // SAFETY: the symbol has the ABI's signature.
        let v = unsafe { abi_fn() };
        if v != abi::VERSION {
            return Err(format!("backend has ABI {v}, MMK has {}", abi::VERSION));
        }
        let new: NewFn = symbol(&lib, abi::SYM_NEW)?;
        let feed: FeedFn = symbol(&lib, abi::SYM_FEED)?;
        let call: CallFn = symbol(&lib, abi::SYM_CALL)?;
        let free: FreeFn = symbol(&lib, abi::SYM_FREE)?;
        let drop: DropFn = symbol(&lib, abi::SYM_DROP)?;
        let bytes = init.encode_to_vec();
        let mut out = Buf::EMPTY;
        // SAFETY: `bytes` is borrowed for the call; `out` is a valid place to write to.
        let ext = unsafe { new(bytes.as_ptr(), bytes.len(), &mut out) };
        let reply = take_out(free, out);
        if ext.is_null() {
            let text = String::from_utf8_lossy(&reply).into_owned();
            return Err(if text.is_empty() {
                "the backend did not start".into()
            } else {
                text
            });
        }
        // From here on the instance is dropped with the backend, on every path.
        let backend = Backend {
            _lib: lib,
            ext,
            feed,
            call,
            free,
            drop,
        };
        let reg =
            Registration::decode(reply.as_slice()).map_err(|e| format!("bad Registration: {e}"))?;
        Ok((backend, reg))
    }

    /// One `feed` or `call`: the bytes it answered, or (its text, whether it panicked).
    fn invoke(&self, f: FeedFn, msg: &[u8]) -> Result<Vec<u8>, (String, bool)> {
        let mut out = Buf::EMPTY;
        // SAFETY: `msg` is borrowed for the call; `ext` is a live handle; `out` is a valid place to write to.
        let code = unsafe { f(self.ext, msg.as_ptr(), msg.len(), &mut out) };
        let bytes = take_out(self.free, out);
        match code {
            abi::OK => Ok(bytes),
            c => Err((
                String::from_utf8_lossy(&bytes).into_owned(),
                c == abi::PANICKED,
            )),
        }
    }
}

// ---- Hooks ----

struct HookRef {
    ext: usize,
    id: String,
    key: String,
    loaded: usize,
    events: HashSet<&'static str>,
    opcodes: HashSet<u32>,
    pending: Vec<Item>,
}

/// The hooks a backend registered, checked, with what the settings show of each (the key is filled by `load`).
fn registered(r: &Registration) -> Result<Vec<(HookRef, HookInfo)>, String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for h in &r.hooks {
        let id = &h.id;
        if id.is_empty() || !seen.insert(id.as_str()) {
            return Err(format!("hook {id:?}: an id of its own needed"));
        }
        let kind =
            HookKind::try_from(h.kind).map_err(|_| format!("hook {id:?}: no kind {}", h.kind))?;
        let mut events = HashSet::new();
        for k in &h.events {
            match EVENT_KINDS.iter().find(|n| **n == k) {
                Some(n) => events.insert(*n),
                None => return Err(format!("hook {id:?}: no fact kind {k:?}")),
            };
        }
        if h.name.is_empty() {
            return Err(format!("hook {id:?}: a name needed (a key of its locales)"));
        }
        if kind == HookKind::Preprocessor && !h.events.is_empty() {
            return Err(format!(
                "hook {id:?}: a preprocessor gets game messages only"
            ));
        }
        out.push((
            HookRef {
                ext: 0,
                id: id.clone(),
                key: String::new(),
                loaded: 0,
                events,
                opcodes: h.raw_opcodes.iter().copied().collect(),
                pending: Vec::new(),
            },
            HookInfo {
                key: String::new(),
                kind: kind_label(kind).into(),
                name: h.name.clone(),
                description: h.description.clone(),
            },
        ));
    }
    Ok(out)
}

fn wants(h: &HookRef, e: &v1::Event) -> bool {
    e.kind
        .as_ref()
        .is_some_and(|k| h.events.contains(kind_name(k)))
}

// ---- Host ----

struct Loaded {
    info: Info,
    /// The extension's files; empty for one that could not be read.
    dir: PathBuf,
    backend: Option<Backend>,
}

impl Loaded {
    /// The backend is gone (dropped now) and `why` is the extension's error.
    fn fail(&mut self, why: String) {
        self.backend = None;
        self.info.error = Some(why);
    }
}

/// Feeds one input to a hook's backend. What it published is kept; a failure is recorded on the extension.
fn call_backend(l: &mut Loaded, input: &Input, published: &mut Vec<Published>) -> Option<Output> {
    let backend = l.backend.as_ref()?;
    match backend.invoke(backend.feed, &input.encode_to_vec()) {
        Ok(bytes) => match Output::decode(bytes.as_slice()) {
            Ok(mut o) => {
                published.extend(std::mem::take(&mut o.publish).into_iter().map(
                    |Publish { topic, json }| Published {
                        ext: l.info.id.clone(),
                        topic,
                        json,
                    },
                ));
                Some(o)
            }
            Err(e) => {
                l.info.error = Some(format!("bad Output: {e}"));
                None
            }
        },
        Err((e, false)) => {
            l.info.error = Some(e);
            None
        }
        Err((e, true)) => {
            l.fail(format!("panicked: {e}"));
            None
        }
    }
}

fn raw_message(t: f64, flow: v1::Flow, opcode: u32, body: Option<&[u8]>) -> RawMessage {
    RawMessage {
        t,
        flow: Some(flow),
        opcode,
        body: body.map(<[u8]>::to_vec).unwrap_or_default(),
        unreadable: body.is_none(),
    }
}

/// The extensions loaded.
#[derive(Default)]
pub struct Host {
    exts: Vec<Loaded>,
    listen: Vec<HookRef>,
    preprocessors: Vec<HookRef>,
    middleware: Vec<HookRef>,
    /// Opcodes listen and middleware hooks ask for.
    raw: HashSet<u32>,
    /// Opcodes preprocessors rewrite.
    pre: HashSet<u32>,
    published: Vec<Published>,
}

impl Host {
    /// No extensions.
    pub fn none() -> Host {
        Host::default()
    }

    /// Loads the extensions in `f.extensions` (folders and zips, by file name). Never fails: what goes wrong with
    /// one is its `error`. `off` are the ids turned off, `languages` those every extension must have texts for.
    pub fn load(
        f: &Folders,
        app_version: &str,
        languages: &[String],
        off: &[String],
        order: &Order,
    ) -> Host {
        let mut host = Host::none();
        let Ok(rd) = std::fs::read_dir(f.extensions) else {
            return host;
        };
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let unpack_inside =
            real(f.unpack).starts_with(real(f.extensions)) || f.unpack.starts_with(f.extensions);
        let mut ids = HashSet::new();
        for path in paths {
            let is_zip = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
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
            let read = read.and_then(|(m, dir)| {
                if ids.insert(m.id.clone()) {
                    Ok((m, dir))
                } else {
                    Err(format!("another extension already has id {}", m.id))
                }
            });
            let (manifest, dir) = match read {
                Ok(r) => r,
                Err(e) => {
                    host.exts.push(Loaded {
                        info: Info {
                            id: file_name.clone(),
                            name: file_name,
                            version: String::new(),
                            description: String::new(),
                            source,
                            ui: None,
                            enabled: true,
                            hooks: Vec::new(),
                            error: Some(e),
                            locales: Texts::new(),
                        },
                        dir: PathBuf::new(),
                        backend: None,
                    });
                    continue;
                }
            };
            let mut info = Info {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                version: manifest.version.clone(),
                description: manifest.description.clone(),
                source,
                ui: manifest.ui.clone(),
                enabled: !off.contains(&manifest.id),
                hooks: Vec::new(),
                error: manifest.speaks(languages).err(),
                locales: manifest.locales.clone(),
            };
            let mut backend = None;
            if info.enabled
                && info.error.is_none()
                && let Some(name) = &manifest.backend
            {
                match host.start(f, app_version, &manifest, name, &dir) {
                    Ok((b, hooks)) => {
                        backend = Some(b);
                        host.register(&manifest.id, hooks, &mut info);
                    }
                    Err(e) => info.error = Some(e),
                }
            }
            host.exts.push(Loaded { info, dir, backend });
        }
        host.set_order(order);
        host
    }

    /// Starts an extension's backend and checks what it registered.
    fn start(
        &self,
        f: &Folders,
        app_version: &str,
        m: &Manifest,
        name: &str,
        dir: &Path,
    ) -> Result<(Backend, Vec<(HookRef, HookInfo)>), String> {
        let data_dir = f.data.join(&m.id);
        let _ = std::fs::create_dir_all(&data_dir);
        if !safe_path(name).is_some_and(|p| p.components().count() == 1) {
            return Err(format!("backend {name:?}: a file name only"));
        }
        let path = dir.join(libloading::library_filename(name));
        let init = Init {
            id: m.id.clone(),
            data_dir: data_dir.display().to_string(),
            contract_major: mmk_proto::CONTRACT_MAJOR,
            contract_minor: mmk_proto::CONTRACT_MINOR,
            app_version: app_version.to_string(),
        };
        // SAFETY: the extension's own library, which the user put there to be run.
        let (backend, reg) = unsafe { Backend::load(&path, &init)? };
        let hooks = registered(&reg)?;
        texts_have(
            &m.locales,
            reg.hooks
                .iter()
                .flat_map(|h: &Hook| [h.name.as_str(), h.description.as_str()]),
        )?;
        Ok((backend, hooks))
    }

    /// Takes in the hooks of the extension that will be at the end of `exts`.
    fn register(&mut self, id: &str, hooks: Vec<(HookRef, HookInfo)>, info: &mut Info) {
        let ext = self.exts.len();
        for (mut h, mut hi) in hooks {
            h.ext = ext;
            h.key = format!("{id}/{}", h.id);
            h.loaded = self.listen.len() + self.preprocessors.len() + self.middleware.len();
            hi.key = h.key.clone();
            info.hooks.push(hi.clone());
            match hi.kind.as_str() {
                "listen" => {
                    self.raw.extend(&h.opcodes);
                    self.listen.push(h);
                }
                "preprocessor" => {
                    self.pre.extend(&h.opcodes);
                    self.preprocessors.push(h);
                }
                _ => {
                    self.raw.extend(&h.opcodes);
                    self.middleware.push(h);
                }
            }
        }
    }

    /// Sets the order preprocessors and middleware run in: those `order` lists first, the rest in load order.
    pub fn set_order(&mut self, order: &Order) {
        fn sort(hooks: &mut [HookRef], keys: &[String]) {
            hooks.sort_by_key(|h| {
                (
                    keys.iter().position(|k| *k == h.key).unwrap_or(usize::MAX),
                    h.loaded,
                )
            });
        }
        sort(&mut self.preprocessors, &order.preprocessor);
        sort(&mut self.middleware, &order.middleware);
    }

    /// The order preprocessors and middleware run in now.
    pub fn order(&self) -> Order {
        let keys = |hooks: &[HookRef]| hooks.iter().map(|h| h.key.clone()).collect();
        Order {
            preprocessor: keys(&self.preprocessors),
            middleware: keys(&self.middleware),
        }
    }

    /// Every extension found, in load order, broken and turned off ones too.
    pub fn list(&self) -> Vec<Info> {
        self.exts.iter().map(|l| l.info.clone()).collect()
    }

    /// Whether a preprocessor rewrites game messages of this opcode.
    pub fn rewrites(&self, opcode: u32) -> bool {
        self.pre.contains(&opcode)
    }

    /// A game message through the preprocessors, in order: what the core should read in its place. A preprocessor
    /// that fails passes on what it was given; an unreadable message that nobody rewrote is dropped.
    pub fn rewrite_message(
        &mut self,
        t: f64,
        flow: v1::Flow,
        opcode: u32,
        body: Option<&[u8]>,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut msgs = vec![raw_message(t, flow, opcode, body)];
        for h in &self.preprocessors {
            let l = &mut self.exts[h.ext];
            if l.backend.is_none() || !msgs.iter().any(|m| h.opcodes.contains(&m.opcode)) {
                continue;
            }
            let mut out = Vec::new();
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
                match call_backend(l, &input, &mut self.published) {
                    Some(o) => out.extend(o.messages.into_iter().map(|mut r| {
                        r.unreadable = false;
                        r
                    })),
                    None => out.push(m),
                }
            }
            msgs = out;
        }
        msgs.into_iter()
            .filter(|m| !m.unreadable)
            .map(|m| (m.opcode, m.body))
            .collect()
    }

    /// The opcodes preprocessors rewrite, ascending.
    pub fn rewritten_kinds(&self) -> Vec<u32> {
        sorted(&self.pre)
    }

    /// The opcodes listen and middleware hooks ask for, ascending.
    pub fn raw_kinds(&self) -> Vec<u32> {
        sorted(&self.raw)
    }

    /// Whether a listen or middleware hook asks for game messages of this opcode.
    pub fn wants_raw(&self, opcode: u32) -> bool {
        self.raw.contains(&opcode)
    }

    /// A game message (when asked for) and the facts it gave rise to: the message goes to the listen hooks, then
    /// the middleware, in order, take the facts they ask for (and the message) and give back those to go on with.
    pub fn process(
        &mut self,
        raw: Option<(f64, v1::Flow, u32, Option<&[u8]>)>,
        evs: &mut Vec<v1::Event>,
    ) {
        let msg = raw
            .filter(|(_, _, op, _)| self.raw.contains(op))
            .map(|(t, flow, op, body)| raw_message(t, flow, op, body));
        if let Some(m) = &msg {
            for h in &mut self.listen {
                if h.opcodes.contains(&m.opcode) && self.exts[h.ext].backend.is_some() {
                    h.pending.push(Item {
                        kind: Some(item::Kind::Raw(m.clone())),
                    });
                }
            }
        }
        if msg.is_none() && evs.is_empty() {
            return;
        }
        for h in &self.middleware {
            let l = &mut self.exts[h.ext];
            if l.backend.is_none() {
                continue;
            }
            let gets_raw = msg.as_ref().filter(|m| h.opcodes.contains(&m.opcode));
            let at = evs.iter().position(|e| wants(h, e));
            if at.is_none() && gets_raw.is_none() {
                continue;
            }
            let (taken, mut kept): (Vec<_>, Vec<_>) =
                std::mem::take(evs).into_iter().partition(|e| wants(h, e));
            let items = gets_raw
                .map(|m| Item {
                    kind: Some(item::Kind::Raw(m.clone())),
                })
                .into_iter()
                .chain(taken.iter().map(|e| Item {
                    kind: Some(item::Kind::Event(e.clone())),
                }))
                .collect();
            let input = Input {
                items,
                kind: HookKind::Middleware as i32,
                hook: h.id.clone(),
            };
            let passed = match call_backend(l, &input, &mut self.published) {
                Some(o) => o.events,
                None => taken,
            };
            let p = at.unwrap_or(kept.len()).min(kept.len());
            kept.splice(p..p, passed);
            *evs = kept;
        }
    }

    /// A fact, for the listen hooks that ask for it (it is given to them on the next `flush`).
    pub fn event(&mut self, e: &v1::Event) {
        for h in &mut self.listen {
            if wants(h, e) && self.exts[h.ext].backend.is_some() {
                h.pending.push(Item {
                    kind: Some(item::Kind::Event(e.clone())),
                });
            }
        }
    }

    /// Gives each listen hook what is waiting for it; returns everything published since the last `flush`.
    pub fn flush(&mut self) -> Vec<Published> {
        for h in &mut self.listen {
            if h.pending.is_empty() {
                continue;
            }
            let items = std::mem::take(&mut h.pending);
            let input = Input {
                items,
                kind: HookKind::Listen as i32,
                hook: h.id.clone(),
            };
            call_backend(&mut self.exts[h.ext], &input, &mut self.published);
        }
        std::mem::take(&mut self.published)
    }

    /// The extension's page asks its backend something; the answer is JSON.
    pub fn call(&mut self, id: &str, method: &str, json: &str) -> Result<String, String> {
        let l = self
            .exts
            .iter_mut()
            .find(|l| l.info.id == id)
            .ok_or_else(|| format!("no extension {id}"))?;
        let b = l
            .backend
            .as_ref()
            .ok_or_else(|| format!("{id} has no backend running"))?;
        let msg = Call {
            method: method.into(),
            json: json.into(),
        }
        .encode_to_vec();
        match b.invoke(b.call, &msg) {
            Ok(bytes) => CallReply::decode(bytes.as_slice())
                .map(|r| r.json)
                .map_err(|e| format!("bad CallReply: {e}")),
            Err((e, panicked)) => {
                if panicked {
                    l.fail(format!("panicked: {e}"));
                }
                Err(e)
            }
        }
    }

    fn page_dir(l: &Loaded) -> Option<&PathBuf> {
        (l.info.ui.is_some() && l.info.enabled && l.info.error.is_none()).then_some(&l.dir)
    }

    /// The folder of an extension's page files, when it has a page in use.
    pub fn ui_dir(&self, id: &str) -> Option<PathBuf> {
        self.exts
            .iter()
            .filter(|l| l.info.id == id)
            .find_map(|l| Self::page_dir(l).cloned())
    }

    /// The page folders of all extensions with a page in use, by id.
    pub fn ui_dirs(&self) -> HashMap<String, PathBuf> {
        self.exts
            .iter()
            .filter_map(|l| Self::page_dir(l).map(|d| (l.info.id.clone(), d.clone())))
            .collect()
    }
}

fn sorted(set: &HashSet<u32>) -> Vec<u32> {
    let mut v: Vec<u32> = set.iter().copied().collect();
    v.sort_unstable();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const LOCALES: &str = mmk_testkit::ext::LOCALES;
    const LANGS: [&str; 3] = ["zh-TW", "ja", "en"];

    fn langs() -> Vec<String> {
        LANGS.iter().map(|s| s.to_string()).collect()
    }

    /// A temporary folder, removed at the end of the test.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            static N: AtomicUsize = AtomicUsize::new(0);
            let p = std::env::temp_dir().join(format!(
                "mmk-ext-host-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn sub(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            std::fs::create_dir_all(&p).unwrap();
            p
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn manifest_json(id: &str, extra: &str) -> String {
        format!(
            r#"{{"id":"{id}","name":"n","version":"1","contract":1,{extra}"locales":{LOCALES}}}"#
        )
    }

    fn ui_part() -> &'static str {
        r#""ui":{"entry":"ui/i.js","pages":[{"id":"main","title":"t"}]},"#
    }

    fn parse(extra: &str) -> Result<Manifest, String> {
        Manifest::parse(manifest_json("x", extra).as_bytes())
    }

    #[test]
    fn manifest_json_errors() {
        assert_eq!(
            Manifest::parse(b"").unwrap_err(),
            "manifest.json: EOF while parsing a value at line 1 column 0"
        );
        assert_eq!(
            Manifest::parse(b"{}").unwrap_err(),
            "manifest.json: missing field `id` at line 1 column 2"
        );
        assert_eq!(
            Manifest::parse(br#"{"id":"x"}"#).unwrap_err(),
            "manifest.json: missing field `name` at line 1 column 10"
        );
    }

    #[test]
    fn manifest_checks() {
        for bad in ["Bad_ID", "", &"a".repeat(65), "é"] {
            assert_eq!(
                Manifest::parse(manifest_json(bad, ui_part()).as_bytes()).unwrap_err(),
                format!("id {bad:?}: only lower-case letters, digits and -")
            );
        }
        let ok = "a".repeat(64);
        assert!(Manifest::parse(manifest_json(&ok, ui_part()).as_bytes()).is_ok());
        let m = |c: u32| {
            Manifest::parse(
                format!(
                    r#"{{"id":"x","name":"n","version":"1","contract":{c},{}"locales":{LOCALES}}}"#,
                    ui_part()
                )
                .as_bytes(),
            )
        };
        assert_eq!(m(2).unwrap_err(), "written for core contract 2, MMK has 1");
        assert_eq!(
            parse(r#""backend":"b","#).unwrap_err(),
            "a backend without the ABI it was built for"
        );
        assert_eq!(
            parse(r#""abi":1,"#).unwrap_err(),
            "an ABI without a backend"
        );
        assert_eq!(
            parse(r#""backend":"b","abi":2,"#).unwrap_err(),
            "backend built for ABI 2, MMK has 1"
        );
        assert_eq!(
            parse(r#""backend":"b","abi":null,"#).unwrap_err(),
            "a backend without the ABI it was built for"
        );
        assert_eq!(parse("").unwrap_err(), "neither a backend nor a ui");
        let ui = |entry: &str| parse(&format!(r#""ui":{{"entry":{entry},"pages":[]}},"#));
        assert_eq!(ui(r#""/abs""#).unwrap_err(), r#"ui.entry "/abs""#);
        assert_eq!(ui(r#""""#).unwrap_err(), r#"ui.entry """#);
        assert!(ui(r#""a/./b""#).is_ok());
        #[cfg(not(windows))]
        assert!(ui(r#""a\\..\\b""#).is_ok());
        assert_eq!(
            parse(r#""ui":{"entry":"e","pages":[{"id":"Ok","title":"t"}]},"#).unwrap_err(),
            r#"page id "Ok": only lower-case letters, digits and -"#
        );
    }

    #[test]
    fn manifest_locales() {
        let with = |name: &str, desc: &str, title: &str, loc: &str| {
            Manifest::parse(
                format!(
                    r#"{{"id":"x","name":"{name}","version":"1","description":"{desc}","contract":1,"ui":{{"entry":"e","pages":[{{"id":"p","title":"{title}"}}]}},"locales":{loc}}}"#
                )
                .as_bytes(),
            )
        };
        let l = LOCALES;
        assert!(with("n", "", "t", l).is_ok());
        assert!(with("", "", "", l).is_ok());
        assert_eq!(
            with("n", "q", "t", l).unwrap_err(),
            r#""q": not a key of its locales"#
        );
        assert_eq!(
            with("n", "", "zz", l).unwrap_err(),
            r#""zz": not a key of its locales"#
        );
        assert_eq!(
            with("n", "", "t", r#"{"en":{"n":"a"},"ja":{"n":"a","t":"b"}}"#).unwrap_err(),
            r#"locales: "t" is in ja and not in en"#
        );
        assert_eq!(
            with("n", "", "t", r#"{"en":{"n":"a","t":"b"},"ja":{"n":"a"}}"#).unwrap_err(),
            r#"locales: "t" is in en and not in ja"#
        );
        assert_eq!(
            with("n", "", "t", "{}").unwrap_err(),
            "locales: none (what it shows is a key of its texts)"
        );
    }

    #[test]
    fn speaks_names_the_first_missing_language() {
        let m = parse(ui_part()).unwrap();
        assert_eq!(m.speaks(&[]), Ok(()));
        assert_eq!(m.speaks(&langs()), Ok(()));
        assert_eq!(
            m.speaks(&["en".into(), "fr".into(), "de".into()]),
            Err("locales: no fr".into())
        );
    }

    #[test]
    fn small_helpers() {
        assert!(valid_id("a-b-0") && valid_id("-") && valid_id("--"));
        assert!(!valid_id("") && !valid_id("A") && !valid_id("a_b") && !valid_id("é"));
        for ok in ["a", "a/b", "a/./b", "a//b", "a/"] {
            assert!(safe_path(ok).is_some(), "{ok}");
        }
        for bad in ["", ".", "./a", "/a", "a/../b", ".."] {
            assert!(safe_path(bad).is_none(), "{bad}");
        }
        assert_eq!(mime("ui/i.js"), "text/javascript");
        assert_eq!(mime("x.JSON"), "application/json");
        assert_eq!(mime("json"), "application/json");
        assert_eq!(mime("noext"), "application/octet-stream");
        assert_eq!(mime("a.b.html"), "text/html");
        assert_eq!(mime("a.js/"), "application/octet-stream");
        assert_eq!(mime("a.woff2"), "font/woff2");
        let t = texts_have(&Texts::new(), ["a"]);
        assert_eq!(t, Err("locales: none".into()));
    }

    #[test]
    fn kind_names_match_the_list() {
        use v1::event::Kind as K;
        let all = [
            K::Status(Default::default()),
            K::Zone(Default::default()),
            K::Actor(Default::default()),
            K::IdChanged(Default::default()),
            K::Hit(Default::default()),
            K::HitCorrected(Default::default()),
            K::Cast(Default::default()),
            K::Effect(Default::default()),
            K::EffectEnd(Default::default()),
            K::SkillGrades(Default::default()),
            K::RawPacket(Default::default()),
            K::Joined(Default::default()),
            K::SelfNamed(Default::default()),
            K::Missions(Default::default()),
            K::Records(Default::default()),
            K::CaptureEnded(Default::default()),
            K::GuildChat(Default::default()),
            K::Character(Default::default()),
            K::SelfIdentity(Default::default()),
            K::Positions(Default::default()),
            K::PartyRoster(Default::default()),
            K::MapObject(Default::default()),
            K::MapObjectGone(Default::default()),
            K::PlaceSeen(Default::default()),
            K::PositionGone(Default::default()),
            K::CoreReset(Default::default()),
        ];
        let names: Vec<&str> = all
            .iter()
            .map(kind_name)
            .filter(|n| *n != "self_identity")
            .collect();
        let mut sorted_names = names.clone();
        sorted_names.sort_unstable();
        let mut listed = EVENT_KINDS.to_vec();
        listed.sort_unstable();
        assert_eq!(sorted_names, listed);
        assert_eq!(names.len(), 25);
        assert_eq!(
            kind_name(&K::SelfIdentity(Default::default())),
            "self_identity"
        );
    }

    #[test]
    fn buf_round_trips() {
        let b = Buf::from_vec(vec![1, 2, 3]);
        // SAFETY: made here by `from_vec`, taken back once.
        unsafe {
            assert_eq!(b.as_slice(), [1, 2, 3]);
            assert_eq!(b.into_vec(), [1, 2, 3]);
        }
        let e = Buf::from_vec(Vec::new());
        assert!(!e.ptr.is_null());
        assert_eq!((e.len, e.cap), (0, 0));
        // SAFETY: as above.
        assert!(unsafe { e.into_vec() }.is_empty());
        // SAFETY: null is allowed.
        unsafe {
            assert!(Buf::EMPTY.as_slice().is_empty());
            assert!(Buf::EMPTY.into_vec().is_empty());
        }
    }

    fn hook(id: &str, kind: HookKind, events: &[&str], name: &str) -> Hook {
        Hook {
            id: id.into(),
            kind: kind as i32,
            events: events.iter().map(|s| s.to_string()).collect(),
            raw_opcodes: vec![],
            name: name.into(),
            description: String::new(),
        }
    }

    #[test]
    fn registered_checks_in_order() {
        let reg = |hooks: Vec<Hook>| registered(&Registration { hooks }).map(|v| v.len());
        let h = |id: &str| hook(id, HookKind::Listen, &["hit"], "n");
        assert_eq!(reg(vec![]), Ok(0));
        assert_eq!(reg(vec![h("a"), h("b")]), Ok(2));
        assert_eq!(
            reg(vec![h("a"), h("a")]),
            Err(r#"hook "a": an id of its own needed"#.into())
        );
        assert_eq!(
            reg(vec![h("")]),
            Err(r#"hook "": an id of its own needed"#.into())
        );
        let mut k = h("a");
        k.kind = 9;
        assert_eq!(reg(vec![k]), Err(r#"hook "a": no kind 9"#.into()));
        for bad in ["Hit", "self_identity"] {
            assert_eq!(
                reg(vec![hook("a", HookKind::Listen, &["hit", bad], "n")]),
                Err(format!(r#"hook "a": no fact kind {bad:?}"#))
            );
        }
        assert_eq!(
            reg(vec![hook("a", HookKind::Listen, &[], "")]),
            Err(r#"hook "a": a name needed (a key of its locales)"#.into())
        );
        assert_eq!(
            reg(vec![hook("a", HookKind::Preprocessor, &["hit"], "n")]),
            Err(r#"hook "a": a preprocessor gets game messages only"#.into())
        );
        let r = registered(&Registration {
            hooks: vec![hook("p", HookKind::Preprocessor, &[], "n")],
        })
        .unwrap();
        assert_eq!(r[0].1.kind, "preprocessor");
        assert_eq!(r[0].0.id, "p");
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        for (n, b) in entries {
            if n.ends_with('/') {
                z.add_directory(*n, o).unwrap();
            } else {
                z.start_file(*n, o).unwrap();
                z.write_all(b).unwrap();
            }
        }
        z.finish().unwrap().into_inner()
    }

    fn load(t: &Tmp, ext: &Path, off: &[&str]) -> Host {
        let off: Vec<String> = off.iter().map(|s| s.to_string()).collect();
        let unpack = t.sub("unpack");
        let data = t.sub("data");
        Host::load(
            &Folders {
                extensions: ext,
                unpack: &unpack,
                data: &data,
            },
            "1.0",
            &langs(),
            &off,
            &Order::default(),
        )
    }

    fn mf(id: &str) -> Vec<u8> {
        manifest_json(id, ui_part()).into_bytes()
    }

    #[test]
    fn directory_handling() {
        let t = Tmp::new();
        let ext = t.sub("ext");
        let w = |name: &str, bytes: &[u8]| std::fs::write(ext.join(name), bytes).unwrap();
        w(
            "a.zip",
            &zip_of(&[("manifest.json", &mf("zid")), ("a.txt", b"a")]),
        );
        w(
            "b.zip",
            &zip_of(&[("manifest.json", &mf("zid")), ("b.txt", b"b")]),
        );
        w("U.ZIP", &zip_of(&[("manifest.json", &mf("upper"))]));
        w(
            "nomanifest.zip",
            &zip_of(&[("sub/manifest.json", &mf("q"))]),
        );
        w("empty.zip", b"");
        w("notes.txt", b"hi");
        std::fs::create_dir(ext.join("dir.zip")).unwrap();
        for (d, content) in [
            ("Zdir", Some(mf("zid"))),
            ("badmf", Some(b"{".to_vec())),
            ("nomf", None),
        ] {
            std::fs::create_dir(ext.join(d)).unwrap();
            if let Some(c) = content {
                std::fs::write(ext.join(d).join(MANIFEST), c).unwrap();
            }
        }
        let host = load(&t, &ext, &[]);
        let l: Vec<(String, Option<String>)> =
            host.list().into_iter().map(|i| (i.id, i.error)).collect();
        let ids: Vec<&str> = l.iter().map(|(i, _)| i.as_str()).collect();
        assert_eq!(
            ids,
            [
                "upper",
                "zid",
                "a.zip",
                "b.zip",
                "badmf",
                "dir.zip",
                "empty.zip",
                "nomanifest.zip"
            ]
        );
        let err = |i: usize| l[i].1.as_deref();
        assert_eq!(err(0), None);
        assert_eq!(err(1), None);
        assert_eq!(err(2), Some("another extension already has id zid"));
        assert_eq!(err(3), Some("another extension already has id zid"));
        assert_eq!(
            err(4),
            Some("manifest.json: EOF while parsing an object at line 1 column 1")
        );
        assert!(err(5).unwrap().starts_with("not a zip: "));
        assert_eq!(
            err(6),
            Some("not a zip: invalid Zip archive: Could not find EOCD")
        );
        assert_eq!(err(7), Some("no manifest.json at the top of the zip"));
        // b.zip was unpacked last into the shared folder.
        let z = t.0.join("unpack/zid");
        assert!(z.join("b.txt").exists() && !z.join("a.txt").exists());
        // The folder named zid (id zid) is first; its page dir is its own folder.
        assert_eq!(host.ui_dir("zid"), Some(ext.join("Zdir")));
        assert_eq!(host.ui_dir("upper"), Some(t.0.join("unpack/upper")));
        assert_eq!(host.ui_dir("badmf"), None);
        assert_eq!(host.ui_dirs().len(), 2);
    }

    #[test]
    fn broken_entries_are_listed_plainly() {
        let t = Tmp::new();
        let ext = t.sub("ext");
        std::fs::create_dir(ext.join("bad")).unwrap();
        std::fs::write(ext.join("bad").join(MANIFEST), "{}").unwrap();
        let i = &load(&t, &ext, &[]).list()[0];
        assert_eq!(
            (
                i.id.as_str(),
                i.name.as_str(),
                i.version.as_str(),
                i.enabled,
                i.hooks.len()
            ),
            ("bad", "bad", "", true, 0)
        );
        assert!(i.locales.is_empty() && i.ui.is_none());
        assert_eq!(i.source, ext.join("bad").display().to_string());
    }

    #[test]
    fn unpack_refusals_leave_a_partial_folder() {
        let t = Tmp::new();
        let ext = t.sub("ext");
        let bytes = zip_of(&[
            ("manifest.json", &mf("slipid")),
            ("ok.txt", b"ok"),
            ("../../evil.txt", b"x"),
            ("later.txt", b"l"),
        ]);
        std::fs::write(ext.join("s.zip"), bytes).unwrap();
        let host = load(&t, &ext, &[]);
        assert_eq!(
            host.list()[0].error.as_deref(),
            Some("../../evil.txt points outside the zip's folder")
        );
        let d = t.0.join("unpack/slipid");
        assert!(d.join("manifest.json").exists() && d.join("ok.txt").exists());
        assert!(!d.join("later.txt").exists() && !t.0.join("evil.txt").exists());

        let t = Tmp::new();
        let ext = t.sub("ext");
        std::fs::write(
            ext.join("s.zip"),
            zip_of(&[("manifest.json", &mf("abs")), ("/etc/x", b"x")]),
        )
        .unwrap();
        let host = load(&t, &ext, &[]);
        assert_eq!(
            host.list()[0].error.as_deref(),
            Some("/etc/x points outside the zip's folder")
        );
        std::fs::write(
            ext.join("s.zip"),
            zip_of(&[
                ("manifest.json", &mf("abs")),
                ("a/../b.txt", b"b"),
                ("d/", b""),
            ]),
        )
        .unwrap();
        let host = load(&t, &ext, &[]);
        assert_eq!(host.list()[0].error, None);
        let mut names: Vec<_> = std::fs::read_dir(t.0.join("unpack/abs"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["a", "b.txt", "d", "manifest.json"]);
    }

    #[test]
    fn unpack_inside_the_extensions_folder_is_refused() {
        let t = Tmp::new();
        let ext = t.sub("ext");
        std::fs::write(ext.join("z.zip"), zip_of(&[("manifest.json", &mf("zz"))])).unwrap();
        let data = t.sub("data");
        for unpack in [ext.join("sub"), ext.clone()] {
            let host = Host::load(
                &Folders {
                    extensions: &ext,
                    unpack: &unpack,
                    data: &data,
                },
                "1",
                &[],
                &[],
                &Order::default(),
            );
            assert_eq!(
                host.list()[0].error,
                Some(format!(
                    "not unpacked: the unpack folder {} is inside the extensions folder",
                    unpack.display()
                ))
            );
        }
        let host = load(&t, &t.0.join("missing"), &[]);
        assert!(host.list().is_empty());
    }

    #[test]
    fn languages_and_off() {
        let t = Tmp::new();
        let ext = t.sub("ext");
        let one = |name: &str, locales: &str| {
            std::fs::create_dir(ext.join(name)).unwrap();
            let m = format!(
                r#"{{"id":"{name}","name":"n","version":"1","contract":1,{}"locales":{locales}}}"#,
                ui_part()
            );
            std::fs::write(ext.join(name).join(MANIFEST), m).unwrap();
        };
        one(
            "lang",
            r#"{"zh-TW":{"n":"a","t":"b"},"en":{"n":"a","t":"b"}}"#,
        );
        one("off1", LOCALES);
        let host = load(&t, &ext, &["off1"]);
        let l = host.list();
        assert_eq!(l[0].error.as_deref(), Some("locales: no ja"));
        assert!(l[1].error.is_none() && !l[1].enabled);
        assert_eq!(host.ui_dir("off1"), None);
        assert_eq!(host.ui_dir("lang"), None);
    }

    #[test]
    fn ui_files() {
        let t = Tmp::new();
        let d = t.sub("e");
        std::fs::create_dir_all(d.join("ui/z")).unwrap();
        std::fs::write(d.join("ui/i.js"), "js").unwrap();
        std::fs::write(d.join("json"), "{}").unwrap();
        assert_eq!(
            ui_file(&d, "ui/i.js"),
            Some((b"js".to_vec(), "text/javascript"))
        );
        assert!(ui_file(&d, "ui//i.js").is_some());
        for bad in ["./ui/i.js", "a/../ui/i.js", "ui", "ui/", ""] {
            assert!(ui_file(&d, bad).is_none(), "{bad:?}");
        }
        assert_eq!(ui_file(&d, "json").unwrap().1, "application/json");
    }

    #[test]
    fn pack_lists_files_in_path_order() {
        let t = Tmp::new();
        let d = t.sub("e");
        std::fs::write(d.join(MANIFEST), mf("pk")).unwrap();
        for f in ["B", "a b", "ui.txt", "ui/i.js", "ui/z/a"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), f).unwrap();
        }
        std::fs::create_dir(d.join("empty")).unwrap();
        let to = t.0.join("o.zip");
        assert_eq!(pack(&d, &to).unwrap().id, "pk");
        let mut z = zip::ZipArchive::new(std::fs::File::open(&to).unwrap()).unwrap();
        let names: Vec<String> = z.file_names().map(String::from).collect();
        let mut by_index: Vec<String> = (0..z.len())
            .map(|i| z.by_index(i).unwrap().name().to_string())
            .collect();
        assert_eq!(
            by_index,
            ["B", "a b", "manifest.json", "ui/i.js", "ui/z/a", "ui.txt"]
        );
        by_index.sort();
        assert_eq!(names.len(), 6);
        assert_eq!(
            zip_manifest(std::fs::File::open(&to).unwrap()).unwrap().id,
            "pk"
        );
        // Errors.
        let miss = t.0.join("nope");
        let out = t.0.join("no.zip");
        assert_eq!(
            pack(&miss, &out).unwrap_err(),
            "manifest.json: No such file or directory (os error 2)"
        );
        assert!(!out.exists());
        let into = t.0.join("nodir/o.zip");
        assert_eq!(
            pack(&d, &into).unwrap_err(),
            format!("{}: No such file or directory (os error 2)", into.display())
        );
        assert_eq!(
            zip_manifest(Cursor::new(Vec::new())).unwrap_err(),
            "not a zip: invalid Zip archive: Could not find EOCD"
        );
    }
}
