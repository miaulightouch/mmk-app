use super::*;
use serde_json::{from_value, json};

fn owner(visit: u64, instance: u64, account: Option<&str>) -> v1::Fact {
    let mut f = tagged(actor(), visit);
    f.personal_zone = Some(visit);
    f.account_id = account.map(str::to_owned);
    let Some(Body::Entity(e)) = &mut f.body else {
        unreachable!()
    };
    e.character_id = Some(instance.to_string());
    e.instance_id = instance;
    f
}

fn login(visit: u64, instance: u64, account: &str) -> Vec<v1::Fact> {
    vec![
        zone(-2, visit, false),
        owner(visit, instance, None),
        owner(visit, instance, Some(account)),
    ]
}

fn line() -> v1::Fact {
    tagged(
        fact(
            1,
            Body::Inventory(v1::InventorySnapshot {
                live_capture: true,
                instance_id: 7,
                character_id: "7".into(),
                source_ms: (T + S) / 1_000_000,
                guild_line: Some("message".into()),
                ..Default::default()
            }),
        ),
        1,
    )
}

fn request(source: SourceKey, visit: u64) -> guild::Request {
    from_value(json!({"source":source,"visit":visit.to_string(),"search":""})).unwrap()
}

#[test]
fn missed_zone_revokes_local_archives_during_export_but_not_a_share() -> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    let (mut m, worker) = source(&db, false, Tw)?;
    let mut first = login(1, 7, ACCOUNT);
    first.extend([line(), strike(2, 8, 25), tagged(movement(17), 1)]);
    append(&mut m, first);
    worker.flush();
    let meter = Arc::new(Mutex::new(m));
    let reader = CombatReader::with_history(meter.clone(), db.clone());
    let auth = reader.scope().unwrap();
    let rows = db.entries(&reader, &auth)?;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        reader.guild_history(request(auth.0, 1)).unwrap().rows.len(),
        1
    );
    let id = rows[0].id.parse().unwrap();
    let target = ReadTarget::Saved(id);
    let version = reader.query(query(target)).unwrap().source.version;
    assert!(
        reader
            .hit_at(target, 8, version, Playback::default())
            .is_ok()
    );
    let share = Share::default();
    assert_eq!(share.entries(&db)?.len(), 1);
    assert_eq!(share.guild_accounts(&db)?.len(), 1);

    let path = dir.path().join("result.csv");
    let exported = db.export(&reader, &auth, id, version, || {
        append(&mut meter.lock().unwrap(), vec![owner(2, 8, None)]);
        Ok(Some(path.clone()))
    })?;
    assert!(!exported && !path.exists());
    let cold = CombatReader::with_history(meter.clone(), History::open(dir.path()));
    for r in [&reader, &cold] {
        let summary = r.current().unwrap().unwrap();
        assert!(!summary.account_confirmed);
        assert_ne!(summary.history_visit.as_deref(), Some("2"));
        assert!(r.scope().is_err());
        assert!(db.entries(r, &auth).is_err());
        assert!(r.query(query(target)).is_err());
        assert!(r.hit_at(target, 8, version, Playback::default()).is_err());
        assert!(r.guild_history(request(auth.0, 1)).is_err());
        assert!(r.guild_history(request(auth.0, 2)).is_err());
        assert!(!db.delete_current(r, &auth, id, version)?);
    }
    append(
        &mut meter.lock().unwrap(),
        vec![
            owner(2, 8, Some(ACCOUNT)),
            line(),
            owner(1, 7, Some(ACCOUNT)),
        ],
    );
    worker.flush();
    assert!(reader.scope().is_err());
    let shared = ReadTarget::Shared {
        saved: id,
        alias: 1,
        region: Tw as i32,
    };
    assert!(reader.query(query(shared)).is_err());
    assert!(reader.query_in(query(shared), Some(&share)).is_ok());
    let chat = from_value(json!({"region":Tw as i32,"alias":1,"search":""})).unwrap();
    assert_eq!(share.guild_page(&db, chat)?.rows.len(), 1);

    append(&mut meter.lock().unwrap(), login(2, 8, "other"));
    assert!(reader.query(query(target)).is_err());
    assert!(
        reader
            .guild_history(request(auth.0, 2))
            .unwrap()
            .rows
            .is_empty()
    );
    append(&mut meter.lock().unwrap(), login(3, 9, ACCOUNT));
    assert!(reader.query(query(target)).is_ok());
    assert!(reader.guild_history(request(auth.0, 1)).is_err());
    assert_eq!(
        reader.guild_history(request(auth.0, 3)).unwrap().rows.len(),
        1
    );
    worker.shutdown();
    Ok(())
}

