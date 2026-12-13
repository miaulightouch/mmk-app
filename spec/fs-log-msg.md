# Spec: `fs.rs`, `log.rs`, `msg.rs` (crate `mmk`, `src-tauri/src`)

Written from the old code at the oracle baseline (`spec/README.md`). Tags: `[source]` read from the code; `[推論]` inferred
(intent, or behaviour of a library/OS the code relies on). Behaviour must stay identical, oddities included (section 9).
Old code uses `parking_lot 0.12` (feature `deadlock_detection`), `tempfile 3.27`, `serde`, `serde_json`, `ts_rs 12` (tests), `tauri`.
`lib.rs` declares `mod fs; mod log; mod msg;` (private): every `pub` item is crate-wide only.

## 1. Public API

### 1.1 `crate::msg`
```rust
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(untagged)]
pub enum Msg {
    // plain `//` comments on the variants, NOT `///` (src/types.ts must stay byte-identical)
    Text(String),
    Key { key: String, params: BTreeMap<String, String> },
}
impl Default for Msg {}   // Msg::Text(String::new())
impl Msg {
    pub fn key(key: &str) -> Self;
    pub fn with(key: &str, params: &[(&str, &dyn Display)]) -> Self;
    pub fn text(text: impl Display) -> Self;
}
impl From<String> for Msg {}  impl From<&str> for Msg {}  impl From<Msg> for String {}  impl Display for Msg {}
```
`src/types.ts` line 4 must stay: `export type Msg = string | { key: string; params: { [key in string]: string } }`.
No `Deserialize`/`Eq`/`Hash`. Others rely on both variants' shapes (`web::Problem::kind` matches `Msg::Key { key, .. }`, `Msg::Text(t)`), `PartialEq`, `Clone`, `Default`.

### 1.2 `crate::log`
```rust
pub fn set_stderr(on: bool);
pub fn init(dir: &std::path::Path);
pub fn info(msg: std::fmt::Arguments);  pub fn warn(msg: std::fmt::Arguments);  pub fn error(msg: std::fmt::Arguments);
#[cfg(test)] pub fn take_logged() -> Vec<String>;
// private: const MAX: u64 = 1 << 20; struct Log { path: PathBuf, file: File, len: u64 };
//          static LOG: parking_lot::Mutex<Option<Log>> = Mutex::new(None); static STDERR: AtomicBool = false
```
Callers: `crate::log::warn(format_args!("..."))`. No macros.

### 1.3 `crate::fs`
```rust
#[derive(Default)] pub struct Lock<T>(parking_lot::Mutex<T>);
pub struct LockGuard<'a, T>(parking_lot::MutexGuard<'a, T>);
impl<T> Lock<T> { pub const fn new(v: T) -> Self; pub fn lock(&self) -> LockGuard<'_, T>; }
impl<T> LockGuard<'_, T> {
    pub fn unlocked<U>(g: &mut Self, f: impl FnOnce() -> U) -> U;
    pub fn wait(g: &mut Self, c: &parking_lot::Condvar);
}   // + Drop, Deref<Target=T>, DerefMut
pub fn no_lock_held(path: &Path);     // #[cfg_attr(not(test), allow(unused_variables))]
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()>;
pub fn logged<T>(what: &str, path: &Path, r: std::io::Result<T>) -> Option<T>;
pub fn found<T>(what: &str, path: &Path, r: std::io::Result<T>) -> Option<T>;
pub fn read_file(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>>;
pub fn read(what: &str, path: &Path) -> Option<Vec<u8>>;
pub fn read_dir(what: &str, dir: &Path) -> Option<std::fs::ReadDir>;
pub fn modified(what: &str, path: &Path) -> Option<std::time::SystemTime>;
pub fn remove(what: &str, path: &Path, dir: bool) -> bool;
pub fn unused(path: &Path) -> Option<PathBuf>;
pub fn set_aside(path: &Path, what: &str, why: &dyn std::fmt::Display) -> Option<PathBuf>;
#[cfg(test)] pub fn take_every_aside_name(path: &Path);
pub struct Writer { path: PathBuf, tickets: AtomicU64, state: Lock<WriterState>, done: parking_lot::Condvar,
    #[cfg(test)] before_disk: parking_lot::Mutex<Option<Box<dyn FnMut() + Send>>> }
impl Writer { pub fn new(path: PathBuf) -> Self; pub fn path(&self) -> &Path; pub fn ticket(&self) -> u64;
              pub fn write(&self, n: u64, data: Vec<u8>) -> std::io::Result<()>; }
struct WriterState { waiting: Option<(u64, Vec<u8>)>, newest: u64, writing: bool, written: u64,
                     last: Result<(), (std::io::ErrorKind, String)> }
#[derive(Debug, PartialEq)] pub enum Kept<T> { Read(T), Missing, SetAside(PathBuf), Unreadable }
impl<T> Kept<T> { pub fn writable(&self) -> bool; pub fn or_default(self) -> T where T: Default; pub fn read(self) -> Option<T>; }
#[derive(Default)] pub struct Found { told: parking_lot::Mutex<Vec<crate::web::Problem>>, app: std::sync::OnceLock<tauri::AppHandle> }
impl Found { pub fn listen(&self, app: &tauri::AppHandle); pub fn told(&self) -> Vec<crate::web::Problem>;
             fn tell(&self, path: &Path, aside: Option<&Path>, opened: bool); }
pub fn load_with<T, E: Display>(what: &str, path: &Path, found: &Found, parse: impl FnOnce(&[u8]) -> Result<T, E>) -> Kept<T>;
pub fn load_json<T: serde::de::DeserializeOwned>(what: &str, path: &Path, found: &Found) -> Kept<T>;
pub type Pending = std::sync::Arc<parking_lot::Mutex<(Option<Vec<u8>>, bool)>>;
pub fn write_latest(pending: &Pending, path: &Path, data: Vec<u8>, what: &'static str);
```
`Kept` is not `Clone`. Types must stay `Send + Sync` (held in `Arc`/tauri state).

### 1.4 Users of our items (names only) [source]
`Lock`: history, push. `Writer` (`new/ticket/write/path`): config, history, push. `Found` (`default/listen/told`): chat, config, engine, e2e_fixtures,
history, lib, notify, profile, progress, push, rebuild, starts, web. `Kept` variants + `writable/or_default/read`: lib, notify, profile, progress.
`load_json`: config, history, lib, notify, profile, progress, push, starts, web. `load_with`: chat, engine. `write_atomic`: chat, engine, game, history, lib, profile,
progress, starts. `write_latest`+`Pending`: notify, places. `read_file`: core_dl, game, history, places, profile, rebuild, starts. `read`: chat, game, history, profile.
`read_dir`: chat, core_dl, dev, engine, history, profile, region, watchdog. `modified`: history, profile. `remove`: chat, core_dl, engine, history, profile, starts, update, watchdog.
`logged`: chat, ext, extra_dl, game, starts. `unused`: profile. `set_aside`: history. `no_lock_held`: history, watchdog. Test-only: `take_every_aside_name` (push, starts),
`log::take_logged` (history, notify, overlay, starts, tracker). Unused outside fs.rs but `pub`: `found`, `LockGuard::{unlocked,wait}`.
`log::init` (lib `setup`, once), `log::set_stderr` (lib start, `engine` config apply), `log::{info,warn,error}` (nearly all). `Msg` constructors/conversions: most modules.

## 2. Seam (what the implementer may call)
- `crate::web::Problem`: `#[derive(Clone, Debug, Serialize)] pub struct Problem { pub r#where: String, pub message: crate::msg::Msg }`.
- `crate::web::emit<R: Runtime, S: Serialize + Clone>(app: &AppHandle<R>, name: &str, payload: S)`: used by `Found::tell` with name `"problem"`, payload the `Problem`.
- `crate::engine::local_time(unix: f64) -> String` (`pub(crate)`): `"{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}"` of the Windows local time (23 chars); `mmk_meter::view::unix_now() -> f64`
  (0.0 before the epoch); `crate::COMMIT: &str` (`pub(crate) const`); `env!("CARGO_PKG_VERSION")`. Used by `log` only.
- `crate::log::warn` is the only logging call of `fs` (WARN only); `crate::msg::Msg::with` is called by `fs`.
- `local()` in engine.rs is `windows_sys`: the crate builds on Windows only. `log` has no clock hook [source]: the oracle test masks the first 24 characters (`<time> `) of each
  line; widths are constant, so sizes and rotation points stay comparable.

## 3. `msg.rs`
- **MSG-1** [source] `key(k)` = `Key{k, {}}`. `with(k, ps)`: each value `v.to_string()`, collected in order into a `BTreeMap` (a repeated name keeps the last value; sorted byte-wise). `text(x)` = `Text(x.to_string())`. `Default` = `Text("")`.
- **MSG-2** [source] JSON (untagged): `Text(t)` is the JSON string; `Key` is `{"key":K,"params":{...}}` in that field order, params sorted, `{}` if empty. `with("err.tailscale.noResponse",[("e","a \"b\"")])` -> `{"key":"err.tailscale.noResponse","params":{"e":"a \"b\""}}`; `Msg::text("os error 5")` -> `"os error 5"`.
- **MSG-3** [source] `From<String>`/`From<&str>` give `Text` (never `Key`). `From<Msg> for String` = `to_string()`.
- **MSG-4** [source] `Display`: `Text` as is; `Key` with empty params: `key`; else `"{key} {params:?}"` (Debug of the `BTreeMap<String,String>`: `{"aside": "a.json.bad", "file": "a.json"}`, Rust escaping). Used where a `Msg` is logged (engine: `capture: {e}`).
- **MSG-5** [source] No validation.

Tests: `a_key_is_sent_with_its_values` (MSG-2 `with` example; `Msg::key("err.capture.noNic")` -> `{"key":"err.capture.noNic","params":{}}`); `a_text_of_the_system_is_sent_as_it_is`;
`a_key_in_the_sources_is_made_with_key_or_with`: reads every `src/*.rs` (files whose path ends in `msg.rs` skipped), and each non-`//` line containing `"err.` or `"status.` must contain `Msg::key(`/`Msg::with(`
on that line or the line before. **Constraint**: in the new fs.rs/log.rs write each `"err.kept.*"` literal on the same line as `Msg::with(` (or directly after such a line).

## 4. `log.rs`
State: `LOG` (None at start), `STDERR` (false).
- **LOG-1** [source] Files `dir/mmk.log`, rotated to `dir/mmk.old.log`. `MAX = 1_048_576`.
- **LOG-2** [source] `set_stderr(on)` stores the flag (Relaxed); takes effect at the next line.
- **LOG-3** [source] `init(dir)`: (1) `create_dir_all(dir)`; error -> `eprintln!("log: {dir}: {e}")`, continue. (2) If `metadata(mmk.log)` is Ok and `len > MAX` (strict): `rename(mmk.log, mmk.old.log)` (replacing); error -> `eprintln!("log: {path}: {e}")`, continue.
  (3) `open`: `create(true).append(true)`, `len` = file length; Ok -> `*LOG = Some(..)` (an earlier one is dropped); Err -> `eprintln!("log: {e}")` (no path), `LOG` unchanged. (4) Panic hook: take the current hook, install one that calls
  `error(format_args!("panic: {p}"))` (`p`: `PanicHookInfo` Display, can be multi-line) then the previous hook; one more is chained per `init` call. (5) `info("MMK {CARGO_PKG_VERSION} started")`, then `info("build: commit {COMMIT}, pid {process id}")`.
- **LOG-4** [source] Line = `"{local_time(unix_now())} {LEVEL} {message}\n"`, LEVEL `INFO`/`WARN`/`ERROR`. Message verbatim (newlines kept, no limit).
- **LOG-5** [source] Order in `write`: (a) test builds only: push `"{LEVEL} {message}"` (no time/newline) to the thread-local `LOGGED`, always, even with no file; (b) format the line (time taken outside the lock); (c) if `STDERR`: `eprint!("{line}")` (also when `LOG` is None); (d) lock `LOG`; (e) rotation; (f) write.
- **LOG-6** [source] Rotation: `LOG` is Some and `len + line.len() > MAX` (a line making exactly MAX still fits): take and drop the `Log` (close), `rename(path, path.with_file_name("mmk.old.log"))` (replaces; error -> `eprintln!("log: {path}: {e}")`),
  reopen `path` (Err -> `eprintln!("log: {path}: {e}")`, `LOG = None`: **logging is off until the next `init`**; Ok -> `len` = file's real length, 0 normally). Then LOG-7 with the line.
- **LOG-7** [source] `LOG` None -> return (line dropped; stderr per LOG-5c only). Else `write_all(line)` (unbuffered, no flush/sync); Ok -> `len += line.len()`; Err -> `eprint!("log: {e}: {line}")`, `len` unchanged.
- **LOG-8** [source] One global mutex: file lines never interleave. **LOG-9** [source] `take_logged()` (test): `mem::take` of this thread's list; other threads' lines are never seen.
- **LOG-10** [推論] In test builds the `Arguments` is formatted twice (list and line); not observable unless `Display` has side effects.
No tests in log.rs; other modules' tests use `take_logged()` for the `"<LEVEL> <message>"` shape (`WARN` prefix, substrings).

**Operations for the oracle test (log)**: `init(dir)` over: fresh dir; `mmk.log` of `MAX-1`, `MAX`, `MAX+1` bytes; with/without `mmk.old.log`; dir missing; dir path is a file; `mmk.old.log` a folder. `set_stderr(bool)`. `info|warn|error(msg)` with sizes crossing MAX
exactly (`==`, `+1`), a line > MAX with `len == 0` (S1), newlines, non-ASCII, empty message. External delete/replace of `mmk.log` mid-run (len goes stale: no reaction). Compare: file names + bytes of `mmk.log`/`mmk.old.log` (time masked), `take_logged()`, captured stderr.
Each copy (new/old) has its own statics; the panic hook is process-global: no `init` in tests that panic on purpose.

## 5. `fs.rs`
### 5.1 Lock
- **FS-1** [source] `Lock<T>` wraps `parking_lot::Mutex<T>` (no poisoning); `new` is `const`; `lock()` returns a Deref/DerefMut guard.
- **FS-2** [source] Test builds only: thread-local `HELD: Cell<u32>` counts guards the thread holds (`lock()` +1 after acquiring, `Drop` -1, underflow panics `"Lock count"`). `no_lock_held(path)` panics with `"{path.display()}: reached with {n} lock(s) held (E21)"` when `HELD != 0`. Release builds: both do nothing.
- **FS-3** [source] `unlocked(g, f)`: counter -1, run `f` with the mutex released (`MutexGuard::unlocked`), counter +1 afterwards, also on panic. `wait(g, c)`: non-test `c.wait(&mut g.0)`; test `c.wait_for(&mut g.0, 30 s)` and panics `"waited 30s under a Lock"` on timeout. The counter is unchanged while waiting.
- **FS-4** [source] `no_lock_held` is called first by `write_atomic`, `read_file`, `read_dir`, `modified`, `remove`, `Writer::write` (even if it will write nothing); `read`/`load_*` through `read_file`. Not by `unused`, `set_aside` (rename), `write_latest` (its thread holds none).

### 5.2 `write_atomic`
- **FS-5** [source] `no_lock_held`; `dir` = `path.parent()` unless None/empty, then `"."`; `create_dir_all(dir)?` (not logged); temp file in `dir` via `tempfile::Builder::new().prefix(P).suffix(".tmp").tempfile_in(dir)?` with `P = "." + file_name (empty if none) + "."`,
  so the name is `.<name>.<6 random alphanumerics>.tmp` (6 = tempfile's default [推論 if the library differs]); `write_all(data)?`; `as_file().sync_all()?`; `into_temp_path().keep()` (error -> its io error); `std::fs::rename(tmp, path)`;
  on rename error `remove("write", &tmp, false)` (logs only if that fails) and return the rename error. Errors before the rename drop the temp file (deleted).
- **FS-6** [source] Success: `path` holds exactly `data` (empty allowed), nothing else new in `dir`. Failure before rename: `path` untouched, no residue. `path` an existing dir -> rename error. Writers of one path use distinct temps; last rename wins; a reader never sees a mix.
  [推論] Unix result mode is 0600 (tempfile); a name over the FS limit minus 12 bytes fails at creation.

### 5.3 Helpers
- **FS-7** [source] `logged`: Ok -> `Some`; Err -> `WARN "{what}: {path.display()}: {e}"`, `None`. `found`: `NotFound` -> `None` silently; else as `logged`.
- **FS-8** [source] `read_file` = `no_lock_held` + `std::fs::read`; **Windows only** (`cfg!(windows)`): kind `PermissionDenied` is retried after `sleep(5 ms)` up to 20 retries (<= 21 reads, ~100 ms), then the last result. Other errors/platforms: immediate. [推論] On Windows a folder also gives `PermissionDenied`, so reading one takes ~100 ms.
  `read` = `found(what, path, read_file(path))`. `read_dir` = `no_lock_held(dir)` + `found(what, dir, std::fs::read_dir(dir))`. `modified` = `no_lock_held` + `found(.., metadata(path).and_then(|m| m.modified()))`.
- **FS-9** [source] `remove(what, path, dir)`: `remove_dir` (empty folders only) if `dir` else `remove_file`; Ok or `NotFound` -> `true` (silent); other Err -> `WARN "{what}: {path}: {e}"`, `false`.
- **FS-10** [source] `unused(path)`: for `n` in `1..10_000`: candidate `path` (n=1) or `path`+`".{n}"` (appended to the whole name, no extension logic); first one with `!Path::exists()`; `None` after `.9999` (9999 candidates).
- **FS-11** [source] `set_aside(path, what, why)`: `bad = path + ".bad"`; `unused(bad)`: `None` -> `WARN "{what}: {path}: {why}; not set aside: too many kept already"`, return None; `Some(t)` -> `rename(path, t)`: Ok -> `WARN "{what}: {path}: {why}; set aside as {t}"`, `Some(t)`;
  Err(e) -> `WARN "{what}: {path}: {why}; could not be set aside: {e}"`, None. Targets in order `.bad`, `.bad.2` ... `.bad.9999`.
- **FS-12** [source, test only] `take_every_aside_name(path)`: writes `path.bad`, `path.bad.2` ... `path.bad.9999` (9999 files), each the bytes `kept before`; asserts `unused(format!("{}.bad", path.display()))` is `None`.

### 5.4 Found, Kept, load
- **FS-13** [source] `Found::tell(path, aside, opened)`: `file` = lossy UTF-8 `file_name()` (`""` if none). Message: `aside=Some(a)` -> `Msg::with("err.kept.setAside", [("file", file), ("aside", name(a))])`; `None, opened` -> `Msg::with("err.kept.notSetAside", [("file", file)])`; `None, !opened` -> `Msg::with("err.kept.unreadable", [("file", file)])`.
  `Problem { where: "kept:{file}", message }`. File names only, never paths. Under the `told` mutex: delete entries with equal `where`, push the new one at the end. After releasing it, if `listen` was called: `emit(app, "problem", p.clone())`.
- **FS-14** [source] `listen`: `OnceLock::set` (first call wins, later ignored). `told()`: clone of the vec. A default `Found` keeps but never emits. Nothing removes entries.
- **FS-15** [source] `load_with(what, path, found, parse)`: (1) `read_file`; `NotFound` -> `Kept::Missing` (no log, no tell). (2) other Err(e) -> `WARN "{what}: {path}: {e}; left as it is and not written over"`, `tell(path, None, false)`, `Unreadable`.
  (3) `parse` Ok(v) -> `Read(v)` (no log/tell). (4) parse Err(e) -> `set_aside(path, what, &e)` (logs): `Some(bad)` -> `tell(path, Some(&bad), true)`, `SetAside(bad)` (full path); `None` -> `tell(path, None, true)`, `Unreadable`.
- **FS-16** [source] `load_json::<T>` = `load_with(.., |b| serde_json::from_slice(b))`; the `serde_json::Error` text goes into the log (`expected value at line 1 column 1`; an empty file: `EOF while parsing a value at line 1 column 0`). Valid JSON of another shape is set aside. Trailing whitespace is accepted, trailing garbage and a BOM are not.
- **FS-17** [source] `writable()` is false only for `Unreadable`; `or_default()` is the value of `Read`, else `T::default()`; `read()` is `Some` only for `Read`.

### 5.5 Writer
Initial: `tickets 0`, `waiting None`, `newest 0`, `writing false`, `written 0`, `last Ok(())`.
- **FS-18** [source] `ticket()` = `fetch_add(1, Relaxed) + 1` (1, 2, ...; never 0).
- **FS-19** [source] `write(n, data)`: (1) `no_lock_held(path)`. (2) lock `state`; if `n > newest`: `newest = n; waiting = Some((n, data))` (replaces a lower waiting one); else `data` dropped. (3) `while written < n`: if `writing` -> `LockGuard::wait(&mut s, &done)`, continue; else `writing = true` and `while let Some((m, b)) = waiting.take()`:
  with the lock released, inside `catch_unwind`: [test: run `before_disk` if set] then `write_atomic(path, &b)`; then `written = m` (also when it failed); Ok(r) -> `last = r.map_err(|e| (e.kind(), e.to_string()))`; Err(panic) -> `last = Err((ErrorKind::Other, "the write stopped on a panic"))`, `writing = false`, `done.notify_all()`,
  drop the lock, `resume_unwind(panic)`; after a normal write `done.notify_all()`. Queue empty -> `writing = false`, re-test the loop. (4) Return `last` as `io::Error::new(kind, text)` (same kind, Display = original text, no OS code) or `Ok(())`.
  Consequences: of contents handed in meanwhile only the newest is written; a call returns only after content numbered `>= n` is on disk or failed; `n <= newest` writes nothing and returns the last finished outcome (waiting first if `n > written`); `n = 0` returns `last`; a failed write still advances `written`.
- **FS-20** [source, test hook] `before_disk`: `parking_lot::Mutex<Option<Box<dyn FnMut() + Send>>>`, default `None`, run (locked) just before each `write_atomic` inside the `catch_unwind`. Tests (same module) also read the private `w.state.lock().newest`: keep field names `state`, `before_disk`, `newest`.

### 5.6 write_latest
- **FS-21** [source] Lock `pending`; `.0 = Some(data)`; if `.1` already true return; else `.1 = true`, unlock, `std::thread::spawn` a thread with cloned `pending` and `path` that loops: lock, `b = .0.take()`, `.1 = b.is_some()`; None -> exit; else `write_atomic(&path, &b)` unlocked;
  Err(e) -> `WARN "{what}: could not keep {path.display()}: {e}"`, loop on. The caller never waits. Callers create `Pending` as `Arc::new(Mutex::new((None, false)))`.

## 6. Existing tests of fs.rs (fixed inputs)
1 `logged_gives_the_value_or_none_on_an_error`: ok -> `Some(())`; write in `no/such/folder/x` -> `None`. 2 `read_tells_missing_from_unreadable`: missing `None`; a folder `None`; `[1,2]` read; `read_dir` folder Some / missing None.
3 `remove_takes_a_file_or_an_empty_folder_and_a_gone_one_is_no_failure`: file, empty dir, gone -> true; non-empty dir -> false, stays. 4 `of_writes_at_once_...`: 64 tickets, 64 threads writing in reverse order, all Ok, file `"64"`; later `write(3,"3")` leaves `"64"`.
5 `one_handed_in_during_a_write_returns_once_it_is_written`: write 1 held in `before_disk`; write 2 does not return within 300 ms; after release file `"2"`, Ok. 6 `a_write_stopped_on_a_panic_...`: hook panics in write 1; waiting writes 2, 3 both Ok, file `"3"`, first caller panics; same ticket asked again during a panicking write -> Err; next ticket writes `"5"`.
7 `reaching_the_disk_with_a_lock_held_panics`: the six checked entries panic with a `Lock` held (`Writer::write(1,..)` after 5 was written), work after. 8 `a_write_that_fails_says_so_...`: parent is a file -> Err; after removing it the next ticket writes `"2"`.
9 `a_file_set_aside_keeps_its_bytes_beside_it`: `{` -> `a.json.bad`. 10 `a_second_file_set_aside_keeps_the_first`: `.bad`=`1`, `.bad.2`=`2`. 11 `one_that_cannot_be_set_aside_...`: all names taken -> `Unreadable`, not writable, file intact, `.bad.9999` still `kept before`.
12 (Windows) `one_whose_move_is_refused_...`: file opened with share mode 1 -> `Unreadable`, intact, no `.bad`. 13 `what_was_set_aside_or_left_is_kept_for_the_page`: missing -> `told()` empty; `{damaged` -> `("kept:a.json", setAside[file=a.json, aside=a.json.bad])`; names taken -> `notSetAside[file]` replaces it; folder -> `unreadable[file]`; fresh `Found` empty.
14 `a_json_file_reads_or_is_set_aside`: missing -> Missing; `[1,2]` as `Vec<u32>` -> `Read`; `{"a":1}` -> `SetAside(a.json.bad)`, bytes kept; folder -> `Unreadable`. 15 `a_file_is_replaced_whole_...`: two writes, last wins, one entry in folder.
16 `writers_of_one_file_at_once_each_land_whole`: 8 threads x 50 x (write 64 KiB of one letter, `read_file`, all bytes equal), one entry left.

## 7. Operations for the oracle test (fs)
Observe after each: folder listing (name, bytes, is_dir), return value (variant, io kind, Display), `take_logged()`, `Found::told()` serialized (and `problem` events via `tauri::test::mock_app` + `listen`).
- `write_atomic(p, bytes)`: new / overwrite / empty bytes / parent missing / parent is a file / `p` is a dir / no parent (`"x"`) / read-only dir (Unix) / name near the FS limit.
- `read_file`, `read`, `read_dir`, `modified`: missing, file, dir, chmod 000 (Unix). `remove(p, dir)`: file, empty dir, non-empty dir, missing, file with `dir=true`, dir with `dir=false`.
- `unused(p)` with the first k names taken (k around 0, 1, 2, 9998, 9999); `set_aside(p, why)` repeated, with names pre-taken, with a dir target, `p` missing.
- `load_json::<T>` / `load_with` over: missing, valid, empty, truncated, wrong shape, BOM, dir; repeated after set-aside; with several files (dedup/order of `told`), same name in two folders.
- `Writer` (sequential): `ticket`, `write(n, ..)` with n rising, repeated, below `written`, 0; failing path then recovered. Concurrent cases stay the fixed tests (4-6).
- `write_latest`: one/several calls then wait until `pending.lock().1 == false` (poll); failing path -> log text.
State to track: `.bad` index per name, `Found.told` order (latest finding last, one per `kept:{file}`), `Writer{written,newest,last}`, `Pending.1`.

## 8. Edge cases handled
Missing folder: created by `write_atomic`; reads give `Missing`/`None` silently. Folder where a file is wanted: `Unreadable` + finding (Unix `Is a directory (os error 21)`), `write_atomic` rename error. Empty or non-UTF8 file in `load_json`: parse error, set aside (not read as empty).
Windows: reads refused during another writer's replace are retried (FS-8); a file held without delete share cannot be moved -> `could not be set aside` -> `Unreadable`. No file name (`/`, `..`): prefix `".."`, rename fails, error returned [推論].
Very long names: temp name is 12 bytes longer than the file name [推論 fails with the OS error]. Concurrency: FS-6, FS-19, mutexes of `Found`/`LOG`. Clock: `unix_now` gives 0.0 before the epoch (log time shows the local time of 1970-01-01); no time-dependent logic besides FS-8's sleeps.

## 9. Suspicions (not changed)
- **S1** `log::write` has no `len > 0` guard on rotation: a line that alone exceeds MAX renames an empty/short `mmk.log` over `mmk.old.log` (the previous old log is lost) and the new `mmk.log` then exceeds MAX. Evidence: LOG-6 condition is only `len + line.len() > MAX`.
- **S2** `write_latest` writes every later copy to the `path` (and logs under `what`) of the call that started the thread; a call with another path while it runs is written to the first path. Evidence: `path` cloned before the loop, `Pending` holds no path.
- **S3** `log::init` leaves `LOG` unchanged on open failure and chains one more panic hook per call (a second `init` logs each panic twice).
- **S4** A `write_all` that fails partway leaves `len` unchanged although bytes were written (rotation trusts a too small `len`). **S5** [推論] A panic while `LOG` is locked would deadlock the panic hook's own `error(..)` (non-reentrant mutex).
- **S6** `Writer::write` returns the last write's outcome even for a skipped or older `n`: a caller can get `Err` for a failure of other content or `Ok` for content never written (test 4: `write(3)` after 64 returns Ok, nothing written).
- **S7** `Found` is keyed by file name only: same-named files in different folders (e.g. `meta.json` of several profiles) hide each other; entries are never removed.
- **S8** [推論] `unused` then `rename` is check-then-act (a racing creator of the name is replaced on Unix). **S9** `no_lock_held` is not called in `unused`/`set_aside`/`write_latest`. **S10** `LockGuard::wait` keeps the counter at "held" while the mutex is released.
- **S11** `Msg::with` silently keeps only the last value of a repeated name; a key passed through `.into()` becomes `Text` (shown raw); the scanning test covers only lines containing `"err.`/`"status.`.
