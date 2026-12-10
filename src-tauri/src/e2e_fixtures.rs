//! What the app would send the UI for a few saved fights, written as JSON: the raw material of the UI's end-to-end
//! test data (e2e/fixtures/). Built only with the `fixture-gen` feature; run it on the machine that has the records:
//!
//! ```text
//! MMK_FIXTURE_REGION=<tw|jp> MMK_FIXTURE_IN=<folder of .mmkr files> [MMK_CORE_DLL=<mmk_core.dll>] \
//!   [MMK_FIXTURE_OUT=<folder>] [MMK_FIXTURE_IDS=<id>:<written as>,…] \
//!   cargo test -p mmk --lib --features fixture-gen -- --ignored --exact e2e_fixtures::write_e2e_fixtures
//! ```
//!
//! Each fight's file holds its summary, its view as played again every [FRAME_EVERY] seconds up to its end
//! (what `replay_view` answers), its per-skill timeline and the hits of its leading players. What it writes is
//! the real thing (players' names, the game's keys and names): it goes to `.fixture-raw/` (ignored by git, and a
//! test fails when anything there is committed) or a folder outside this repository, never anywhere else in it,
//! and is made up before anything of it is committed.
//!
//! - MMK_FIXTURE_REGION: the service the records were made in; the history is opened, and the game data read, as
//!   that service's.
//! - MMK_CORE_DLL: the core that reads the game's tables (hits are worked out with them); with it named, game data
//!   that does not load stops the run. Without it, hits are worked out without the tables and no names.json is
//!   written.
//! - MMK_FIXTURE_IDS writes a fight under another id (its file name, `summary.id` and each frame's `view.id`): a
//!   fight's id is only its place in one history, so the same fight recorded again keeps the id the e2e tests know
//!   it by.
//!
//! Every record in MMK_FIXTURE_IN must be read and made in MMK_FIXTURE_REGION, and each id named there must be among
//! them, or nothing is written. The records are read from a copy in the system's temporary folder (opening a history
//! writes to it), removed when the run ends, also when it stops on the way.
use std::collections::HashSet;
use std::path::PathBuf;

use mmk_meter::view::Role;
use serde_json::json;

use crate::history::{self, History};
use crate::replay::Replays;

/// Seconds between the frames written.
const FRAME_EVERY: f64 = 2.0;
/// Players whose hits are written (the leading ones, and ours).
const HIT_PLAYERS: usize = 5;

/// The folder in this repository the raw files may go to (.gitignore).
const RAW: &str = ".fixture-raw";

/// This repository's root.
fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Why the raw files may not go to `out` (an existing folder): inside this repository but not in [RAW].
fn refused(out: &std::path::Path) -> Option<&'static str> {
    let out = out.canonicalize().ok()?;
    let repo = repo().canonicalize().ok()?;
    (out.starts_with(&repo) && !out.starts_with(repo.join(RAW)))
        .then_some("inside the repository; real names may only go to .fixture-raw/ or outside it")
}

#[test]
fn raw_files_stay_out_of_the_repository() {
    let tmp = std::env::temp_dir();
    assert_eq!(refused(&tmp), None);
    let raw = repo().join(RAW).join("check");
    std::fs::create_dir_all(&raw).unwrap();
    assert_eq!(refused(&raw), None);
    let _ = std::fs::remove_dir_all(&raw);
    assert!(refused(&repo().join("e2e")).is_some());
    assert!(refused(&repo()).is_some());
}