#[test]
fn inferred_visits_advance_even_after_loss_or_retirement_and_never_authorize() {
    for mode in [
        "normal",
        "missing-first",
        "before",
        "after",
        "retired",
        "same-instance",
        "personal",
        "source",
    ] {
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let key = m.current().unwrap();
        let drop = |m: &mut Meter| {
            m.pong(
                1,
                &v1::Status {
                    facts_dropped: 1,
                    state: v1::CaptureState::Running.into(),
                    ..Default::default()
                },
            )
        };
        if mode != "missing-first" {
            append(&mut m, login(1, 7, ACCOUNT));
            if mode == "before" {
                drop(&mut m);
            }
            assert!(current(&m).scope().is_some());
            assert_eq!(m.guild_scope(key, 1).is_some(), mode != "before");
        }
        if mode == "retired" {
            append(&mut m, vec![retire(1)]);
        }
        let mut next = owner(3, if mode == "same-instance" { 7 } else { 9 }, None);
        if mode == "personal" {
            next.source_zone = None;
        }
        if mode == "source" {
            next.personal_zone = None;
        }
        append(&mut m, vec![next]);
        if mode == "after" {
            drop(&mut m);
        }
        assert!(current(&m).scope().is_none(), "{mode}");
        assert!(m.guild_scope(key, 1).is_none());
        append(&mut m, login(2, 8, "other"));
        assert!(current(&m).scope().is_none(), "{mode}");
        assert!(m.guild_scope(key, 2).is_none());
        append(&mut m, vec![owner(3, 9, Some(ACCOUNT)), zone(-2, 3, false)]);
        assert!(current(&m).scope().is_none());
        append(&mut m, vec![owner(3, 9, None), owner(3, 9, Some(ACCOUNT))]);
        assert!(current(&m).scope().is_some());
        assert!(m.guild_scope(key, 3).is_some());
        start(&mut m, 2, Tw, false);
        let mut fresh = login(1, 7, ACCOUNT);
        for f in &mut fresh {
            f.source_generation = 2;
        }
        fresh.push(owner(4, 9, None));
        append(&mut m, fresh);
        assert!(m.guild_scope(m.current().unwrap(), 1).is_some());
        assert!(current(&m).scope().is_some());
    }
}

#[test]
fn inconsistent_or_personal_only_stamps_cannot_confirm_an_account() {
    for stamp in [0, 2] {
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let mut first = login(1, 7, ACCOUNT);
        first[2].personal_zone = Some(stamp);
        append(&mut m, first);
        assert!(current(&m).scope().is_none());
        assert!(m.guild_scope(m.current().unwrap(), 1).is_none());
    }
    for source in [None, Some(0), Some(2)] {
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        let mut first = owner(1, 7, Some(ACCOUNT));
        first.source_zone = source;
        append(&mut m, vec![first, actor()]);
        assert!(current(&m).scope().is_none(), "{source:?}");
    }
    assert!(current(&fixture(Some(ACCOUNT), Tw)).scope().is_some());
}

#[test]
fn foreign_traffic_neither_invalidates_nor_advances_the_authorized_visit()
-> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    let (mut m, worker) = source(&db, false, Tw)?;
    append(&mut m, login(2, 7, ACCOUNT));
    let key = m.current().unwrap();
    let mut malformed = owner(5, 8, None);
    if let Some(Body::Entity(e)) = &mut malformed.body {
        e.character_id = Some("08".into());
    }
    let mut foreign = owner(5, 8, None);
    if let Some(Body::Entity(e)) = &mut foreign.body {
        e.is_local = Some(false);
    }
    let mut conflicting = owner(5, 8, None);
    conflicting.personal_zone = Some(4);
    let mut chat = tagged(line(), 2);
    chat.personal_zone = Some(1);
    append(
        &mut m,
        vec![
            malformed,
            foreign,
            conflicting,
            owner(5, 0, None),
            tagged(strike(2, 5, 2), 5),
            tagged(movement(21), 5),
            chat,
            zone(-1, 1, false),
            owner(1, 7, Some("other")),
            owner(2, 7, Some(ACCOUNT)),
        ],
    );
    worker.flush();
    assert!(current(&m).scope().is_some());
    assert!(m.guild_scope(key, 2).is_some());
    assert!(db.guild_accounts()?.is_empty());
    append(&mut m, login(3, 9, "other"));
    assert!(current(&m).scope() == Some(scope("other", Tw)));
    worker.shutdown();
    Ok(())
}

