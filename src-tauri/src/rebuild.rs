//! `MMK.exe --rebuild <capture>... --out <folder>`: the fights of saved captures (.pcap) made again with this
//! version, into a folder of their own, as live capturing would have saved them: through the same loop
//! (`Tracker::connect` and `Tracker::apply`), with the app's own settings, extensions and core. Each account's
//! fights go to its own profile, as live (profile.rs): `<out>/profiles/<region>-<account>/fights`, so captures of
//! several accounts come apart; fights of an account never told go to `<region>-unknown`.
//!
//! ```text
//! MMK.exe --rebuild <file.pcap | folder>... --out <folder>
//!         --region tw|jp [--config <config.json>] [--starts <starts.json>] [--first-id <n>] [--idle <seconds>]
//!         [--fields on|off]
//! ```
//!
//! - Captures are read oldest first (a folder: its .pcap files in name order, which is time order). Packets a file
//!   shares with the one before (captures made at the same time) are skipped.
//! - Each file is read as a capture of its own (the core starts reading afresh at its first packet). A recording
//!   also ends while capture goes on: when its folder is changed in the settings, the next file goes on in the new
//!   folder, and is still read as a new capture. A fight across that cut can come out slightly differently from
//!   one recorded in one file (measured: 0 to 8 facts different at a cut). Recording turned off and on again leaves
//!   out the packets in between, so the file after is a new capture indeed. Only how many recordings are kept
//!   changing does not cut the file (engine.rs, `Recorder::follow`).
//! - The app starts a new capture each time it starts capturing, which is not always a new run of the app (the
//!   game started again, say): one capture goes on from the one before, a fight going on included, unless the
//!   app's record of its starts (starts.rs) has one between the two. Then it goes on as the app starts: the fight
//!   going on closes, and who is who (the zone too) is taken over as the run before left it, as world.pb does. Two
//!   captures from before the record begins are an error: whether the app started again between them is not known.
//!   So are two after the last start kept when a start since was not noted (`starts.missed` beside the record).
//! - Settings: the app's config.json (`--config` for another), else its defaults: the idle seconds that end a
//!   fight (`--idle` instead), whether open-world fights are kept (`--fields` instead; leaving them out needs the
//!   game's field zones, so the game client installed here) and the game's port.
//! - The game's service the captures are of (`--region`, needed: the packets do not tell it, and fights of one
//!   service must not be kept as another's): its client's game data is read, and the fights carry it. Captures of
//!   both services are rebuilt in two runs.
//! - Every path given is checked before anything is read: a capture, folder (with at least one .pcap), config or
//!   starts file that is not there is an error at once.
//! - The app's starts: its starts.json (`--starts` for another).
//! - Extensions: as the settings say, from the app's extensions folder; unpacked into, and their data kept in,
//!   `.mmk-ext` inside the output folder, so the app's own are left alone.
//! - The core: as the app finds it (core_dl.rs: `MMK_CORE_DLL`, beside the exe, or the one downloaded).
//!
//! It runs without a window and leaves the running MMK alone; it will not write into the app's own data folder. What
//! it does goes to `rebuild.log` in the output folder (no account's number), and the exit code is 0 when it finished.
use crate::config::Config;
use crate::mmk_core::{Core, EndFeed};
use crate::profile::{self, Store};
use crate::tracker::{Applied, News, Tracker};
use mmk_proto::v1::{self, request, response};
use parking_lot::Mutex;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

const IDENTIFIER: &str = "net.lightouch.mmk";

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub captures: Vec<PathBuf>,
    pub out: PathBuf,
    pub config: Option<PathBuf>,
    pub starts: Option<PathBuf>,
    pub first_id: Option<u32>,
    pub idle: Option<f64>,
    pub fields: Option<bool>,
    /// One of `region::REGIONS` (needed).
    pub region: String,
}