#[test]
#[ignore]
fn write_e2e_fixtures() {
    let region = region_of(std::env::var("MMK_FIXTURE_REGION").ok().as_deref());
    let input = PathBuf::from(std::env::var("MMK_FIXTURE_IN").expect("MMK_FIXTURE_IN"));
    let out = std::env::var_os("MMK_FIXTURE_OUT").map_or_else(|| repo().join(RAW), PathBuf::from);
    std::fs::create_dir_all(&out).unwrap();
    if let Some(why) = refused(&out) {
        panic!("MMK_FIXTURE_OUT {}: {why}", out.display());
    }
    // Seconds per point of the charts, and charted actors: as the app starts with.
    let defaults = crate::config::Config::default();
    let (step, chart) = (defaults.chart_step, defaults.chart_actors as usize);
    // The game's tables, read by the core named (MMK_CORE_DLL): hits are worked out with them.
    // SAFETY: named by whoever runs this.
    let dec = std::env::var_os("MMK_CORE_DLL")
        .map(|p| unsafe { crate::mmk_core::Core::load(&PathBuf::from(p)) }.unwrap());
    let fights = read_input(&input, region, dec.as_ref(), &std::env::temp_dir());
    let (h, game) = (&fights.history, &fights.game);
    let ids = written_as(&std::env::var("MMK_FIXTURE_IDS").unwrap_or_default());
    let saved = h.summaries(vec![]);
    for id in ids.keys() {
        assert!(
            saved.iter().any(|s| s.id == *id),
            "MMK_FIXTURE_IDS names fight {id}, not in MMK_FIXTURE_IN"
        );
    }
    // The game's names as the UI gets them (`game_names`), for e2e-fixtures.mjs to cut down to those the
    // fights use.
    match game {
        Some(g) => std::fs::write(
            out.join("names.json"),
            serde_json::to_vec(&crate::game::GameNames::from(g)).unwrap(),
        )
        .unwrap(),
        None => eprintln!(
            "no game data (MMK_CORE_DLL, and the client installed here): names.json is not written"
        ),
    }
    let replays = Replays::default();
    for mut summary in saved {
        let id = summary.id;
        let as_id = ids.get(&id).copied().unwrap_or(id);
        let path = h.path(id).unwrap();
        let end = replays.view(id, &path, f64::MAX, step, chart).unwrap().end;
        let mut frames = vec![];
        let mut at = 0.0;
        loop {
            frames.push(replays.view(id, &path, at, step, chart).unwrap());
            if at >= end {
                break;
            }
            at = (at + FRAME_EVERY).min(end);
        }
        for f in &mut frames {
            f.view.id = as_id;
        }
        summary.id = as_id;
        let detail = h.load_detail(id, step).unwrap();
        let last = &frames.last().unwrap().view;
        // Each player with their pets, as the analysis page asks for them.
        let mut players: Vec<_> = last
            .actors
            .iter()
            .filter(|a| matches!(a.kind, Role::Player | Role::Me))
            .collect();
        players.sort_by_key(|a| std::cmp::Reverse(a.total));
        let ours = players.iter().position(|a| matches!(a.kind, Role::Me));
        let picked: Vec<_> = players
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < HIT_PLAYERS || Some(*i) == ours)
            .map(|(_, a)| *a)
            .collect();
        let playable = history::playable(&path).unwrap();
        let hits: Vec<_> = picked
            .iter()
            .map(|p| {
                let mut who = vec![p.id];
                who.extend(
                    last.actors
                        .iter()
                        .filter(|a| a.pet.is_some_and(|(_, owner)| owner == p.id))
                        .map(|a| a.id),
                );
                let set: HashSet<u64> = who.iter().copied().collect();
                let log = mmk_meter::hits::hit_log(
                    &playable.snapshot,
                    &playable.events,
                    playable.idle,
                    &set,
                    game.as_ref(),
                )
                .unwrap();
                json!({ "who": who, "log": log })
            })
            .collect();
        let doc = json!({ "summary": summary, "frames": frames, "detail": detail, "hits": hits });
        let name = format!("{as_id}.json");
        std::fs::write(out.join(&name), serde_json::to_vec(&doc).unwrap()).unwrap();
        println!(
            "{name}: {} frames, end {end:.1}s, hits of {} players",
            frames.len(),
            hits.len()
        );
    }
}

/// The fights to write and the game data to work their hits out with: a copy of the records, removed when this is
/// dropped (also when the run stops on the way: the copy holds real names).
struct Fights {
    history: std::sync::Arc<History>,
    game: Option<mmk_proto::v1::GameData>,
    _copy: tempfile::TempDir,
}