#[test]
fn inferred_change_does_not_publish_a_final_batch_or_admit_late_traffic() -> Result<(), HistoryError>
{
    for recording in [false, true] {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let (mut m, worker) = source(&db, recording, Tw)?;
        let mut facts = login(1, 7, ACCOUNT);
        facts.extend([
            strike(2, 1, 25),
            tagged(movement(18), 1),
            owner(2, 8, None),
            owner(2, 8, Some(ACCOUNT)),
            line(),
            strike(20, 2, 25),
            tagged(movement(35), 1),
        ]);
        append(&mut m, facts);
        worker.shutdown();
        assert!(current(&m).scope().is_none());
        assert!(db.list(&scope(ACCOUNT, Tw))?.is_empty());
        assert!(db.guild_accounts()?.is_empty());
    }
    Ok(())
}

#[test]
fn late_marker_cannot_backfill_an_earlier_unauthorized_hit() -> Result<(), HistoryError> {
    for confirm_time in [2, -1] {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let (mut m, worker) = source(&db, false, Tw)?;
        append(&mut m, login(1, 7, ACCOUNT));
        append(
            &mut m,
            vec![
                owner(2, 8, None),
                owner(2, 8, Some(ACCOUNT)),
                tagged(strike(2, 1, 25), 2),
            ],
        );
        assert!(current(&m).scope().is_none());
        let mut arrival = login(2, 8, ACCOUNT);
        for f in &mut arrival {
            f.ts_ns = T + confirm_time * S;
        }
        append(&mut m, arrival);
        append(
            &mut m,
            vec![
                tagged(movement(17), 2),
                tagged(strike(24, 2, 75), 2),
                tagged(movement(39), 2),
            ],
        );
        worker.shutdown();
        let reopened = History::open(dir.path());
        let auth = scope(ACCOUNT, Tw);
        let rows = reopened.list(&auth)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].damage, 75);
        let saved = reopened
            .read(&auth, rows[0].id, Playback::default())?
            .unwrap();
        let hits: Vec<_> = saved
            .facts()
            .filter_map(|f| match f.body {
                Some(Body::Hit(h)) => Some(h.hit_id),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [2]);
    }
    Ok(())
}

#[test]
fn both_hit_revisions_require_authority_at_receipt_across_chunks() -> Result<(), HistoryError> {
    for (early, late) in [(1, 2), (2, 1)] {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let mut m = Meter::default();
        start(&mut m, 1, Tw, false);
        // Force the confirmation and the later revision into different chunks.
        let padding = tagged(
            fact(
                2,
                Body::Entity(v1::Entity {
                    character_id: Some("1".repeat(70_000)),
                    ..Default::default()
                }),
            ),
            2,
        );
        append(
            &mut m,
            vec![
                owner(2, 8, None),
                owner(2, 8, Some(ACCOUNT)),
                tagged(hit(2, 1, early, 25), 2),
                padding.clone(),
            ],
        );
        append(&mut m, login(2, 8, ACCOUNT));
        append(
            &mut m,
            vec![
                padding,
                tagged(hit(2, 1, late, 40), 2),
                tagged(movement(17), 2),
                tagged(hit(24, 2, 1, 60), 2),
                tagged(hit(25, 2, 2, 75), 2),
                tagged(movement(39), 2),
            ],
        );
        db.save(current(&m))?;
        let reopened = History::open(dir.path());
        let rows = reopened.list(&scope(ACCOUNT, Tw))?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].damage, 75);
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), reopened);
        let target = ReadTarget::Saved(rows[0].id);
        assert_eq!(
            reader
                .hit_at(target, 2, rows[0].version, Playback::default())
                .unwrap()
                .revisions
                .len(),
            2
        );
    }
    Ok(())
}