/// The arguments of `--rebuild`, when given.
pub fn args(argv: &[String]) -> Option<Result<Args, String>> {
    let i = argv.iter().position(|a| a == "--rebuild")?;
    Some(parse(&argv[i + 1..]))
}

fn parse(rest: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut out = None;
    let mut it = rest.iter();
    while let Some(x) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match x.as_str() {
            "--out" => out = Some(PathBuf::from(val("--out")?)),
            "--config" => a.config = Some(PathBuf::from(val("--config")?)),
            "--starts" => a.starts = Some(PathBuf::from(val("--starts")?)),
            "--region" => {
                a.region = crate::region::known(&val("--region")?)
                    .ok_or("--region: tw or jp")?
                    .into()
            }
            "--first-id" => {
                a.first_id = Some(
                    val("--first-id")?
                        .parse()
                        .map_err(|e| format!("--first-id: {e}"))?,
                )
            }
            "--idle" => a.idle = Some(val("--idle")?.parse().map_err(|e| format!("--idle: {e}"))?),
            "--fields" => {
                a.fields = Some(match val("--fields")?.as_str() {
                    "on" => true,
                    "off" => false,
                    v => return Err(format!("--fields: on or off, not {v}")),
                })
            }
            // Any other option is refused, not taken for a capture's path (`-j 1` was read as two paths, E19): a
            // capture whose name starts with `-` is given as `./-name`.
            _ if x.starts_with('-') => return Err(format!("unknown option {x}")),
            _ => a.captures.push(PathBuf::from(x)),
        }
    }
    a.out = out.ok_or("--out <folder> is needed")?;
    if a.captures.is_empty() {
        return Err("no capture given".into());
    }
    if a.region.is_empty() {
        return Err(
            "--region tw|jp is needed: the captures do not tell which service they are of".into(),
        );
    }
    Ok(a)
}

/// The app's data folder, as Tauri gives it on Windows (settings, fights, log, core, extensions).
fn app_dir() -> Option<PathBuf> {
    #[cfg(feature = "dev")]
    if let Some(d) = crate::dev::dev_data_dir() {
        return Some(d);
    }
    std::env::var_os("LOCALAPPDATA")
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join(IDENTIFIER))
}

/// Run `--rebuild`: the exit code.
pub fn main(a: Args) -> i32 {
    // Every line goes to stderr; rebuild.log is a copy, and a copy that cannot be kept is said there once.
    let path = a.out.join("rebuild.log");
    let mut log = std::fs::create_dir_all(&a.out)
        .and_then(|()| std::fs::File::create(&path))
        .map_err(|e| eprintln!("rebuild: {}: {e}", path.display()))
        .ok();
    let mut say = |line: &str| {
        eprintln!("{line}");
        if let Some(f) = log.as_mut()
            && let Err(e) = writeln!(f, "{line}")
        {
            eprintln!(
                "rebuild: {}: {e}; the lines from here are on stderr only",
                path.display()
            );
            log = None;
        }
    };
    match run(&a, &mut say) {
        Ok(n) => {
            say(&format!("done: {n} fights"));
            0
        }
        Err(e) => {
            say(&format!("error: {e}"));
            1
        }
    }
}

/// The captures named, in order: a folder's .pcap files by name.
/// The capture files `named` (a folder: its .pcap files), every one there; and the other files named are there too:
/// a path given that is not there is an error before anything is read.
fn captures(named: &[PathBuf], others: &[&Path]) -> Result<Vec<PathBuf>, String> {
    let there = |p: &Path| match p.try_exists() {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("{}: not there", p.display())),
        Err(e) => Err(format!("{}: {e}", p.display())),
    };
    for p in others {
        there(p)?;
    }
    let mut v = vec![];
    for p in named {
        there(p)?;
        if p.is_dir() {
            let mut f: Vec<PathBuf> = std::fs::read_dir(p)
                .map_err(|e| format!("{}: {e}", p.display()))?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "pcap"))
                .collect();
            f.sort();
            if f.is_empty() {
                return Err(format!("{}: no .pcap in it", p.display()));
            }
            v.extend(f);
        } else {
            v.push(p.clone());
        }
    }
    Ok(v)
}

