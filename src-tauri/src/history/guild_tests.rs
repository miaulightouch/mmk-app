use super::*;
use crate::meter::Meter;
use tempfile::tempdir;
use v1::{
    Region::{Jp, Tw},
    configure::Source,
    event::Body as Event,
};

const KEY: SourceKey = SourceKey {
    process: 1,
    source: 1,
};
const START: i64 = 1_800_000_000_000;

fn send(m: &mut Meter, facts: Vec<v1::Fact>) {
    m.observe(
        1,
        &v1::Event {
            body: Some(Event::Facts(v1::FactBatch { facts })),
        },
    );
}

fn setup(db: &History, region: v1::Region, recording: bool) -> (Meter, Worker) {
    let mut m = Meter::default();
    m.observed = true;
    let worker = db.attach(&mut m).unwrap();
    m.configured(
        1,
        &v1::Configure {
            client: Some(v1::Client {
                region: region as i32,
                ..Default::default()
            }),
            source: Some(if recording {
                Source::Recording(Default::default())
            } else {
                Source::Live(Default::default())
            }),
            ..Default::default()
        },
    );
    m.observe(
        1,
        &v1::Event {
            body: Some(Event::SourceStarted(v1::SourceStarted {
                source_generation: 1,
            })),
        },
    );
    (m, worker)
}

fn fact(body: Body, account: Option<&str>) -> v1::Fact {
    v1::Fact {
        ts_ns: START * 1_000_000,
        region: Tw as i32,
        source_generation: 1,
        source_zone: Some(1),
        account_id: account.map(str::to_owned),
        body: Some(body),
    }
}

fn local(account: Option<&str>) -> v1::Fact {
    fact(
        Body::Entity(v1::Entity {
            instance_id: 7,
            is_local: Some(true),
            character_id: Some("actor".into()),
            kind: v1::EntityKind::Player.into(),
            action: v1::EntityAction::Upsert.into(),
            ..Default::default()
        }),
        account,
    )
}

fn visit(account: &str) -> Vec<v1::Fact> {
    vec![
        fact(
            Body::Zone(v1::Zone {
                zone_generation: 1,
                zone_id: Some(4),
                field_channel: false,
            }),
            None,
        ),
        local(None),
        local(Some(account)),
    ]
}

fn line(time: i64, text: &str) -> v1::Fact {
    let mut f = fact(
        Body::Inventory(v1::InventorySnapshot {
            live_capture: true,
            instance_id: 7,
            character_id: "actor".into(),
            source_ms: time,
            guild_line: Some(text.into()),
            ..Default::default()
        }),
        Some("first"),
    );
    f.ts_ns = time * 1_000_000;
    f
}

#[test]
fn guild_worker_writes_without_combat_and_drains_on_shutdown() -> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    let (mut m, worker) = setup(&db, Tw, false);
    let mut facts = visit("first");
    facts.extend([line(START, "A"), local(None)]);
    send(&mut m, facts);
    worker.shutdown();
    assert_eq!(std::fs::read_dir(dir.path().join("guild"))?.count(), 1);
    assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

fn request() -> guild::Request {
    guild::Request {
        source: KEY,
        visit: "1".into(),
        start: None,
        end: None,
        search: String::new(),
        before: None,
    }
}

fn reader(m: Meter, db: &History) -> CombatReader {
    CombatReader::with_history(Arc::new(Mutex::new(m)), db.clone())
}

#[test]
fn guild_reopen_filters_only_verified_messages_in_arrival_order() -> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    let (mut m, worker) = setup(&db, Tw, false);
    let mut facts = visit("first");
    let confirm = facts.pop().unwrap();
    let mut unknown = line(START, "unknown");
    unknown.account_id = None;
    facts.extend([unknown, confirm, line(START - 1, "earlier")]);
    for n in 0..8 {
        let mut f = line(START, "invalid");
        let Some(Body::Inventory(i)) = &mut f.body else {
            unreachable!()
        };
        match n {
            0 => i.character_id = "other".into(),
            1 => i.instance_id += 1,
            2 => i.live_capture = false,
            3 => f.source_zone = Some(3),
            4 => f.source_generation = 3,
            5 => i.source_ms -= 1,
            6 => f.account_id = Some("other".into()),
            _ => f.region = Jp as i32,
        }
        facts.push(f);
    }
    facts.extend([
        line(START, "Tea[1]"),
        line(START, "Tea[1]"),
        line(START, "Tea2"),
        line(START + 1, "TEA[1]"),
        local(None),
        line(START + 2, "retired"),
    ]);
    send(&mut m, facts);
    worker.shutdown();
    assert!(reader(m, &db).guild_history(request()).is_err());

    let db = History::open(dir.path());
    for (region, account, recording) in [
        (Tw, "first", true),
        (Tw, "other", false),
        (Jp, "first", false),
        (Tw, "first", false),
    ] {
        let (mut m, _worker) = setup(&db, region, recording);
        let mut facts = visit(account);
        for f in &mut facts {
            f.region = region as i32
        }
        send(&mut m, facts);
        let r = reader(m, &db);
        let result = r.guild_history(request());
        if recording {
            assert!(result.is_err());
        } else if region != Tw || account != "first" {
            assert!(result.unwrap().rows.is_empty());
        } else {
            let page = result.unwrap();
            assert_eq!(page.rows.len(), 4);
            assert_eq!(page.rows[0].ms, START + 1);
            assert!(page.rows[1].text == "Tea2");
            let filtered = r
                .guild_history(guild::Request {
                    search: " tea[1] ".into(),
                    start: Some(START),
                    end: Some(START + 1),
                    ..request()
                })
                .unwrap();
            assert_eq!(filtered.rows.len(), 2);
            assert!(
                filtered
                    .rows
                    .iter()
                    .all(|r| r.ms == START && r.text == "Tea[1]")
            );
            assert!(
                r.guild_history(guild::Request {
                    visit: "2".into(),
                    ..request()
                })
                .is_err()
            );
            assert!(
                r.guild_history(guild::Request {
                    source: SourceKey { source: 2, ..KEY },
                    ..request()
                })
                .is_err()
            );
        }
    }
    Ok(())
}