/// The records in `input`, made in `region`, opened as a history in a copy under `tmp` (opening one writes its index
/// and prunes old fights), and `region`'s game data as `dec` reads it. Every record must be read and made in
/// `region`, and game data asked of `dec` must load: otherwise the run stops, and the copy goes.
fn read_input(
    input: &std::path::Path,
    region: &str,
    dec: Option<&impl crate::mmk_core::Requests>,
    tmp: &std::path::Path,
) -> Fights {
    let copy = tempfile::Builder::new()
        .prefix("mmk-e2e-fixtures-")
        .tempdir_in(tmp)
        .unwrap();
    let dir = copy.path();
    let mut records = 0;
    for e in std::fs::read_dir(input).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "mmkr") {
            let b = std::fs::read(&p).unwrap();
            // One that does not parse is counted below, as History::open does not read it.
            if let Ok(r) = history::parse(&b) {
                assert_eq!(
                    r.meta.region,
                    region,
                    "{}: made in another service than MMK_FIXTURE_REGION",
                    p.display()
                );
            }
            std::fs::write(dir.join(p.file_name().unwrap()), b).unwrap();
            records += 1;
        }
    }
    let found = crate::fs::Found::default();
    // Its service only marks fights it records, and it records none: the records' own is checked above.
    let history = History::open(dir.to_path_buf(), 100_000, region, &found);
    // A record not read would be a fight missing from the fixtures, not one to leave out quietly: History::open only
    // logs a record it cannot read, so count them.
    let problems = found.told();
    assert!(problems.is_empty(), "kept files not read: {problems:?}");
    assert_eq!(
        history.summaries(vec![]).len(),
        records,
        "records read, of those in MMK_FIXTURE_IN (see the log for the others)"
    );
    let game = dec.map(|d| game_data(d, &dir.join("game"), region));
    Fights {
        history,
        game,
        _copy: copy,
    }
}

/// MMK_FIXTURE_REGION: one of the services (`region::REGIONS`); none or another is refused.
fn region_of(spec: Option<&str>) -> &'static str {
    let spec = spec.unwrap_or_else(|| {
        panic!(
            "MMK_FIXTURE_REGION: the service the records were made in, one of {:?}",
            crate::region::REGIONS
        )
    });
    crate::region::known(spec).unwrap_or_else(|| {
        panic!(
            "MMK_FIXTURE_REGION: {spec:?} is not one of {:?}",
            crate::region::REGIONS
        )
    })
}

/// The game data of `region`, read by `dec` (its cache in `dir`): a core named to read it that does not, or reads
/// another service's, stops the run, so no fixtures are written with hits worked out without the tables.
fn game_data(
    dec: &impl crate::mmk_core::Requests,
    dir: &std::path::Path,
    region: &str,
) -> mmk_proto::v1::GameData {
    std::fs::create_dir_all(dir).unwrap();
    crate::game::load(dec, dir, region)
        .unwrap_or_else(|e| panic!("MMK_CORE_DLL: the game data did not load: {e}"))
}

/// MMK_FIXTURE_IDS: `<id>:<written as>` pairs, comma-separated.
fn written_as(spec: &str) -> std::collections::HashMap<u32, u32> {
    spec.split(',')
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            let (a, b) = p
                .split_once(':')
                .unwrap_or_else(|| panic!("MMK_FIXTURE_IDS: {p:?} is not <id>:<written as>"));
            let n = |x: &str| {
                x.trim()
                    .parse::<u32>()
                    .unwrap_or_else(|_| panic!("MMK_FIXTURE_IDS: {x:?} is not an id"))
            };
            (n(a), n(b))
        })
        .collect()
}

#[test]
fn ids_are_read_as_pairs() {
    let m = written_as("21:3, 104:86");
    assert_eq!(m.get(&21), Some(&3));
    assert_eq!(m.get(&104), Some(&86));
    assert!(written_as("").is_empty());
}

#[test]
#[should_panic(expected = "is not <id>:<written as>")]
fn ids_without_a_pair_are_refused() {
    written_as("21");
}

#[test]
fn the_service_is_one_of_the_regions() {
    assert_eq!(region_of(Some("jp")), "jp");
    assert_eq!(region_of(Some("TW")), "tw");
}

#[test]
#[should_panic(expected = "MMK_FIXTURE_REGION: the service")]
fn no_service_is_refused() {
    region_of(None);
}

#[test]
#[should_panic(expected = "is not one of")]
fn another_service_is_refused() {
    region_of(Some("kr"));
}

/// A core that answers every request with an error, or with the game data of `Answers::1`.
struct Answers(Result<mmk_proto::v1::GameData, String>);

impl crate::mmk_core::Requests for Answers {
    fn call(
        &self,
        k: mmk_proto::v1::request::Kind,
    ) -> Result<mmk_proto::v1::response::Kind, String> {
        use mmk_proto::v1::{request, response};
        match k {
            request::Kind::LoadGameData(_) => self.0.clone().map(response::Kind::GameData),
            _ => Ok(response::Kind::Ack(Default::default())),
        }
    }
}

#[test]
#[should_panic(expected = "the game data did not load")]
fn game_data_that_does_not_load_stops_the_run() {
    let dir = tempfile::tempdir().unwrap();
    game_data(&Answers(Err("no client".into())), dir.path(), "tw");
}