fn same_place(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn run(a: &Args, say: &mut dyn FnMut(&str)) -> Result<usize, String> {
    let data_dir = app_dir().ok_or("the app's folder is not known (LOCALAPPDATA)")?;
    let region = crate::region::known(&a.region).ok_or("--region tw|jp is needed")?;
    if own_data(&a.out, &data_dir) {
        return Err(format!(
            "{} is the app's own data: rebuild into another folder",
            a.out.display()
        ));
    }
    let others: Vec<&Path> = a
        .config
        .iter()
        .chain(&a.starts)
        .map(PathBuf::as_path)
        .collect();
    let pcaps = captures(&a.captures, &others)?;
    say(&format!(
        "MMK {} (commit {}): {} captures → {}",
        env!("CARGO_PKG_VERSION"),
        crate::COMMIT,
        pcaps.len(),
        a.out.display()
    ));

    // The settings as live; --idle and --fields stand in for theirs.
    let config = settings(
        a.config
            .as_deref()
            .map_or_else(|| data_dir.join("config.json"), Path::to_path_buf),
        a.config.is_some(),
        say,
    )?;
    let idle = a.idle.unwrap_or(config.idle_secs);
    let record_fields = a.fields.unwrap_or(config.record_fields);
    let port = config.port;
    say(&format!(
        "idle {idle} s, open-world fights {}, port {port}",
        if record_fields { "kept" } else { "left out" }
    ));

    let dec = crate::core_dl::local(&data_dir.join("core"))?
        .ok_or("no core: the app has not downloaded one yet (or set MMK_CORE_DLL)")?;
    say(&format!(
        "core {} ({})",
        dec.info.core_version,
        dec.path.display()
    ));

    // Kept files of the output found not to read or open (each logged as found), said again at the end.
    let found = std::sync::Arc::new(crate::fs::Found::default());
    let mut store = Store::open(a.out.join(profile::DIR), region, 100_000, found.clone());
    let mut tracker = Tracker::new(idle);
    let ext = crate::tracker::no_extensions();
    if config.extensions {
        let work = a.out.join(".mmk-ext");
        let folders = mmk_ext::host::Folders {
            extensions: &data_dir.join("extensions"),
            unpack: &work.join("unpack"),
            data: &work.join("data"),
        };
        *ext.lock() = mmk_ext::host::Host::load(
            &folders,
            env!("CARGO_PKG_VERSION"),
            &crate::texts::languages(),
            &config.extensions_off,
            &config.extension_order,
        );
        for i in ext.lock().list() {
            match &i.error {
                None if !i.enabled => say(&format!("extension {} turned off", i.id)),
                None => say(&format!("extension {} {} loaded", i.id, i.version)),
                Some(e) => return Err(format!("extension {}: {e}", i.source)),
            }
        }
        let order = ext.lock().order();
        say(&format!(
            "preprocessors: {:?}; middleware: {:?}",
            order.preprocessor, order.middleware
        ));
    }
    // The game's tables, with its field zones: without them every open-world fight would be kept.
    say(&format!("service {region}"));
    let game = match dec.call(crate::game::load_request(String::new(), region)) {
        Ok(response::Kind::GameData(g)) => Some(g),
        Ok(_) => return Err("game data: unexpected answer".into()),
        Err(e) if record_fields => {
            say(&format!("game data: {e}"));
            None
        }
        Err(e) => {
            return Err(format!(
                "game data: {e}; leaving open-world fights out needs the game's field zones"
            ));
        }
    };
    match &game {
        Some(g) if g.field_zones.is_empty() && !record_fields => {
            return Err(
                "game data has no field zones; leaving open-world fights out needs them".into(),
            );
        }
        Some(g) => {
            say(&format!("game data: {} field zones", g.field_zones.len()));
            tracker.use_game(g);
        }
        None => {}
    }
    tracker.fights.record_fields = record_fields;
    tracker
        .fights
        .number_from(a.first_id.unwrap_or_else(|| store.first_id()));
    tracker.fights.set_recording(true);
    let tracker = Arc::new(Mutex::new(tracker));

    // A core as the app's at its start.
    let ready =
        |dec: &Core, resume: v1::Resume| -> Result<std::sync::mpsc::Receiver<v1::Events>, String> {
            let rx = Tracker::connect(&ext, dec, false)?;
            if let Some(g) = &game {
                dec.ask(request::Kind::UseGameData(v1::UseGameData {
                    game: Some(g.clone()),
                }))?;
            }
            dec.ask(request::Kind::Resume(resume))?;
            Ok(rx)
        };
    let mut rx = ready(&dec, v1::Resume::default())?;
    let mut dec = dec;
    let starts_path = a
        .starts
        .clone()
        .unwrap_or_else(|| data_dir.join(crate::starts::FILE));
    let starts = crate::starts::read(&starts_path)?;
    say(&format!(
        "app starts from {}: {}",
        starts_path.display(),
        starts.at.len()
    ));
    let mut files = crate::pcap::Files::new(pcaps)?;
    let mut news = News::default();
    let mut joins = Joins::new(&starts);
    while let Some((ts, data, start)) = files.next_packet()? {
        if let Some((prev, restarted)) = joins.next(ts, start)? {
            let (a, b) = (
                crate::engine::local_stamp(prev),
                crate::engine::local_stamp(ts),
            );
            say(&format!(
                "{a} → {b}: {}",
                if restarted {
                    "the app started again"
                } else {
                    "goes on"
                }
            ));
            if restarted {
                // As the app restarts: the fight going on is saved and closed, and a new core takes over who is
                // who as the last one left it (world.pb) when that is recent enough. It tells the zone again once
                // the game's connection shows it is the same one; until then, as live, the zone is not known.
                // The packets fed end first, as capturing stops when the app quits: the core hands over what it
                // held back.
                let got = hand_over(&dec, &rx, &tracker, &ext, &mut news)?;
                keep(&mut store, &tracker, got);
                let world = dec
                    .resume_state()
                    .filter(|_| ts - prev < crate::engine::WORLD_MAX_AGE.as_secs_f64())
                    .unwrap_or_default();
                let got = tracker.lock().restart();
                keep(&mut store, &tracker, got);
                Tracker::disconnect(&dec);
                lost(&dec, say);
                // SAFETY: the core loaded above, again.
                let next = unsafe { Core::load(&dec.path) }?;
                rx = ready(&next, world)?;
                dec = next;
            }
        }
        let fed = dec.feed(ts, data, start, port);
        lost(&dec, say);
        fed?;
        let got = crate::tracker::apply(&tracker, &ext, rx.try_iter(), &mut news);
        keep(&mut store, &tracker, got);
        if let Some(e) = news.ended.take() {
            return Err(e);
        }
    }
    // The last recording ends as capturing does: the core hands over what it held back.
    let got = hand_over(&dec, &rx, &tracker, &ext, &mut news)?;
    keep(&mut store, &tracker, got);
    let got = tracker.lock().finish();
    keep(&mut store, &tracker, got);
    Tracker::disconnect(&dec);
    lost(&dec, say);
    store.history().wait();
    store.finish();
    // Each profile made, by its fights (the folders' names carry the accounts' numbers: not written here).
    let mut n = 0;
    let dirs: Vec<PathBuf> = crate::region::REGIONS
        .iter()
        .flat_map(|r| profile::of_region(store.root(), r))
        .collect();
    for (i, d) in dirs.iter().enumerate() {
        let h = crate::history::History::open(profile::fights(d), 100_000, region, &found);
        let saved = h.summaries(vec![]);
        say(&format!("profile {}: {} fights", i + 1, saved.len()));
        for s in &saved {
            say(&format!(
                "{} {} {:.0}s {}",
                s.id,
                h.path(s.id)
                    .and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()))
                    .unwrap_or_default(),
                s.duration,
                s.total
            ));
        }
        n += saved.len();
    }
    for p in found.told() {
        say(&format!("{}: {}", p.r#where, p.message));
    }
    Ok(n)
}

/// What the facts made, saved in the profile in use; then the profile follows whose game it is, as live.
/// The packets fed end (as capturing stops): the core hands over what it held back, taken in here.
fn hand_over(
    dec: &impl EndFeed,
    rx: &Receiver<v1::Events>,
    tracker: &Mutex<Tracker>,
    ext: &Mutex<mmk_ext::host::Host>,
    news: &mut News,
) -> Result<Applied, String> {
    dec.end_feed()?;
    Ok(crate::tracker::apply(tracker, ext, rx.try_iter(), news))
}

fn keep(store: &mut Store, tracker: &Mutex<Tracker>, mut got: Applied) {
    got.save(&store.history());
    profile::follow(store, &mut tracker.lock());
}

/// `out` is the app's data folder, or in its profiles, or one of the services' folders of earlier versions (left alone).
fn own_data(out: &Path, data_dir: &Path) -> bool {
    let profiles = data_dir.join(profile::DIR);
    same_place(out, data_dir)
        || out
            .canonicalize()
            .ok()
            .zip(profiles.canonicalize().ok())
            .is_some_and(|(o, p)| o.starts_with(p))
        || out.starts_with(&profiles)
        || crate::region::REGIONS.iter().any(|r| {
            same_place(out, &data_dir.join(r)) || same_place(out, &data_dir.join(r).join("fights"))
        })
}

/// Where one capture is followed by another, in packets' order: whether the app started again between them.
struct Joins<'a> {
    starts: &'a crate::starts::Starts,
    /// The latest packet's time so far.
    last: Option<f64>,
}

