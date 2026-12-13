# Spec: `mmk-ext` host, ABI and crate root

**Written FROM THE OLD CODE at commit `7e74540`.** Date: 2026-12-14. Status: **from old code, unverified by independent
implementation**.

Files covered (old code, commit `7e74540`):

| File | Lines | Note |
|---|---|---|
| `ext/src/lib.rs` | 1-13 (all) | crate root |
| `ext/src/abi.rs` | 1-69 (all) | C ABI constants, `Buf` |
| `ext/src/host/mod.rs` | 1-1083 (source); 1085-1086 is `#[cfg(test)] mod tests;` | the host. `ext/src/host/tests.rs` (old unit tests) was read for intent only |

Not part of the module (unchanged contracts): `ext/proto/ext.proto`, `ext/build.rs`, `ext/Cargo.toml`.

Tags: `[source]` = read directly from the code. 「推論」 = inferred (library behaviour not read, or an expectation not
shown by the code). Where a rule says *underlying text*, the exact string comes from a library (serde_json, zip,
libloading, the OS, prost) and the new implementation gets it for free by calling the same library the same way;
where it says *exact text*, the string is the code's own and must be reproduced byte for byte. Library versions in
`Cargo.lock`: zip 2.6.1, libloading 0.9.1, serde_json 1.0.154, prost 0.14, ts-rs 12.

Besides reading the code, the behaviours in the test vectors (section 8) were run against the old code in a scratch
crate outside the repository (a path dependency on `ext`, plus a small `cdylib` backend). They are marked "run".

---

## 1. Interface

### 1.1 `ext/src/lib.rs` [source]

```rust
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
```