#[test]
#[should_panic(expected = "the game data did not load")]
fn game_data_of_another_service_stops_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let jp = mmk_proto::v1::GameData {
        service: crate::region::to_v1("jp") as i32,
        ..Default::default()
    };
    game_data(&Answers(Ok(jp)), dir.path(), "tw");
}

#[test]
fn game_data_of_the_service_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let tw = mmk_proto::v1::GameData {
        service: crate::region::to_v1("tw") as i32,
        ..Default::default()
    };
    assert_eq!(
        game_data(&Answers(Ok(tw)), dir.path(), "tw").service,
        crate::region::to_v1("tw") as i32
    );
}

#[test]
fn game_data_of_another_service_than_tw_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let jp = mmk_proto::v1::GameData {
        service: crate::region::to_v1("jp") as i32,
        ..Default::default()
    };
    assert_eq!(
        game_data(&Answers(Ok(jp)), dir.path(), "jp").service,
        crate::region::to_v1("jp") as i32
    );
}

/// A record of fight `id`, made in `region`, in `dir`.
fn record(dir: &std::path::Path, id: u32, region: &str) {
    let start = mmk_meter::view::unix_now().floor();
    let meta = history::Meta {
        app: "0".into(),
        rules: mmk_meter::record::RULES_VERSION,
        id,
        start,
        zone: None,
        idle: 20.0,
        record_fields: false,
        anonymized: false,
        region: region.into(),
    };
    let summary = mmk_meter::view::FightSummary {
        id,
        start,
        duration: 1.0,
        total: 10,
        hits: 1,
        actors: 1,
        zone: None,
        top_actor: None,
        top_name: None,
        player: None,
        current: false,
        personal_only: false,
    };
    std::fs::write(
        dir.join(format!("{}_{id}.mmkr", start as u64)),
        history::encoded(&meta, &summary),
    )
    .unwrap();
}

/// The game data of `region`, as a core answers with it.
fn of(region: &str) -> Answers {
    Answers(Ok(mmk_proto::v1::GameData {
        service: crate::region::to_v1(region) as i32,
        ..Default::default()
    }))
}

#[test]
fn the_records_and_game_data_of_the_service_are_read() {
    let (input, tmp) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(input.path(), 1, "jp");
    record(input.path(), 2, "jp");
    let fights = read_input(input.path(), "jp", Some(&of("jp")), tmp.path());
    let ids: Vec<u32> = fights
        .history
        .summaries(vec![])
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(
        fights.game.as_ref().map(|g| g.service),
        Some(crate::region::to_v1("jp") as i32)
    );
    drop(fights);
    assert_eq!(
        std::fs::read_dir(tmp.path()).unwrap().count(),
        0,
        "the copy stays"
    );
}

#[test]
fn without_a_core_no_game_data_is_read() {
    let (input, tmp) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(input.path(), 1, "tw");
    let fights = read_input(input.path(), "tw", None::<&Answers>, tmp.path());
    assert!(fights.game.is_none());
}

#[test]
#[should_panic(expected = "made in another service than MMK_FIXTURE_REGION")]
fn records_of_another_service_are_refused() {
    let (input, tmp) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(input.path(), 1, "jp");
    read_input(input.path(), "tw", Some(&of("tw")), tmp.path());
}

#[test]
#[should_panic(expected = "records read, of those in MMK_FIXTURE_IN")]
fn a_record_not_read_stops_the_run() {
    let (input, tmp) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(input.path(), 1, "tw");
    std::fs::write(input.path().join("2_2.mmkr"), b"not a record").unwrap();
    read_input(input.path(), "tw", None::<&Answers>, tmp.path());
}

/// Game data asked of the core named that does not load stops the run, and the copy of the records (real names)
/// goes with it.
#[test]
fn game_data_that_does_not_load_stops_reading_and_the_copy_goes() {
    let (input, tmp) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(input.path(), 1, "tw");
    let stopped = std::panic::catch_unwind(|| {
        read_input(
            input.path(),
            "tw",
            Some(&Answers(Err("no client".into()))),
            tmp.path(),
        )
    });
    let why = stopped.err().expect("read on");
    let why = why.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(why.contains("the game data did not load"), "{why}");
    assert_eq!(
        std::fs::read_dir(tmp.path()).unwrap().count(),
        0,
        "the copy stays"
    );
}
