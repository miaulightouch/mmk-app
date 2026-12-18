mod visit;

use super::*;
use crate::meter::encounters::boss_fixture;

fn source(
    db: &History,
    recording: bool,
    region: v1::Region,
) -> Result<(Meter, Worker), HistoryError> {
    use v1::configure::Source;
    let mut m = Meter::default();
    m.observed = true;
    m.configured(
        1,
        &v1::Configure {
            client: Some(v1::Client {
                region: region.into(),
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
    let worker = db.attach(&mut m)?;
    event(
        &mut m,
        Event::SourceStarted(v1::SourceStarted {
            live_capture: None,
            source_generation: 1,
        }),
    );
    Ok((m, worker))
}

fn tagged(mut f: v1::Fact, visit: u64) -> v1::Fact {
    f.source_zone = Some(visit);
    if let Some(Body::CharacterPosition(p)) = &mut f.body {
        p.zone_generation = Some(visit);
    }
    f
}

fn zone(time: i64, visit: u64, field: bool) -> v1::Fact {
    let mut f = tagged(
        fact(
            time,
            Body::Zone(v1::Zone {
                zone_generation: visit,
                zone_id: Some(4),
                field_channel: field,
            }),
        ),
        visit,
    );
    f.account_id = None;
    f
}

fn retire(time: i64) -> v1::Fact {
    let mut f = actor();
    f.ts_ns = T + time * S;
    f.account_id = None;
    if let Some(Body::Entity(e)) = &mut f.body {
        e.action = v1::EntityAction::Remove.into();
    }
    f
}

fn strike(time: i64, id: u64, damage: i64) -> v1::Fact {
    tagged(
        fact(
            time,
            Body::DamageFloaterObserved(v1::DamageFloaterObserved {
                observation_id: id,
                attacker_instance_id: Some(7),
                target_instance_id: Some(9),
                damage,
                ..Default::default()
            }),
        ),
        1,
    )
}

fn arrival(time: i64, visit: u64, account: &str, field: bool) -> Vec<v1::Fact> {
    let mut first = tagged(actor(), visit);
    first.account_id = None;
    first.ts_ns = T + time * S;
    let mut confirmed = first.clone();
    confirmed.account_id = Some(account.into());
    vec![zone(time, visit, field), first, confirmed]
}

fn opening(field: bool) -> Vec<v1::Fact> {
    let mut batch = arrival(-1, 1, ACCOUNT, field);
    batch.push(strike(2, 8, 25));
    batch
}

fn scope(account: &str, region: v1::Region) -> Scope {
    Scope {
        region,
        account_id: account.into(),
    }
}

#[test]
fn closed_visit_survives_retirement_regardless_of_batch_split() -> Result<(), HistoryError> {
    for boss in [false, true] {
        for change_zone in [false, true] {
            for split in [true, false] {
                let dir = tempdir()?;
                let db = History::open(dir.path());
                let (mut m, worker) = source(&db, false, Tw)?;
                append(&mut m, opening(false));
                worker.flush();
                let auth = current(&m).scope().unwrap();
                assert!(db.list(&auth)?.is_empty());

                let (end, close) = if boss {
                    (3, fact(3, boss_fixture()))
                } else {
                    (17, movement(17))
                };
                let mut batch = vec![tagged(close, 1)];
                if split {
                    append(&mut m, std::mem::take(&mut batch));
                }
                batch.push(if change_zone {
                    zone(end, 2, false)
                } else {
                    retire(end)
                });
                append(&mut m, batch);
                assert!(current(&m).scope().is_none());
                worker.shutdown();

                let reopened = History::open(dir.path());
                let rows = reopened.list(&auth)?;
                assert_eq!(
                    rows.len(),
                    1,
                    "boss={boss} zone={change_zone} split={split}"
                );
                let row = &rows[0];
                assert_eq!(
                    (row.first_ns, row.end_ns, row.damage),
                    (T + 2 * S, T + end * S, 25)
                );
                assert!(!row.complete && !row.eof);
                let archive = reopened.read(&auth, row.id, Playback::default())?.unwrap();
                assert!(archive.facts().all(|f| f.source_zone == Some(1)
                    && f.account_id.as_deref() == Some(ACCOUNT)
                    && !matches!(f.body, Some(Body::Zone(_)))));
                let target = ReadTarget::Saved(row.id);
                let meter = Arc::new(Mutex::new(m));
                let reader = CombatReader::with_history(meter.clone(), reopened);
                assert!(reader.query(query(target)).is_err());
                append(&mut meter.lock().unwrap(), arrival(26, 3, ACCOUNT, false));
                let page = reader.query(query(target)).unwrap();
                assert_eq!(page.stats.unwrap().total.dps, Some(25. / (end - 2) as f64));
                assert_eq!(
                    reader
                        .hit_at(target, 8, page.source.version, Playback::default())
                        .unwrap()
                        .revisions
                        .len(),
                    1
                );
            }
        }
    }
    Ok(())
}

#[test]
fn queued_visits_keep_only_closed_spans_under_the_original_accounts() -> Result<(), HistoryError> {
    let dir = tempdir()?;
    let db = History::open(dir.path());
    let (mut m, worker) = source(&db, false, Jp)?;
    let busy = db.writer.lock().unwrap();
    let mut batch = vec![];
    for (visit, account) in [(1, ACCOUNT), (2, "beta"), (3, ACCOUNT), (4, ACCOUNT)] {
        let start = visit as i64 * 40;
        batch.extend(arrival(start, visit, account, false));
        for mut f in [
            strike(start + 2, visit, 10 * visit as i64),
            movement(start + 17),
        ] {
            f.account_id = Some(account.into());
            batch.push(tagged(f, visit));
        }
    }
    batch.push(tagged(strike(180, 10, 100), 4));
    batch.push(retire(200));
    for f in &mut batch {
        f.region = Jp.into();
    }
    append(&mut m, batch);
    assert!(current(&m).scope().is_none());
    drop(busy);
    worker.shutdown();

    let reopened = History::open(dir.path());
    for (account, visits) in [(ACCOUNT, vec![1, 3, 4]), ("beta", vec![2])] {
        assert!(reopened.list(&scope(account, Tw))?.is_empty());
        let auth = scope(account, Jp);
        let rows = reopened.list(&auth)?;
        assert_eq!(rows.len(), visits.len());
        for visit in visits {
            let row = rows
                .iter()
                .find(|r| r.damage == 10 * visit as u128)
                .unwrap();
            let archive = reopened.read(&auth, row.id, Playback::default())?.unwrap();
            assert!(
                archive
                    .facts()
                    .all(|f| f.account_id.as_deref() == Some(account)
                        && f.source_zone == Some(visit)
                        && f.region() == Jp)
            );
        }
    }
    Ok(())
}

#[test]
fn invalidation_never_supplies_progress_or_rescues_untrusted_facts() -> Result<(), HistoryError> {
    for case in [
        "remove",
        "zone",
        "before",
        "foreign",
        "mixed",
        "missing",
        "conflict",
        "replacement",
        "reused",
        "stale",
        "loss",
        "recording",
        "off",
        "field",
        "field-on",
    ] {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let (mut m, worker) = source(&db, case == "recording", Tw)?;
        if case == "off" || case == "field-on" {
            apply_preferences(&db.settings, case != "off", true);
        }
        let mut batch = opening(case.starts_with("field"));
        match case {
            "before" => batch[3].ts_ns = T - 2 * S,
            "mixed" => batch.push(tagged(strike(3, 9, 80), 2)),
            "loss" => m.lost(m.current().unwrap()),
            _ => (),
        }
        let mut close = tagged(movement(18), 1);
        match case {
            "remove" | "zone" => (),
            "foreign" => batch.push(tagged(close, 2)),
            "stale" => {
                close.source_generation = 2;
                batch.push(close);
            }
            _ => batch.push(close),
        }
        match case {
            "zone" => batch.push(zone(18, 2, false)),
            "reused" => batch.push(zone(18, 1, false)),
            "missing" => batch.push(tagged(
                v1::Fact {
                    account_id: None,
                    ..actor()
                },
                1,
            )),
            "conflict" => batch.push(tagged(
                v1::Fact {
                    account_id: Some("other".into()),
                    ..actor()
                },
                1,
            )),
            "replacement" => {
                let mut other = actor();
                if let Some(Body::Entity(e)) = &mut other.body {
                    e.instance_id = 11;
                }
                batch.push(tagged(other, 1));
            }
            _ => batch.push(retire(18)),
        }
        // A later same-visit fact cannot restore the retired identity.
        batch.push(tagged(movement(30), 1));
        append(&mut m, batch);
        worker.shutdown();
        assert_eq!(
            db.list(&scope(ACCOUNT, Tw))?.len(),
            usize::from(case == "field-on"),
            "{case}"
        );
    }
    Ok(())
}

#[test]
fn retirement_does_not_resurrect_denied_or_deleted_encounters() -> Result<(), HistoryError> {
    for case in ["denied", "deleted", "repeated"] {
        let dir = tempdir()?;
        let mut db = History::open(dir.path());
        let (mut m, worker) = source(&db, false, Tw)?;
        let auth = scope(ACCOUNT, Tw);
        let mut batch = opening(false);
        batch.push(tagged(movement(17), 1));
        let busy = db.writer.lock().unwrap();
        db.settings.set_automatic(case != "denied").unwrap();
        append(&mut m, batch);
        db.settings.set_automatic(true).unwrap();
        drop(busy);
        if case == "deleted" {
            worker.flush();
            let id = db.list(&auth)?[0].id;
            assert!(db.delete(&auth, id)?);
        }
        append(
            &mut m,
            vec![tagged(fact(19, boss_fixture()), 1), tagged(retire(19), 1)],
        );
        worker.shutdown();
        assert_eq!(
            db.list(&auth)?.len(),
            usize::from(case == "repeated"),
            "{case}"
        );
    }
    Ok(())
}

#[test]
fn only_revisions_received_before_retirement_reach_the_reopened_file() -> Result<(), HistoryError> {
    for before in [true, false] {
        let dir = tempdir()?;
        let db = History::open(dir.path());
        let (mut m, worker) = source(&db, false, Tw)?;
        let mut batch = arrival(-1, 1, ACCOUNT, false);
        batch.push(tagged(
            fact(
                0,
                Body::SkillEnhancement(v1::SkillEnhancement {
                    character_instance_id: 7,
                    skill_id: 12,
                    level: 3,
                }),
            ),
            1,
        ));
        batch.extend([strike(2, 8, 25), tagged(movement(17), 1)]);
        append(&mut m, batch);
        worker.flush();
        let auth = current(&m).scope().unwrap();
        let id = db.list(&auth)?[0].id;
        let hint = fact(
            18,
            Body::HitPresentationObserved(v1::HitPresentationObserved {
                observation_id: 9,
                skill_id: Some(12),
                ..Default::default()
            }),
        );
        let revision = fact(
            18,
            Body::SkillCandidate(v1::SkillCandidate {
                floater_id: 8,
                presentation_id: 9,
                rule: v1::SkillCandidateRule::AdjacentPresentationV1.into(),
            }),
        );
        let mut batch = vec![tagged(hint, 1), tagged(revision, 1)];
        batch.insert(if before { 2 } else { 0 }, tagged(retire(18), 1));
        append(&mut m, batch);
        worker.shutdown();

        let reopened = History::open(dir.path());
        let rows = reopened.list(&auth)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, id);
        append(&mut m, arrival(19, 2, ACCOUNT, false));
        let reader = CombatReader::with_history(Arc::new(Mutex::new(m)), reopened);
        let target = ReadTarget::Saved(id);
        let page = reader.query(query(target)).unwrap();
        let detail = reader
            .hit_at(target, 8, page.source.version, Playback::default())
            .unwrap();
        assert_eq!(detail.revisions.len(), 1 + usize::from(before));
        let stats = page.stats.unwrap();
        assert_eq!(stats.total.damage, Some(25));
        assert_eq!(stats.players[0].metrics.damage, Some(25));
        if before {
            assert_eq!(stats.skills[0].enhancement_level, Some(3));
        }
    }
    Ok(())
}