#[test]
fn guild_revocation_loss_and_recordings_never_create_a_file() -> Result<(), HistoryError> {
    for case in [
        "recording",
        "unknown",
        "swapped",
        "loss",
        "pcap",
        "reset",
        "ended",
        "replaced",
        "unscoped",
        "early",
    ] {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let (mut m, worker) = setup(&db, Tw, case == "recording");
        let mut facts = visit("first");
        if case == "unknown" {
            facts.pop();
        }
        if case == "early" {
            facts.remove(1);
        }
        if case == "unscoped" {
            for f in &mut facts {
                f.source_zone = None
            }
        }
        send(&mut m, facts);
        match case {
            "swapped" => send(&mut m, vec![local(Some("second"))]),
            "loss" => m.lost(KEY),
            "pcap" => m.pong(
                1,
                &v1::Status {
                    state: v1::CaptureState::Running.into(),
                    pcap_dropped: 1,
                    ..Default::default()
                },
            ),
            "reset" => m.observe(
                1,
                &v1::Event {
                    body: Some(Event::CoreReset(Default::default())),
                },
            ),
            "ended" => m.stop(KEY),
            "replaced" => {
                let mut f = local(Some("first"));
                if let Some(Body::Entity(e)) = &mut f.body {
                    e.is_local = Some(false);
                }
                send(&mut m, vec![f]);
            }
            _ => (),
        }
        send(&mut m, vec![line(START, "ineligible")]);
        worker.shutdown();
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0, "{case}");
        assert!(reader(m, &db).guild_history(request()).is_err(), "{case}");
    }
    Ok(())
}

#[test]
fn guild_pages_do_not_skip_duplicates_or_cross_accounts() -> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    for account in ["first", "second"] {
        let (mut m, worker) = setup(&db, Tw, false);
        send(&mut m, visit(account));
        let mut f = line(START, "same");
        f.account_id = Some(account.into());
        send(&mut m, vec![f; 101]);
        worker.flush();
        let r = reader(m, &db);
        let first = r.guild_history(request()).unwrap();
        assert_eq!(first.rows.len(), 100);
        let last = r
            .guild_history(guild::Request {
                before: first.before,
                ..request()
            })
            .unwrap();
        assert_eq!(last.rows.len(), 1);
        assert!(last.before.is_none());
    }
    assert_eq!(std::fs::read_dir(dir.path().join("guild"))?.count(), 2);
    Ok(())
}

#[test]
fn guild_visit_change_in_one_batch_preserves_each_original_scope() -> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    let (mut m, worker) = setup(&db, Tw, false);
    let mut first = visit("first");
    first.push(line(START, "one"));
    let mut second = visit("second");
    let mut accepted = line(START, "two");
    accepted.account_id = Some("second".into());
    second.push(accepted);
    for f in &mut second {
        if let Some(Body::Zone(zone)) = &mut f.body {
            zone.zone_generation = 2;
        }
        f.source_zone = Some(2);
    }
    first.extend(second);
    first.push(line(START, "late"));
    send(&mut m, first);
    worker.shutdown();
    let r = reader(m, &db);
    assert!(r.guild_history(request()).is_err());
    let second = r
        .guild_history(guild::Request {
            visit: "2".into(),
            ..request()
        })
        .unwrap();
    assert_eq!(second.rows.len(), 1);
    assert!(second.rows[0].text == "two");
    let (mut m, _worker) = setup(&db, Tw, false);
    send(&mut m, visit("first"));
    let first = reader(m, &db).guild_history(request()).unwrap();
    assert_eq!(first.rows.len(), 1);
    assert!(first.rows[0].text == "one");
    Ok(())
}