impl<'a> Joins<'a> {
    fn new(starts: &'a crate::starts::Starts) -> Self {
        Self { starts, last: None }
    }

    /// For a packet at `ts` (`start`: the first of its capture): at a capture following another, the time the one
    /// before ended and whether the app started again since; an error when the record of starts does not tell (it
    /// begins after that). `None` within a capture, and at the first.
    fn next(&mut self, ts: f64, start: bool) -> Result<Option<(f64, bool)>, String> {
        let prev = self.last;
        self.last = Some(prev.map_or(ts, |l| l.max(ts)));
        match (start, prev) {
            (true, Some(prev)) => self
                .starts
                .between(prev, ts)
                .map(|r| Some((prev, r)))
                .map_err(|e| {
                    format!(
                        "{} → {}: {e}",
                        crate::engine::local_stamp(prev),
                        crate::engine::local_stamp(ts)
                    )
                }),
            _ => Ok(None),
        }
    }
}

/// What the core's callbacks could not pass on since last told, said (rebuild.log and stderr).
fn lost(dec: &Core, say: &mut dyn FnMut(&str)) {
    for l in dec.lost_news() {
        say(&format!("core callback: {l}"));
    }
}

/// The settings captures are read with, as live: `path` (which has to be there when `named`), else the app's
/// defaults. Read only (not through `config::KeptFile::load`, which sets an unreadable file aside).
fn settings(path: PathBuf, named: bool, say: &mut dyn FnMut(&str)) -> Result<Config, String> {
    if !named && !path.is_file() {
        say("settings: the app's defaults");
        return Ok(Config::default());
    }
    let bytes = crate::fs::read_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let config: Config =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    say(&format!("settings from {}", path.display()));
    Ok(config.clamped())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Sender, channel};

    /// A core whose held-back facts (a zone at `t` 5) come when fed packets end.
    struct HeldBack(Sender<v1::Events>, Result<(), String>);

    impl EndFeed for HeldBack {
        fn end_feed(&self) -> Result<(), String> {
            let zone = v1::Event {
                kind: Some(v1::event::Kind::Zone(v1::Zone { t: 5.0, zone: 3 })),
            };
            self.0
                .send(v1::Events {
                    t: 5.0,
                    events: vec![zone],
                    message: None,
                })
                .unwrap();
            self.1.clone()
        }
    }

    #[test]
    fn what_the_core_held_back_is_taken_in_once_fed_packets_end() {
        let (tx, rx) = channel();
        let tracker = Mutex::new(Tracker::new(20.0));
        let ext = Mutex::new(mmk_ext::host::Host::none());
        let mut news = News::default();
        let got = hand_over(
            &HeldBack(tx.clone(), Ok(())),
            &rx,
            &tracker,
            &ext,
            &mut news,
        )
        .unwrap();
        assert_eq!(got.last_t, Some(5.0));
        assert_eq!(tracker.lock().fights.zone, Some(3));
        // The core refusing it is the rebuild's failure.
        let e = hand_over(
            &HeldBack(tx, Err("no".into())),
            &rx,
            &tracker,
            &ext,
            &mut news,
        );
        assert_eq!(e.err().as_deref(), Some("no"));
    }

    /// A capture that follows another is a restart when the record of starts has one between them, goes on when it
    /// has none, and is an error when the record begins after the one before ended (#18: it was taken as going on).
    #[test]
    fn a_capture_after_another_is_told_by_the_record_of_starts() {
        let starts = crate::starts::Starts {
            since: 10_000,
            at: vec![10_000, 20_500],
            missed: false,
        };
        let mut j = Joins::new(&starts);
        // The first capture: no join; within it, none either.
        assert_eq!(j.next(11.0, true), Ok(None));
        assert_eq!(j.next(12.0, false), Ok(None));
        // Packets of recordings made at once may come a little out of order: the latest ends the capture.
        assert_eq!(j.next(19.0, false), Ok(None));
        assert_eq!(j.next(18.0, false), Ok(None));
        assert_eq!(j.next(20.0, true), Ok(Some((19.0, false))));
        assert_eq!(j.next(21.0, true), Ok(Some((20.0, true))));
        let before = crate::starts::Starts {
            since: 30_000,
            at: vec![30_000],
            missed: false,
        };
        let mut j = Joins::new(&before);
        assert_eq!(j.next(29.0, true), Ok(None));
        let e = j.next(31.0, true).unwrap_err();
        assert!(e.contains(crate::starts::FILE), "{e}");
    }

    /// An option it does not know is an error, with one dash or two (E19: `-j 1` was taken for two capture paths).
    #[test]
    fn an_unknown_option_is_refused() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        for opt in ["-j", "--jobs", "-"] {
            let e = args(&s(&[
                "MMK.exe",
                "--rebuild",
                opt,
                "1",
                "--out",
                "o",
                "a.pcap",
                "--region",
                "tw",
            ]))
            .unwrap()
            .err();
            assert_eq!(e, Some(format!("unknown option {opt}")));
        }
        let a = args(&s(&[
            "MMK.exe",
            "--rebuild",
            "./-j",
            "--out",
            "o",
            "--region",
            "tw",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(a.captures, [PathBuf::from("./-j")]);
    }

    /// Every path given is there before anything is read: a capture, a folder of captures (with one at least), and
    /// the config and starts files named.
    #[test]
    fn a_path_given_that_is_not_there_is_an_error_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let (a, b) = (d.join("a.pcap"), d.join("caps"));
        std::fs::write(&a, b"").unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(b.join("2.pcap"), b"").unwrap();
        std::fs::write(b.join("1.pcap"), b"").unwrap();
        std::fs::write(b.join("notes.txt"), b"").unwrap();
        let config = d.join("config.json");
        std::fs::write(&config, b"{}").unwrap();
        assert_eq!(
            captures(&[a.clone(), b.clone()], &[&config]),
            Ok(vec![a.clone(), b.join("1.pcap"), b.join("2.pcap")])
        );
        let gone = d.join("gone.pcap");
        let e = captures(&[a.clone(), gone], &[]).unwrap_err();
        assert!(e.contains("gone.pcap"), "{e}");
        let e = captures(std::slice::from_ref(&a), &[&d.join("starts.json")]).unwrap_err();
        assert!(e.contains("starts.json"), "{e}");
        let empty = d.join("empty");
        std::fs::create_dir(&empty).unwrap();
        let e = captures(&[a, empty], &[]).unwrap_err();
        assert!(e.contains("no .pcap"), "{e}");
    }

    #[test]
    fn arguments() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(args(&s(&["MMK.exe"])), None);
        let a = args(&s(&[
            "MMK.exe",
            "--rebuild",
            "a.pcap",
            "caps",
            "--out",
            "o",
            "--starts",
            "s.json",
            "--first-id",
            "7",
            "--fields",
            "off",
            "--region",
            "jp",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(
            a.captures,
            vec![PathBuf::from("a.pcap"), PathBuf::from("caps")]
        );
        assert_eq!(
            (
                a.out,
                a.starts,
                a.first_id,
                a.fields,
                a.idle,
                a.region.as_str()
            ),
            (
                PathBuf::from("o"),
                Some(PathBuf::from("s.json")),
                Some(7),
                Some(false),
                None,
                "jp"
            )
        );
        // The service is not guessed (captures of jp were kept as tw's): without --region, an error.
        let e = args(&s(&["MMK.exe", "--rebuild", "a.pcap", "--out", "o"]))
            .unwrap()
            .unwrap_err();
        assert!(e.contains("--region"), "{e}");
        assert!(
            args(&s(&["MMK.exe", "--rebuild", "a.pcap"]))
                .unwrap()
                .is_err()
        );
        assert!(
            args(&s(&["MMK.exe", "--rebuild", "--out", "o"]))
                .unwrap()
                .is_err()
        );
        assert!(
            args(&s(&[
                "MMK.exe",
                "--rebuild",
                "a.pcap",
                "--out",
                "o",
                "--fields",
                "maybe"
            ]))
            .unwrap()
            .is_err()
        );
    }

    /// A region not known is refused, not taken for one (the service is not guessed).
    #[test]
    fn a_region_not_known_is_refused() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let e = args(&s(&[
            "MMK.exe",
            "--rebuild",
            "a.pcap",
            "--out",
            "o",
            "--region",
            "xx",
        ]))
        .unwrap()
        .unwrap_err();
        assert!(e.contains("--region"), "{e}");
    }

    /// The config and starts files named are there before anything is read, as the captures are (the app's folder
    /// comes from LOCALAPPDATA, there on Windows; elsewhere give it to the test run).
    #[test]
    fn the_config_and_starts_named_are_there_before_anything_is_read() {
        assert!(app_dir().is_some(), "LOCALAPPDATA is needed");
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let pcap = d.join("a.pcap");
        std::fs::write(&pcap, b"").unwrap();
        let (config, starts) = (d.join("config.json"), d.join("starts.json"));
        std::fs::write(&config, b"{}").unwrap();
        std::fs::write(&starts, b"").unwrap();
        let a = |config: &Path, starts: &Path| Args {
            out: d.join("out"),
            captures: vec![pcap.clone()],
            config: Some(config.to_path_buf()),
            starts: Some(starts.to_path_buf()),
            region: "tw".into(),
            ..Args::default()
        };
        let mut said = vec![];
        for (args, gone) in [
            (a(&d.join("gone-config.json"), &starts), "gone-config.json"),
            (a(&config, &d.join("gone-starts.json")), "gone-starts.json"),
        ] {
            let e = run(&args, &mut |m| said.push(m.to_string())).unwrap_err();
            assert!(e.contains(gone), "{e}");
        }
        assert!(said.is_empty(), "{said:?}");
    }
}