`proto` holds the prost types generated from `ext.proto` (package `mmk.ext.v1`; the core's `mmk.v1` messages are
`mmk_proto::v1`'s own types through `extern_path`). Names the host uses: `Init`, `Registration`, `Hook`, `HookKind`
(`Listen = 0`, `Preprocessor = 1`, `Middleware = 2`), `Input`, `Item`, `item::Kind::{Event, Raw}`, `RawMessage`, `Output`
(`publish`, `events`, `messages`), `Publish`, `Call`, `CallReply`. Feature gates (Cargo.toml, unchanged): `host`
enables `libloading`, `serde`, `serde_json`, `zip`; `ts` enables `host` and `ts-rs`.

### 1.2 `ext/src/abi.rs` [source]

Always compiled (no feature gate). Exact items:

```rust
//! The C functions an extension's backend exports (`SYM_*`), and the status codes they return.

/// The ABI version this crate implements; MMK loads only backends of its own.
pub const VERSION: u32 = 1;

pub const OK: i32 = 0;
pub const FAILED: i32 = 1;
pub const PANICKED: i32 = 2;

pub const SYM_ABI: &[u8] = b"mmk_ext_abi\0";
pub const SYM_NEW: &[u8] = b"mmk_ext_new\0";
pub const SYM_FEED: &[u8] = b"mmk_ext_feed\0";
pub const SYM_CALL: &[u8] = b"mmk_ext_call\0";
pub const SYM_FREE: &[u8] = b"mmk_ext_free\0";
pub const SYM_DROP: &[u8] = b"mmk_ext_drop\0";

pub type AbiFn = unsafe extern "C" fn() -> u32;
pub type NewFn = unsafe extern "C" fn(*const u8, usize, *mut Buf) -> *mut core::ffi::c_void;
pub type FeedFn = unsafe extern "C" fn(*mut core::ffi::c_void, *const u8, usize, *mut Buf) -> i32;
pub type CallFn = FeedFn;
pub type FreeFn = unsafe extern "C" fn(Buf);
pub type DropFn = unsafe extern "C" fn(*mut core::ffi::c_void);

/// Bytes the backend allocated (a Rust `Vec<u8>` taken apart, for one in Rust).
#[repr(C)]
#[derive(Debug)]
pub struct Buf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl Buf {
    pub const EMPTY: Buf = Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 };
    pub fn from_vec(v: Vec<u8>) -> Buf;
    /// # Safety
    /// `self` was made by [`Buf::from_vec`] in this same library (same allocator), and not taken back before.
    pub unsafe fn into_vec(self) -> Vec<u8>;
    /// The bytes, without taking them over.
    ///
    /// # Safety
    /// `self` points at `len` readable bytes (or is null).
    pub unsafe fn as_slice(&self) -> &[u8];
}
```

`Buf` has no `Clone`/`Copy`; field order `ptr, len, cap` is the C layout (`#[repr(C)]`, passed **by value** to
`FreeFn`). The doc comments are the originals; keep them (no generated file reads them, but they state the contract).

### 1.3 `ext/src/host/mod.rs` public items (feature `host`) [source]

Everything below is `pub` and is used by `src-tauri` (users in section 1.4) unless noted.

Constants, aliases, free functions:

```rust
pub const MANIFEST: &str = "manifest.json";
pub type Texts = BTreeMap<String, BTreeMap<String, String>>;   // with the doc comment of the old code
pub const EVENT_KINDS: &[&str] = &[ /* 25 names, in this order: */
  "status","zone","actor","id_changed","hit","hit_corrected","cast","effect","effect_end","skill_grades",
  "raw_packet","joined","self_named","missions","records","capture_ended","guild_chat","character","positions",
  "party_roster","map_object","map_object_gone","position_gone","place_seen","core_reset" ];
pub fn kind_name(k: &mmk_proto::v1::event::Kind) -> &'static str;
pub fn ui_file(dir: &Path, rel: &str) -> Option<(Vec<u8>, &'static str)>;
pub fn zip_manifest(zip: impl Read + std::io::Seek) -> Result<Manifest, String>;
pub fn pack(dir: &Path, to: &Path) -> Result<Manifest, String>;
```

Data types, verbatim (attributes, field order, doc comments). Doc comments of items that carry `TS` feed
`src/types.ts` (generated and byte-checked: `src-tauri/src/types_ts.rs` prints `TS::docs()` then `TS::decl()`), so their
text, line breaks and the intra-doc links like `[`Manifest::locales`]` must stay exactly:

```rust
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

/// The extensions loaded.
#[derive(Default)]
pub struct Host { /* private fields, section 3.8 */ }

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
```

Notes on the declarations:

- `[source]` Generated TypeScript today (must stay byte-identical in `src/types.ts`): `ExtensionInfo` (fields in the order
  above: `id, name, version, description, source, ui: ExtensionUi | null, enabled, hooks: Array<HookInfo>,
  error: string | null, locales: Record<string, Record<string, string>>`), `ExtensionUi { entry, pages:
  Array<ExtensionPage> }`, `ExtensionPage { id; title }` (no doc comment), `HookInfo` (`kind: 'listen' | 'preprocessor'
  | 'middleware'`), `HookOrder { preprocessor: Array<string>; middleware: Array<string> }`. `Manifest`, `Published`,
  `Host`, `Folders` carry no `TS`.
- `[source]` `#[serde(rename_all = "camelCase")]` changes nothing observable today (all field names are one word), but
  keep it. `Page` has no `rename_all`. `Manifest` has no `deny_unknown_fields` (unknown keys ignored).
- `[source]` The `// shortcut-ok(F24): ...` comment line sits directly above `#[serde(default)]`; `tools/shortcut-lint.mjs`
  accepts the waiver only on that line or the line above, so keep it there.
- `[source]` `Host` implements `Default` (derive), not `Debug`/`Clone`. `Host` is `Send` (because `Backend` has
  `unsafe impl Send`) and, because it holds raw pointers, not `Sync`; `src-tauri` keeps it in a mutex.

Methods of `Host` (all `pub`):

```rust
impl Host {
    pub fn none() -> Host;
    pub fn load(f: &Folders, app_version: &str, languages: &[String], off: &[String], order: &Order) -> Host;
    pub fn set_order(&mut self, order: &Order);
    pub fn order(&self) -> Order;
    pub fn list(&self) -> Vec<Info>;
    pub fn rewrites(&self, opcode: u32) -> bool;
    pub fn rewrite_message(&mut self, t: f64, flow: v1::Flow, opcode: u32, body: Option<&[u8]>) -> Vec<(u32, Vec<u8>)>;
    pub fn rewritten_kinds(&self) -> Vec<u32>;
    pub fn raw_kinds(&self) -> Vec<u32>;
    pub fn wants_raw(&self, opcode: u32) -> bool;
    pub fn process(&mut self, raw: Option<(f64, v1::Flow, u32, Option<&[u8]>)>, evs: &mut Vec<v1::Event>);
    pub fn event(&mut self, e: &v1::Event);
    pub fn flush(&mut self) -> Vec<Published>;
    pub fn call(&mut self, id: &str, method: &str, json: &str) -> Result<String, String>;
    pub fn ui_dir(&self, id: &str) -> Option<PathBuf>;
    pub fn ui_dirs(&self) -> HashMap<String, PathBuf>;
}
impl Manifest { pub fn parse(json: &[u8]) -> Result<Manifest, String>; /* + private check, speaks */ }
```

(`v1` is `mmk_proto::v1`.) The old doc comments of these methods are the prose of section 3; keep them.

Private names the old unit tests (`host/tests.rs`) reach through `use super::*;`: `registered(&Registration) ->
Result<Vec<(HookRef, HookInfo)>, String>` with `HookRef.id`, `Manifest::speaks(&[String]) -> Result<(), String>`,
`kind_name`, `EVENT_KINDS`, `abi::VERSION`, `MANIFEST`, `pack`, `ui_file`. If the old tests are kept in the same
location these names and shapes must be kept; the oracle plan (section 6) replaces them.

### 1.4 Users that fix names and shapes [source]

- `src-tauri/src/types_ts.rs:52`: `use mmk_ext::host::{HookInfo, Info as ExtensionInfo, Order as HookOrder, Page as
  ExtensionPage, Ui as ExtensionUi}`; requires the `TS` impls (feature `ts`) with the docs above.
- `src-tauri/src/config.rs:95`: `extension_order: mmk_ext::host::Order` (config is `Serialize`/`Deserialize`/`Default`).
- `src-tauri/src/ext.rs`: `Folders`, `Host`, `Info`, `Published`; `Host::load/none/list/ui_dirs/call`, `ui_file`; reads
  `Info.id/.version/.error/.enabled/.source`; `Published.ext/.topic/.json`.
- `src-tauri/src/tracker.rs`: `Host::process/event/flush/rewrite_message/rewritten_kinds/raw_kinds`, `Host::none()`.
- `src-tauri/src/engine.rs`: `Host::set_order`, `Host::load`, `Folders`, `list()`.
- `src-tauri/src/rebuild.rs`: `Folders { extensions, unpack, data }`, `Host::load`, `Host::order`, `Host::list`.
- `src-tauri/src/extra_dl.rs`: `zip_manifest(File)` and `zip_manifest(Cursor<&Vec<u8>>)` (reads `.id`, `.version`,
  `.contract`), and `pack(&dir, &zip)` in a test.
- `src-tauri/src/lib.rs`: `Host::none()`.
- `testkit/src/ext.rs`, `ext/tests/testkit_extensions.rs`: `Manifest::parse(bytes)` and `zip_manifest(Cursor<Vec<u8>>)`
  on testkit-made extensions (id `ok-1` etc., `ui.entry = "ui/index.js"`, one page `main`).
- Nothing outside the crate uses `mmk_ext::abi`, `mmk_ext::proto`, `Texts`, `MANIFEST`, `EVENT_KINDS`, `kind_name`,
  `Manifest` fields other than those listed, but they are public and must stay.

### 1.5 Unsafe contract [source]

Allocation rule: a `Buf` the backend writes into `*mut Buf` was allocated by the **backend's** allocator. The host
never turns it into a `Vec` and never frees it itself; it copies the bytes (`as_slice().to_vec()`) and then hands the
`Buf` **by value** to the backend's `mmk_ext_free`. The host's own `Buf::into_vec` is for code in the same library
(same allocator), e.g. a Rust backend that built it with `Buf::from_vec`.

Per call the host:

1. initialises `out = Buf::EMPTY` (null, 0, 0) and passes `&mut out`;
2. copies the bytes `out` designates (also when the status is an error; null means empty) into its own `Vec`;
3. calls `free(out)` **always**, also when `out` is still `EMPTY` (a backend's `free` has to accept a null `Buf`) and
   also after a null `new`;
4. only then looks at the status/handle.

Input pointers: `(ptr, len)` borrowed from a host `Vec<u8>` for the duration of the call only; for an empty message the
pointer is a dangling non-null pointer with length 0 (`Vec::as_ptr` of an empty vec), which can occur for a `Call` with
empty `method` and `json` (encodes to zero bytes). `ext` handle: opaque `*mut c_void` returned by `new`, passed
unchanged to `feed`, `call`, `drop`; `drop` is called exactly once per non-null handle (3.5).

---

## 2. Behaviour: `abi.rs`

| # | Rule | Tag |
|---|---|---|
| A1 | `Buf::from_vec(v)`: takes the vec apart without dropping it (`ManuallyDrop`): `ptr = v.as_mut_ptr()`, `len = v.len()`, `cap = v.capacity()`. An empty vec with no allocation yields a dangling non-null `ptr` with `len 0, cap 0` (not null). | source |
| A2 | `Buf::into_vec(self)`: if `ptr` is null returns an empty `Vec` (ignores `len`/`cap`); otherwise `Vec::from_raw_parts(ptr, len, cap)`. | source |
| A3 | `Buf::as_slice(&self)`: null `ptr` gives `&[]` (ignores `len`); otherwise `len` bytes at `ptr`. | source |
| A4 | The constants of 1.2 are the whole ABI: symbol names with trailing NUL; status codes 0/1/2; version 1. `FeedFn` and `CallFn` are the same type. | source |

---

## 3. Behaviour: `host/mod.rs`

### 3.1 Small helpers

| # | Rule | Tag |
|---|---|---|
| H1 | `valid_id(id)`: non-empty, `id.len() <= 64` (**bytes**), every byte is ASCII `a-z`, `0-9` or `-`. No other constraint (may start/end with `-`, `--` allowed). Non-ASCII fails (a multi-byte char has bytes outside the set). | source |
| H2 | `safe_path(rel) -> Option<PathBuf>`: `None` if `rel` is empty or if any component of `Path::new(rel).components()` is not `Component::Normal` (`..`, root, drive/prefix, and a **leading** `.`). Otherwise the path as given. Consequences, per platform: `a/./b` and `a//b` and `a/` are accepted (`std` normalises them away in `components()`); `./a` is rejected (leading `CurDir`); `/a` is rejected; on **Windows** `\` is a separator (`a\..\b` rejected, `C:x` rejected); on **Linux** `\` is an ordinary character (`a\..\b` accepted as one component). | source |
| H3 | `texts_have(texts, keys)`: takes the table of the first language **in `texts.values()` order** (BTreeMap: sorted by key, byte order) and returns the first key (in iteration order of `keys`) that is **non-empty** and not a key of that table, as `Err(format!("{k:?}: not a key of its locales"))`. Empty keys are skipped (a description may be empty; but also an empty `name` or page title passes). If `texts` is empty: `Err("locales: none")` (unreachable from `Manifest::check`, which fails earlier). `{k:?}` is Rust `Debug` for `str`: quoted, `\"` `\\` `\n` etc. escaped, printable non-ASCII left as is. | source |
| H4 | `kind_name(k)` maps each `Event.kind` variant to the snake_case field name of `mmk.proto`'s `Event.kind` oneof (`Status -> "status"`, `IdChanged -> "id_changed"`, ..., `CoreReset -> "core_reset"`), and `SelfIdentity -> "self_identity"`, which is **not** in `EVENT_KINDS` (the app's own, never given to extensions). The match is exhaustive over `mmk_proto::v1::event::Kind` (a new kind must fail to compile until named). | source |
| H5 | `EVENT_KINDS` = every `kind_name` except `self_identity`, each once, in the order listed in 1.3. | source |
| H6 | `kind_label(HookKind)`: `Listen -> "listen"`, `Preprocessor -> "preprocessor"`, `Middleware -> "middleware"`. | source |

### 3.2 Manifest: `Manifest::parse(json: &[u8]) -> Result<Manifest, String>`

Step 1, JSON: `serde_json::from_slice::<Manifest>(json)`; on error the string is `"manifest.json: "` + serde_json's
Display (underlying text, e.g. `manifest.json: missing field `id` at line 1 column 2`, `manifest.json: EOF while parsing a
value at line 1 column 0`, `manifest.json: duplicate field `contract` at line 1 column 119`, `manifest.json: invalid
value: integer `-1`, expected u32 at line 1 column 48`). Step 2, checks in the order below; the first failing one is the
error (exact text).

| # | Rule | Tag |
|---|---|---|
| M1 | Required keys: `id`, `name`, `version`, `contract` (u32), `locales`. Optional: `description` (default `""`), `abi` (u32), `backend`, `ui` (missing or `null` both give `None` for the `Option`s). Unknown keys ignored. `ui.entry` and `ui.pages` are required inside a given `ui`; a page needs `id` and `title`. Duplicate keys of a struct are an error (serde). Top level must be a JSON object. A UTF-8 BOM is not skipped (serde_json error). | source |
| M2 | Check 1: `!valid_id(id)` -> exact text `id {id:?}: only lower-case letters, digits and -` (e.g. `id "Bad_ID": only lower-case letters, digits and -`). | source |
| M3 | Check 2: `contract != mmk_proto::CONTRACT_MAJOR` -> `written for core contract {contract}, MMK has {CONTRACT_MAJOR}`. (Value today: 1.) | source |
| M4 | Check 3, backend/abi pairing: `backend` Some and `abi` None -> `a backend without the ABI it was built for`; `backend` None and `abi` Some -> `an ABI without a backend`; both Some and `abi != abi::VERSION` -> `backend built for ABI {v}, MMK has {abi::VERSION}`. `"abi": null` counts as missing. | source |
| M5 | Check 4, only if `ui` is Some: `safe_path(ui.entry)` is `None` -> `ui.entry {entry:?}`; then the **first** page (in order) with `!valid_id(page.id)` -> `page id {id:?}: only lower-case letters, digits and -`. Duplicate page ids, empty `pages`, empty page title are accepted. | source |
| M6 | Check 5: `backend` None and `ui` None -> `neither a backend nor a ui`. | source |
| M7 | Check 6, locales shape: no language -> `locales: none (what it shows is a key of its texts)`. Let `first` = the first language in sorted (byte) order, `table` its keys. For each `(lang, t)` in sorted order (including `first` itself, trivially fine): (a) the first key of `t` (sorted) not in `table` -> `locales: {k:?} is in {lang} and not in {first}`; else (b) the first key of `table` (sorted) not in `t` -> `locales: {k:?} is in {first} and not in {lang}`. `first`/`lang` are printed with Display (no quotes). So all languages must have exactly the same key set. Values (texts) are unconstrained. Duplicate language or key names in the JSON: the later wins (BTreeMap insert) 「推論」 (serde_json map deserialisation; not shown by the code). | source |
| M8 | Check 7: `texts_have(locales, [name, description, page titles in order])`; first offending key gives `{k:?}: not a key of its locales` (H3). The empty strings are skipped, so `name: ""` passes. | source |
| M9 | Not checked anywhere in `parse`: `version` syntax (any string, even empty), `name` non-empty, `backend` content (only checked at load, 3.7), existence of `ui.entry` file, and `abi`/`contract` ranges beyond u32. | source |
| M10 | `Manifest::speaks(languages)`: the first element of `languages` (slice order) that is not a key of `locales` -> `Err("locales: no {l}")` (Display, no quotes); empty slice or all present -> `Ok`. Private; used by `load`. | source |

### 3.3 Files: zip reading, unpacking, packing, page files

| # | Rule | Tag |
|---|---|---|
| F1 | `read_dir_manifest(dir)`: reads `<dir>/manifest.json` (`std::fs::read`); read error -> `manifest.json: {io error}` (underlying OS text, e.g. `manifest.json: No such file or directory (os error 2)`); then `Manifest::parse`. Returns `(manifest, dir.to_path_buf())`. | source |
| F2 | `zip_manifest(zip)`: `ZipArchive::new` error -> `not a zip: {zip error}` (underlying, e.g. `not a zip: invalid Zip archive: Could not find EOCD`). `by_name("manifest.json")` — exact, case-sensitive, top level only — any error at all (missing, encrypted, ...) -> exact text `no manifest.json at the top of the zip`. Read error -> the bare `io::Error` Display (no prefix). Then `Manifest::parse`. Nothing is unpacked or written. | source |
| F3 | `unpack(path, root)` (private) steps, in order: (1) `File::open(path)`; error -> bare io Display. (2) `ZipArchive::new`; error -> `not a zip: {e}`. (3) manifest as in F2 (same messages; read error bare), `Manifest::parse` (messages as in 3.2). (4) `dir = root.join(manifest.id)`; if `dir.exists()` -> `remove_dir_all(dir)`, error -> `clearing {dir.display()}: {e}`. (5) `create_dir_all(dir)`, error -> `{dir.display()}: {e}`. (6) entries `0..len` in archive order: `by_index(i)` error -> bare zip error Display; `entry.enclosed_name()` is `None` -> exact text `{entry.name()} points outside the zip's folder` (raw name from the archive); `to = dir.join(rel)`; if `entry.is_dir()` (name ends with `/` or `\`) -> `create_dir_all(to)` (error bare); else `create_dir_all(to.parent())` (error bare), `File::create(to)` (error `{to.display()}: {e}`), copy content (error `{to.display()}: {e}`). (7) `Ok((manifest, dir))`. | source |
| F4 | `enclosed_name` (zip 2.6.1): `None` if the name contains NUL, or has a root/drive/prefix component, or a `..` that would climb above the root (depth counted over components: `Normal` +1, `ParentDir` -1, `CurDir` 0; negative -> None). Otherwise **the path as stored, not normalised**: `a/../b.txt` is accepted and written to `<dir>/b.txt` after creating `<dir>/a`; `..` that stays inside is therefore allowed. The check is purely on names; symlink entries are written as ordinary files holding the link text; no permission bits are applied. Absolute names (`/etc/x`) are refused (`... points outside the zip's folder`). | source (zip lib read) |
| F5 | Order effects of F3 that are observable on disk: the target folder `<root>/<id>` is **cleared before** any entry is checked; entries are extracted one by one, so when entry k is refused, entries `0..k` stay on disk and later ones are not written (run: `manifest.json`, `ok.txt` written; `../../evil.txt` refused; `later.txt` absent). The previous contents of `<root>/<id>` are gone. Nothing outside `<root>/<id>` is deleted or written (only `<root>` and its parents are created as needed). The zip is **always** unpacked, even when the extension is then rejected as a duplicate id, disabled, or lacking a language (3.7). | source (run) |
| F6 | `ui_file(dir, rel)`: `safe_path(rel)?` (H2; `None` -> `None`), `std::fs::read(dir.join(p))` (any error, including "is a directory", -> `None`), returns `(bytes, mime(rel))`. `rel` is not canonicalised, symlinks are followed, no check that the final path is inside `dir` beyond H2. | source |
| F7 | `mime(path)`: take the text after the **last `.`** (`rsplit('.').next()`; if there is no dot the whole string), ASCII-lowercase it: `js`,`mjs` -> `text/javascript`; `css` -> `text/css`; `json` -> `application/json`; `html` -> `text/html`; `svg` -> `image/svg+xml`; `png` -> `image/png`; `jpg`,`jpeg` -> `image/jpeg`; `webp` -> `image/webp`; `woff2` -> `font/woff2`; else `application/octet-stream`. It looks at the whole `rel`, so a file literally named `json` yields `application/json`, and `a.js/` (trailing slash) yields octet-stream. | source (run) |
| F8 | `pack(dir, to)`: (1) `read_dir_manifest(dir)` first — its error is returned and **no zip file is created**. (2) `File::create(to)`; error -> `{to.display()}: {e}`. (3) Collect files: depth-first with an explicit stack over `read_dir` (entry errors skipped via `flatten`; a `read_dir` error -> `e.to_string()`); an entry is a "directory" if `Path::is_dir()` (follows symlinks) else it is a file (so broken symlinks and special files are listed as files and fail at open). Empty directories are **not** stored. (4) Sort the file list as `Vec<PathBuf>` (component-wise comparison: `ui/z/a` sorts **before** `ui.txt`; uppercase before lowercase; run: `["B","a b","manifest.json","ui/i.js","ui/z/a","ui.txt"]`). (5) For each: name = components joined with `/` (each `to_string_lossy`), `start_file(name, Deflated, default `SimpleFileOptions`)`, copy file bytes. Errors of those steps -> `e.to_string()`. (6) `finish()`. Returns the manifest read in step 1. Compression method Deflated; times/permissions are the library defaults (so output bytes are not reproducible across runs; compare by entry names and contents). | source (run) |
| F9 | `pack` quirks: the target file is created **before** the walk, so a `to` inside `dir` gets listed and packed into itself; on a failure after step 2 a partial zip stays on disk. The manifest need not be first in the archive. | source |

### 3.4 Internal state of `Host` [source]

Private fields (names free, semantics fixed):

- `exts: Vec<Loaded>`: one per accepted directory entry, in the processing order of 3.7, whether usable or not. `Loaded`
  = `{ info: Info, dir: PathBuf (the extension's files; empty path for a broken entry), backend: Option<Backend> }`.
- `listen`, `preprocessors`, `middleware`: `Vec<HookRef>` per kind. `HookRef` = `{ ext: index into exts, id (as registered),
  key = "<ext id>/<hook id>", loaded: usize (global registration counter), kind, events: set of kind names, opcodes: set
  of u32, pending: Vec<Item> (listen only) }`.
- `raw: HashSet<u32>` = union of opcodes of all **listen and middleware** hooks registered; `pre: HashSet<u32>` = union of
  opcodes of all **preprocessors**. They only grow (also after a backend failed).
- `published: Vec<Published>`: filled by any backend call, emptied by `flush`.

### 3.5 Backend: loading, invoking, dropping

`Backend::load(path, init)` (unsafe, private), in this order; **every** error path drops the library handle (it is
unloaded) and, if `new` had already returned a non-null handle, calls `drop(handle)` first (3.5.3):

| # | Rule | Tag |
|---|---|---|
| B1 | `libloading::Library::new(path)`; error -> `loading {path.display()}: {e}` (the `e` is libloading's/the OS's text: underlying, platform dependent, e.g. glibc's `cannot open shared object file: No such file or directory`; in the sandbox where the vectors were run it was `dlopen failed`). | source |
| B2 | Look up and **call** `mmk_ext_abi` first. Lookup failure -> exact `no mmk_ext_abi`. `v = abi()`; if `v != 1` -> exact `backend has ABI {v}, MMK has 1`. No other symbol is looked at before this check. | source (run) |
| B3 | Then look up, in this order, `mmk_ext_new`, `mmk_ext_feed`, `mmk_ext_call`, `mmk_ext_free`, `mmk_ext_drop`; the first missing one -> exact `no {name}` (name without the NUL, e.g. `no mmk_ext_feed`). Functions are copied out of the `Symbol`s; the `Library` is kept alive in the `Backend`. | source |
| B4 | `bytes = Init.encode_to_vec()`; `out = Buf::EMPTY`; `ext = new(bytes.ptr, bytes.len, &mut out)`; copy `out`'s bytes (`as_slice().to_vec()`); `free(out)` (always, B-rule in 1.5). | source |
| B5 | `ext` null: error text = the copied bytes as lossy UTF-8; if that text is empty -> exact `the backend did not start`. `drop` is **not** called. | source (run) |
| B6 | `ext` non-null: the copied bytes are decoded as a `Registration` (prost); decode error -> `bad Registration: {prost error}` (underlying, e.g. `bad Registration: failed to decode Protobuf message: invalid varint`); `drop(ext)` is then called (the `Backend` value is dropped). Empty bytes decode as zero hooks (success). | source (run) |
| B7 | `Init` content (set by `Host::load`, 3.7): `id` = manifest id; `data_dir` = `<Folders.data>/<id>` printed with `Path::display()` (lossy); `contract_major` = `mmk_proto::CONTRACT_MAJOR`; `contract_minor` = `mmk_proto::CONTRACT_MINOR`; `app_version` = the argument. Encoded with prost (fields 1..5, defaults omitted). | source |

`Backend::invoke(f, msg) -> Result<Vec<u8>, (String, bool)>` (feed and call share it):

| # | Rule | Tag |
|---|---|---|
| I1 | `out = EMPTY`; `code = f(ext, msg.ptr, msg.len, &mut out)`; copy bytes; `free(out)`; always in this order. The host does not wrap the call in `catch_unwind`: a Rust panic escaping a backend's `extern "C"` function is not handled by the host (the backend is expected to catch it and return `PANICKED`; the release profile has `panic = "abort"`). | source |
| I2 | `code == 0` (`OK`) -> `Ok(bytes)`. Any other code -> `Err((String::from_utf8_lossy(bytes), code == 2))`: `FAILED (1)`, `PANICKED (2)` and **any other value** (e.g. 7, negative) are all errors, with the bytes read as a UTF-8-lossy message (possibly empty); only exactly `2` sets the panicked flag. | source (run) |

`3.5.3` Dropping: `Drop for Backend` calls `drop(ext)` exactly once (when the `Backend` value goes away); the
`Library` field is declared first among the fields and is dropped **after** the `Drop::drop` body returned, so the
library is unloaded after `mmk_ext_drop` ran. A `Backend` goes away: when `Loaded::fail` runs (panic, below), when a
load step after `new` fails (B6, 3.7 hook checks), or when the `Host` is dropped.

### 3.6 `registered(&Registration)` (hook checks, private)

Walks `r.hooks` in order; **first** failure aborts with that hook's error. Per hook, checks in this order:

| # | Check | Exact text | Tag |
|---|---|---|---|
| R1 | `id` is empty, or already seen among **earlier hooks of this registration** | `hook {id:?}: an id of its own needed` | source (run) |
| R2 | `HookKind::try_from(h.kind)` fails (value not 0/1/2) | `hook {id:?}: no kind {n}` (`n` = the integer) | source |
| R3 | each entry of `events`, in order: not one of `EVENT_KINDS` (exact, case-sensitive; `self_identity` is rejected too) | `hook {id:?}: no fact kind {k:?}` | source |
| R4 | `name` is empty | `hook {id:?}: a name needed (a key of its locales)` | source |
| R5 | kind is `Preprocessor` and `events` is non-empty | `hook {id:?}: a preprocessor gets game messages only` | source |

Result per hook: `HookRef { events: set of the kind names (dedup), opcodes: set of raw_opcodes (dedup), pending: [] }` and
`HookInfo { key: "" (filled by load), kind: kind_label, name, description }` (description copied as is, may be empty).
The empty-events/empty-opcodes hook is legal (never fed). Listen/middleware may name opcodes, a preprocessor only
opcodes. The result keeps the registration order.

### 3.7 `Host::load(f, app_version, languages, off, order) -> Host`

Never fails; every problem becomes an `Info.error`.

| # | Rule | Tag |
|---|---|---|
| L1 | `read_dir(f.extensions)`: error (missing folder, not a directory, no permission) -> an **empty** host (no `list()` entries). Individual entry errors are skipped. | source |
| L2 | Entries are sorted as `Vec<PathBuf>` (`paths.sort()`): component-wise, ie. by file name compared as bytes (Linux; `Z` < `a`, `U.ZIP` < `Zdir` < `a.zip`, `ui` < `ui.txt`-style prefix shorter first). This is the load order and `list()` order. On Windows the comparison is by the WTF-8 bytes of the name, not case-insensitive 「推論」. | source (run) |
| L3 | `unpack_inside` is computed **once** before the loop: `real(f.unpack).starts_with(real(f.extensions)) \|\| f.unpack.starts_with(f.extensions)`, where `real(p)` = `fs::canonicalize(p)` or `p` itself if that fails (e.g. the folder does not exist yet), and `starts_with` is `Path::starts_with` (whole components; a path equal to the folder counts as inside). | source (run) |
| L4 | For each path: `is_zip` = extension equals `zip` ASCII-case-insensitively (`a.ZIP` yes; also a **directory** named `x.zip`). If not a zip and `<path>/manifest.json` is not a file (`is_file`, follows symlinks) -> **skipped silently** (not listed). | source |
| L5 | `file_name` = last path component, lossy; `source` = `path.display()` where `path` = `<f.extensions>/<name>` exactly as joined (no canonicalisation). | source |
| L6 | Read step: zip and `unpack_inside` -> error exact `not unpacked: the unpack folder {f.unpack.display()} is inside the extensions folder` (nothing is opened or unpacked); zip otherwise -> `unpack(path, f.unpack)` (F3); a folder -> `read_dir_manifest(path)` (F1). Folder extensions are used in place: `dir` = `path`. Zip: `dir` = `<f.unpack>/<id>`. | source (run) |
| L7 | On a read error: push a **broken** entry (below) with that error and continue. | source |
| L8 | Duplicate id: ids of successfully read manifests are kept in a set (also of entries later disabled or failed); a manifest whose id is already in the set -> broken entry with exact error `another extension already has id {id}` (Display). The first in sorted order wins. (The duplicate zip was already unpacked, F5, into the same `<unpack>/<id>` as the winner when the winner is also a zip: see Suspicions.) | source (run) |
| L9 | A broken entry: `Info { id: file_name, name: file_name, version: "", description: "", source, ui: None, enabled: true, hooks: [], error: Some(e), locales: {} }`, `dir` = empty path, no backend. | source |
| L10 | A good entry starts as `Info { id, name, version, description (from manifest), source, ui: manifest.ui.clone(), enabled: !off.contains(&id) (exact string match), hooks: [], error: manifest.speaks(languages).err(), locales: manifest.locales.clone() }`. | source |
| L11 | If `!enabled` or `error.is_some()` (a language is missing): push and continue — no data folder is created, no library is touched. Both can hold (enabled false and error Some). | source (run) |
| L12 | Backend (only when `manifest.backend` is Some): first `create_dir_all(<f.data>/<id>)` with the result **ignored** (done even if the backend name is bad or the library fails to load). Then: `backend` must be a bare file name: `safe_path(name)` is Some **and** has exactly one component, else error exact `backend {name:?}: a file name only` (`a/b`, `..`, `/x`, `` all fail; `b/` and `b/.` pass as one component). Library path = `<dir>/` + `libloading::library_filename(name)` (Linux `lib<name>.so`; Windows `<name>.dll`; macOS `lib<name>.dylib` 「推論」 for the libloading rule), loaded with B1-B6. | source (run) |
| L13 | After a successful `Backend::load`: `registered(&reg)` (3.6) — its error is the extension's error, and the backend is dropped (B-drop: `mmk_ext_drop` runs, library unloaded). Then `texts_have(manifest.locales, [for each hook in order: name, description])` (H3) — first offender `{k:?}: not a key of its locales`, backend dropped likewise. | source (run) |
| L14 | If the backend phase fails the extension stays in the list with `error = Some(text)`, no backend, `hooks = []`, and **none of its hooks is registered** (all-or-nothing). `enabled` stays as computed. | source (run) |
| L15 | On success: `i` = index the entry will have in `exts`; for each hook in registration order: `ext = i`, `key = "<manifest id>/<hook id>"`, `loaded` = number of hooks registered so far over all kinds and all extensions (0, 1, 2, ...), `info.key = key`; push `info` onto `Loaded.info.hooks` (registration order, all kinds mixed) and the `HookRef` onto its kind vector; opcodes of a **listen or middleware** hook are added to `raw`; opcodes of a **preprocessor** to `pre`. | source (run) |
| L16 | After the loop: `set_order(order)` (3.8). A manifest with a `backend` but whose library is fine and `registered` empty is a valid backend-only extension with no hooks. | source |
| L17 | Entries are pushed in processing order, so `exts` order = sorted directory order and `list()` returns that order, including broken and disabled ones. | source |

### 3.8 Ordering API

| # | Rule | Tag |
|---|---|---|
| O1 | `set_order(order)`: stable sort of `preprocessors` by `(position of key in order.preprocessor, loaded)` and of `middleware` by `(position in order.middleware, loaded)`; a key not listed has position `usize::MAX`; the **first** occurrence counts for a duplicated key; keys naming no hook of that kind are ignored. It re-sorts from the load order each time (not relative to the previous order). `listen` is never reordered (load order). | source (run) |
| O2 | `order()` returns the current `preprocessors` and `middleware` keys in run order (including hooks of backends that have since failed). | source |
| O3 | `list()` = clones of every `Loaded.info` in `exts` order, reflecting later runtime changes of `error`. | source |
| O4 | `rewrites(op)` = `pre.contains(op)`; `wants_raw(op)` = `raw.contains(op)`; `rewritten_kinds()` / `raw_kinds()` = the set sorted ascending, as `Vec<u32>`. Sets never shrink at runtime. | source |
| O5 | `ui_dir(id)`: the `dir` of the **first** `Loaded` with `info.id == id` **and** `info.ui.is_some() && enabled && error.is_none()`; else `None`. `ui_dirs()`: map of id -> dir for all entries satisfying that filter. A zip's `dir` is the unpack folder, a folder extension's its own path. A runtime failure that sets `error` (3.9) removes the extension from these answers from then on. | source (run) |

### 3.9 Runtime: feeding the backends

Common helper `call_backend(l, input_bytes, published)` (private): `None` if `l.backend` is None; else `invoke(feed)`:

| # | Outcome | Effect | Tag |
|---|---|---|---|
| C1 | `Ok(bytes)` decodes as `Output` | every `Output.publish` item is appended to `published` as `Published { ext: l.info.id, topic, json }` **before** returning (the item list is emptied from the returned `Output`); returns `Some(output)` | source (run) |
| C2 | `Ok(bytes)` does not decode | `l.info.error = Some("bad Output: {prost error}")`; returns `None`; **backend kept** | source |
| C3 | `Err((e, false))` (FAILED or any non-0/2 code) | `l.info.error = Some(e)` (the lossy text, possibly empty); returns `None`; **backend kept** and still used by later calls; `error` is overwritten by later failures and never cleared by a later success | source (run) |
| C4 | `Err((e, true))` (PANICKED) | `Loaded::fail("panicked: " + e)`: backend set to `None` (so `mmk_ext_drop` runs and the library is unloaded **now**) and `error = Some("panicked: {e}")`; returns `None` | source (run) |

`Input` for hooks: `Input { items, kind: <HookKind as i32>, hook: <hook id> }`, `Item` = `Event(event)` or `Raw(RawMessage)`
(prost field order and default omission as generated). `RawMessage { t, flow: Some(flow), opcode, body (empty if the body
was unreadable), unreadable: body.is_none() }`.

**`event(e)`**: for each listen hook in order: if the hook wants the event (`e.kind` is Some and its `kind_name` is in the hook's
set; `kind None` never matches) and its extension still has a backend, push `Item::Event(e.clone())` onto its `pending`.

**`process(raw, evs)`** [source]:

1. `raw` Some `(t, flow, opcode, body)` counts only if `wants_raw(opcode)`; then it becomes a `RawMessage` (as above).
   Otherwise treated as `None`.
2. If a message remains: every **listen** hook whose `opcodes` contain it and whose extension has a backend gets
   `Item::Raw(msg)` pushed on `pending` (immediately, before middleware, regardless of what middleware does).
3. If no message remains **and** `evs` is empty: return.
4. For each **middleware** hook in run order: skip if its backend is None. `gets_raw` = the message if the hook's opcodes
   contain its opcode. `at` = index in `evs` (current content) of the first event the hook wants. If `at` is None and
   `gets_raw` is None: skip. Else: items = `[Raw(msg)]` if `gets_raw`, followed by the wanted events in their order;
   `evs` is split by stable partition into `taken` (wanted) and `kept` (not wanted); one `feed` call (`kind =
   Middleware`, `hook = id`). Result events `passed` = the output's `events` (may be empty: they are deleted) when the
   call returned `Some`, else `taken` unchanged (failure leaves them as they were). New `evs` = `kept[..p] ++ passed ++
   kept[p..]` with `p = min(at.unwrap_or(kept.len()), kept.len())` (the first wanted event's original index, which
   equals the number of unwanted events before it; at the end if there was none). The next hook sees this result.
   Output `messages` are ignored. Events passed on need not be of the kind the hook registered; later hooks can take them.
5. A hook that failed non-fatally (C3) is still called for later messages; a panicked one (backend None) is skipped.

**`flush()`** [source]: for each listen hook in order: `pending` empty -> skip (nothing is called). Else take `pending`
(it is cleared **even if** the backend is gone, in which case the items are discarded); `feed` with `kind = Listen`, `hook`
= id; the `Output` is dropped except for its `publish`. Finally returns all of `published` (including what
`rewrite_message`, `process` and the listen calls appended since the last flush), in append order, and empties it.
Hooks of one extension are separate calls (one per hook with pending items). Listen hooks are called in `listen` order
(= load order).

**`rewrite_message(t, flow, opcode, body)`** [source]:

1. `msgs = [RawMessage{ t, flow, opcode, body or empty, unreadable: body.is_none() }]`.
2. For each preprocessor in run order: skip if its backend is None (checked once, before its loop) or no message in
   `msgs` has an opcode in the hook's `opcodes`. Otherwise build `out` by walking `msgs` in order: a message whose opcode
   is **not** in the hook's set passes through unchanged; one that is gets one `feed` call (`kind = Preprocessor`, `hook`,
   one `Raw` item holding it). On `Some(output)` the output's `messages` replace it (in order, each with
   `unreadable = false`; zero messages deletes it; `t`, `flow` of replacements are whatever the backend gave); on `None`
   (failure, or the backend already panicked earlier in this loop) the message passes through as it was (keeping its
   `unreadable`). `msgs = out`. The output's `events` are ignored; its `publish` goes to `published`.
3. Result: `msgs` with `unreadable == false`, as `(opcode, body)` pairs, in order. With no preprocessor involved this is
   `[(opcode, body)]` for a readable message and `[]` for `body: None` (even when `rewrites(opcode)` is false: the function
   does not test it).

**`call(id, method, json) -> Result<String, String>`** [source]:

1. First `Loaded` with `info.id == id` (ids include broken entries' file names); none -> exact `no extension {id}`.
2. Its backend is None -> exact `{id} has no backend running` (disabled, errored at load, broken, panicked all give this).
   `enabled` and `error` are **not** consulted: an extension with a recorded non-fatal error and a live backend can be called.
3. `Call { method, json }` encoded, `invoke(call)`. `Ok(bytes)`: decoded as `CallReply`; the reply's `json` is returned;
   decode error -> `bad CallReply: {prost error}` (does **not** touch `info.error`). `Err((e, true))`: `Loaded::fail("panicked: {e}")`
   and the call returns `Err(e)` (without the prefix). `Err((e, false))`: returns `Err(e)` (lossy text, may be empty);
   `info.error` is **not** set (unlike feed failures).

### 3.10 Threading, order of destruction

| # | Rule | Tag |
|---|---|---|
| T1 | All methods take `&self`/`&mut self`; the host has no internal lock. A backend is never called by two threads at once only because the app wraps the host in a mutex; `Backend` is `Send`. Two calls from different threads must not overlap. | source |
| T2 | Dropping a `Host` drops `exts` in order: for each entry with a backend, `mmk_ext_drop(ext)` then library unload; so backends are dropped in load (list) order. No other state drops anything. `Loaded::fail` drops at the moment of failure. | source (run) |
| T3 | `Host::load` has no global state: two hosts may coexist; the same library file loaded twice is the OS's refcounted handle (not tested). | 「推論」 |

### 3.11 Platform differences [source unless marked]

- Library file: Linux `lib<name>.so`, Windows `<name>.dll`, macOS `lib<name>.dylib` (libloading's `library_filename`; the
  Windows/macOS spelling 「推論」 as not read here). The app only runs on Windows; the CI mutation job runs `mmk-ext` on Linux.
- `safe_path` and `valid_*` differences: H2.
- `canonicalize` on Windows yields `\\?\` verbatim paths; a missing `unpack` folder falls back to the raw path, so the
  canonical comparison then fails and only the lexical `starts_with` of L3 protects 「推論」.
- Text of OS/library errors (`dlopen`, `os error N`, zip's `i/o error`) differs per platform and is underlying.
- A directory named `x.zip` fails with an OS-dependent text (Linux: `not a zip: i/o error`; Windows: probably a bare
  access error from `File::open`).

---

## 4. Suspicions (describe; do not fix)

1. **Zip unpack is not atomic.** The `<unpack>/<id>` folder is deleted first; a failing entry leaves a half-extracted
   folder and the previous good copy is gone (F5). The extension is listed broken but its folder exists.
2. **Duplicate ids share a folder.** Two zips with the same id both unpack into `<unpack>/<id>`; the second clears and
   overwrites the first's files while the first (winner) is the one listed/loaded (L8). On Windows the clearing may fail while the
   first's backend DLL is loaded. A folder extension with the same id as a zip is unaffected (it lives elsewhere) but
   the zip's unpack still happens.
3. **Stale unpack folders** are never removed; `Folders.unpack` doc says "its contents are replaced" but only `<id>` is.
4. **Non-fatal feed failure keeps the backend and records `error`**, which (a) hides the page (`ui_dir(s)` filter) from
   then on, (b) is overwritten by later failures, (c) is never cleared, (d) does not stop the backend being fed or called.
   `call` failures do not record `error` at all; `call`'s panic path returns the text without the `panicked: ` prefix
   that `error` carries.
5. **`call` ignores `enabled`/`error`** and finds broken entries by file name: a broken `foo` entry listed before a good
   id `foo` would shadow it (`has no backend running`).
6. **Opcode sets never shrink**: after a backend panics, `raw`/`pre` still include its opcodes, so the core keeps being
   asked for and rewriting those kinds; `order()` still lists its hooks.
7. **`flush` discards the pending items** of a hook whose backend is gone (intended probably), but `event`/`process` stop
   pushing only once the backend is `None`, so items pushed before the failure are dropped silently.
8. **`mime` uses the whole `rel` when there is no `.`**, so a file named `json`, `js`, `css` gets that MIME type; the
   extension is also taken from the last dot even if it is in a folder name followed by nothing (`a.js/`).
9. **`ui_file` follows symlinks/junctions** and does not canonicalise, so a folder extension with a link can serve files
   outside it; `safe_path` is only textual. On Linux `\` is not a separator, so `a\..\b` is a valid entry/backend
   there but not on Windows (platform-dependent validation).
10. **`ui.entry` is validated textually but never checked for existence**; page ids need not be unique; empty `name`,
    `version`, page `title` are accepted (empty strings are skipped by `texts_have`).
11. **`unpack_inside` is evaluated once** and (on a first run, when `unpack` does not exist) the canonical comparison
    silently degrades to the lexical one; `unpack == extensions` counts as inside.
12. **`new` returning non-null with a bad `Registration`** still gets `drop` called, but `new` returning null never gets
    one (so a backend must clean up after itself on null). The `Buf` given to `free` can be `EMPTY`.
13. **No `catch_unwind` on the host side**; PANICKED depends on the backend having caught it. A backend panicking across
    `extern "C"` aborts the process (since Rust 1.81 for `extern "C"`).
14. **`pack` creates the zip before walking** (a target inside `dir` is packed into itself; failures leave a partial
    file), omits empty directories, follows symlinked directories, and its output is not reproducible byte-wise.
15. **Data folder creation errors are ignored** (`let _ = create_dir_all`), and it is created before the backend name
    is validated and even when the library then fails.
16. **`speaks()` only reports the first missing language**; `load` evaluates it for disabled extensions too (then `error` is set although `enabled` is false).
17. **Failure to decode `Output` is recorded as `error` but the backend keeps running** (like C3); `Output.events` of a
    preprocessor or listen hook and `Output.messages` of non-preprocessors are silently ignored.
18. Doc comment of `rewrite_message` says "one that fails passes on what it was given": true per message, but a panic in
    the middle also makes the **remaining** messages of the same loop pass through without a call.

## 5. Refactor ideas (for later, NOT now)

- Split `host/mod.rs` into `manifest`, `files` (zip/pack/ui_file), `backend` (FFI) and `host` (hooks); make `Backend` own
  a typed `Registration`.
- Unpack into a temp sibling folder and rename atomically; name the folder from the zip's id plus a hash to avoid shared
  folders; delete unpack folders of zips no longer present.
- One "extension state" enum (`Ready`, `Disabled`, `Failed(reason)`, `Panicked`) instead of `error: Option<String>` plus
  `backend: Option<..>`; decide whether non-fatal feed errors are recorded or logged.
- A single failure-handling function for `call` and `call_backend`.
- Validate `backend` and `ui.entry` in `Manifest::check` (and existence of the entry); make `mime` look at the file
  name's extension only.
- Typed error enum with `Display` giving today's exact strings; return `Result<Backend, LoadError>`.
- Remove sets `raw`/`pre` on failure; make `Hook` ids typed.
- A safe `Backend` wrapper test double (trait over the six functions) to test host logic without a `cdylib`.

## 6. Oracle plan

A comparison harness (old `oracle_v0` copy in `ext/tests/oracle_v0/` vs new, as `spec/README.md` says) needs the same
inputs for both. Pure parts (manifest, `safe_path` through `ui_file`/`parse`, `registered` through load, zip/pack/unpack,
`mime`, ordering) can be compared with temp folders and the testkit's `ext::files/zip_bytes` plus hand-made zips. The loading
and call paths **need a real shared library**, so a **small `cdylib` test backend is needed**.

### 6.1 Test backend crate

- Layout: new workspace member `testkit-backend/` (crate `mmk-test-backend`, `publish = false`, `crate-type =
  ["cdylib"]`, depends on `mmk-ext` **without** the `host` feature for `abi::Buf` and the prost `proto` types). Add it to
  `[workspace].members`. (A crate under `ext/tests/` would have to be excluded from the workspace; a member is simpler.)
- Build for tests: a helper in `mmk-testkit` (`testkit/src/ext.rs`, behind a `cdylib` helper fn) runs once per process
  (`OnceLock`) `cargo build -p mmk-test-backend --message-format=json [--profile <same>] [--features <variant>]
  --target-dir <target>/backend-<variant>` and takes the `cdylib` file from the `compiler-artifact` message; env
  `MMK_TEST_BACKEND_DIR` can override with a prebuilt folder (for CI sharding). Then the test copies the file into the
  extension folder as `lib<name>.so` / `<name>.dll` (the spec's library file naming) next to a manifest with `"backend":"<name>","abi":1`.
- Variants through cargo features (the `abi` function takes no argument, so they must be separate builds; each variant
  has its own target dir so they do not overwrite): `abi2` (returns 2), `no-abi`, `no-new`, `no-feed`, `no-call`,
  `no-free`, `no-drop` (omit that exported symbol). The default build exports all six with ABI 1.
- Behaviour switches in the default build, driven by the **inputs** (so no globals): `Init.id` prefix selects `new`'s
  behaviour; the `Hook.id` / `Call.method` select feed/call behaviour:
  `ok` (valid registration of hooks listed in the id after a marker, or a fixed set), `nullnew` (returns null with a text
  in `out`), `nullempty` (null, nothing in `out`), `badreg` (non-null with garbage bytes), `dup` (two hooks same id),
  `badname`, `badkind`, `badevent`, `pre-with-events`, `nokey` (hook name that is not a locale key), `feed-fail`
  (FAILED + text), `feed-panic` (PANICKED + text), `feed-garbage` (OK + undecodable bytes), `feed-code7` (code 7 + text),
  `feed-empty-fail` (FAILED, no `out`), `echo` (Output echoes the input: middleware returns the events twice; preprocessor
  returns the raw message with `!` appended twice; every call also publishes `topic`/`json` with item counts),
  `drop-events` (middleware returns none), `call-echo` (`CallReply.json = Call.json`), `call-fail`, `call-panic`,
  `call-garbage`, `call-code7`, `call-silent`.
- Trace: each exported function appends a line (`new <id> <data_dir> <contract> <app>`, `feed <hook> <kind> <items>`,
  `call <method>`, `free <null?> <len>`, `drop <id>`) to `<data_dir>/trace.txt` (data_dir comes in `Init`; the handle
  stores it), plus raw dumps of the bytes it received in `<data_dir>/in-<n>.bin`. The comparison asserts equal traces
  (this shows Init bytes, Input encoding, free-always, drop-once and drop order, with one `Host` per implementation and
  separate data folders).
- Allocation: the backend allocates its answers with `Buf::from_vec` and frees in `mmk_ext_free` (`into_vec`), so a host
  that frees with its own allocator would corrupt; a variant `leak-check` counts live buffers in the trace.

### 6.2 Observable behaviours to compare

1. `list()` as a whole (JSON of `Vec<Info>`): ids, names, `error` texts, `enabled`, `hooks`, `ui`, `locales`, order.
2. Manifest errors for generated JSON (every check of M2-M8, malformed JSON through the underlying texts), `speaks`.
3. Directory handling: sorting, skipping, `.zip` case, folders with/without manifest, dir named `x.zip`, missing/unreadable
   extensions folder, symlinks.
4. Unpack: tree of `<unpack>` after load (names, bytes), after refusals (partial tree), with duplicate ids, disabled, language
   errors, `unpack_inside`; the error texts; `pack` entry names/contents (not bytes) and errors; `zip_manifest` errors.
5. `ui_dir`, `ui_dirs`, `ui_file` (incl. `..`, `./`, `//`, directories, mime for dotted/undotted names).
6. Backend load: each of B1-B6, L12-L15 (library path, naming, data folder creation, the trace of `new`/`free`/`drop`),
   hook errors R1-R5 and text-key errors, `order()` after `set_order` with listed/unlisted/duplicate/foreign keys.
7. Runtime: `rewrite_message`, `process`, `event`, `flush`, `call` as state machines (random sequences of the operations
   with random event kinds and opcodes), comparing returned values, `published` order, `list()` after each step
   (including `error` after C2/C3/C4), `rewrites/raw_kinds/rewritten_kinds/wants_raw`, and traces of what the backend
   received (bytes of `Input`/`Call`).
8. Drop: trace order when a `Host` is dropped, when a panic happens, and when a load step fails after `new`.
9. Thread: `Host: Send`, not `Sync` (compile-time check).
10. Generated TypeScript of `ExtensionInfo`, `ExtensionUi`, `ExtensionPage`, `HookInfo`, `HookOrder` (the existing
    `types.ts` check) and serde JSON of `Info`/`Order`/`Manifest`.

## 7. Test vectors

`L` = `languages ["zh-TW","ja","en"]` unless stated. Locales used: each language `{"n":"a","t":"b"}`; manifest = `{"id":ID,
"name":"n","version":"1","contract":1, ...,"locales":{...}}`. All "run" unless marked.

| # | Input | Result |
|---|---|---|
| V1 | `Manifest::parse(b"")` / `b"{}"` / `{"id":"x"}` | `Err("manifest.json: EOF while parsing a value at line 1 column 0")` / `Err("manifest.json: missing field `id` at line 1 column 2")` / `Err("manifest.json: missing field `name` at line 1 column 10")` |
| V2 | id `Bad_ID`, `""`, 65 x `a`, `é`; 64 x `a` | the first three and `é`: `Err("id \"...\": only lower-case letters, digits and -")`; 64 x `a` passes the id check |
| V3 | contract 2 | `Err("written for core contract 2, MMK has 1")` |
| V4 | `backend:"b"` only; `abi:1` only; `backend:"b",abi:2`; `backend:"b",abi:null` | `a backend without the ABI it was built for`; `an ABI without a backend`; `backend built for ABI 2, MMK has 1`; first message again |
| V5 | no `ui`/`backend`; `ui.entry:"/abs"`; `""`; `"a/./b"`; `"a\\..\\b"` (on Linux) | `neither a backend nor a ui`; `ui.entry "/abs"`; `ui.entry ""`; Ok; Ok on Linux (Err `ui.entry "a\\..\\b"` on Windows 「推論」) |
| V6 | locales `{"en":{"n":"a"},"ja":{"n":"a","t":"b"}}`; the same with the keys swapped; `{}` | `locales: "t" is in ja and not in en`; `locales: "t" is in en and not in ja`; `locales: none (what it shows is a key of its texts)` ("first" = `en`, sorted) |
| V7 | `description:"q"`; page title `zz`; page title `""`; `name:""` | `"q": not a key of its locales`; `"zz": not a key of its locales`; Ok; Ok |
| V8 | folder `ext/` with `a.zip` (id `zid`), `b.zip` (same id), `Zdir/` (folder, id `zid`), `U.ZIP` (id `upper`), `nomanifest.zip` (manifest in `sub/`), `empty.zip` (0 bytes), `dir.zip/` (a directory), `badmf/` (`{`), `nomf/` (no manifest), `notes.txt` | list order: `upper`(U.ZIP), `zid`(Zdir), `a.zip`, `b.zip`, ... (bytewise sort `U.ZIP < Zdir < a.zip < b.zip < badmf < dir.zip < empty.zip < nomanifest.zip`); `a.zip`, `b.zip`: `another extension already has id zid`; `empty.zip`: `not a zip: invalid Zip archive: Could not find EOCD`; `nomanifest.zip`: `no manifest.json at the top of the zip`; `dir.zip`: `not a zip: i/o error`; `badmf`: `manifest.json: EOF while parsing an object at line 1 column 1`; `nomf`, `notes.txt` absent. `<unpack>/zid/` exists with b.zip's files. |
| V9 | zip with entries `manifest.json`, `ok.txt`, `../../evil.txt`, `later.txt` | error `../../evil.txt points outside the zip's folder`; on disk `<unpack>/slipid/{manifest.json,ok.txt}` only; no `evil.txt` anywhere |
| V10 | zip with `manifest.json`, `/etc/x`; and zip with `manifest.json`, `a/../b.txt`, `d/` | `/etc/x points outside the zip's folder` (folder holds only `manifest.json`); second loads Ok, tree: `a/`, `b.txt`, `d/`, `manifest.json` |
| V11 | `Folders.unpack == extensions/sub`; `== extensions`; extensions folder missing | every zip: `not unpacked: the unpack folder <path> is inside the extensions folder`; same; `list()` is empty |
| V12 | `languages = ["zh-TW","ja","en"]`, folder `lang` without `ja` locale; `off = ["off1"]` | `lang`: `locales: no ja`, no data folder; `off1`: `enabled=false, error=None` |
| V13 | backend `nothere` (no such file); backend `"a/b"` | `loading <dir>/libnothere.so: <dlopen text>`; `backend "a/b": a file name only`; in both cases the data folder `<data>/<id>` was created |
| V14 | backend variant with `abi()` = 2 | `backend has ABI 2, MMK has 1`; `new` never called; library unloaded; data folder exists |
| V15 | `new` null with text `boom`; null empty; non-null with `[0xff]`; two hooks with id `a`; | `boom`; `the backend did not start`; `bad Registration: failed to decode Protobuf message: invalid varint` (then `drop` called); `hook "a": an id of its own needed` (then `drop` called); no hooks registered in all four |
| V16 | extensions `echo-a`, `echo-h` each with hooks `l`(listen,`hit`), `m`(middleware,`hit`,opcode 5), `p`(preprocessor, opcode 7); `order()` then `set_order({middleware:["echo-h/m","nope/x"]})` | `preprocessor:["echo-a/p","echo-h/p"], middleware:["echo-a/m","echo-h/m"]`; after: `middleware:["echo-h/m","echo-a/m"]`; `raw_kinds()=[5]`, `rewritten_kinds()=[7]` |
| V17 | middleware `m` (doubles each wanted event), `evs=[status, hit, zone, hit]`, no raw | one call with `items=2`; `evs = [status, hit, hit, hit, hit, zone]` |
| V18 | the same host, `process(Some(raw opcode 5, body "x"), [status])` | the middleware gets 1 item (the raw), none wanted: `at` None -> passed events appended at the end; `evs` unchanged here as the echo backend returns none for raw; `process(Some(opcode 6), ..)` returns at once (6 not wanted) |
| V19 | `rewrite_message(1.0, flow, 7, Some("ab"))` with two preprocessors each emitting its input twice with `!` appended | `[(7,"ab!!"), x4]` — 4 entries (2 from the first, each doubled by the second); `body None` -> `[(7,"!!")] x4`; opcode 8 with `None` -> `[]`; opcode 8 with `Some("z")` -> `[(8,"z")]` |
| V20 | `call("echo-a","echo",{"x":1})`; `"fail"`; `"garbage"`; `"code7"`; `"silent"`; unknown id; id of a null-new extension | `Ok("{\"x\":1}")`; `Err("nope")`; `Err("bad CallReply: failed to decode Protobuf message: invalid varint")`; `Err("seven")`; `Err("")`; `Err("no extension zzz")`; `Err("nullnew-b has no backend running")`; none of the failures set `error`; `call("echo-a","panic")` -> `Err("oops")` and `list()` shows `error = "panicked: oops"`, then `call` gives `echo-a has no backend running` |
| V21 | listen hooks: one backend FAILED, one PANICKED, one fine; after `flush()` | the failing one: `error = "feed failed"`, backend alive (fed again next flush); the panicking one: `error = "panicked: oops"`, `drop` already ran; the fine one unaffected; the returned `Published` includes publishes of the fine ones in listen order |
| V22 | `Host` dropped with backends `echo-a, fl-f, echo-h` live (and `pn-g` already panicked) | trace order of `drop`: `echo-a, fl-f, echo-h` (list order); `pn-g` dropped at its panic |
| V23 | `ui_file(dir, ...)` | `ui/i.js` -> `text/javascript`; `ui//i.js` ok; `./ui/i.js`, `a/../ui/i.js`, `ui`, `ui/`, `""` -> `None`; `x.JSON` and file `json` -> `application/json`; `noext` -> `application/octet-stream`; `a.b.html` -> `text/html` |
| V24 | `pack` of a folder with `B`, `a b`, `manifest.json`, `ui/i.js`, `ui/z/a`, `ui.txt` and an empty dir `empty` | entry names, in order: `B, a b, manifest.json, ui/i.js, ui/z/a, ui.txt`; `pack` of a missing folder: `manifest.json: No such file or directory (os error 2)` and no zip created; into a missing parent: `<to>: No such file or directory (os error 2)` |

## 8. Items I was unsure about

- libloading's `library_filename` on Windows/macOS and its dlopen error texts (not available offline here; Linux run only).
- Path sort order on Windows (WTF-8 bytes vs case rules), `\\?\` canonicalisation effects on L3.
- serde_json behaviour for duplicate language/key names inside `locales` maps (later wins assumed).
- Exact zip crate texts for exotic archives (encrypted, bad CRC): underlying, passed through unchanged.
- Whether `Host` must stay `!Sync` (it is today as a consequence of raw pointers; nothing asks for it).
- Whether the shared `ui` folder sharing in Suspicion 2 is intended.
