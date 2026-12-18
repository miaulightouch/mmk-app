use super::*;
use crate::desktop::{notification::Outcome, reminders::dispatch};
use crate::meter::field_recording::Desktop;
use crate::meter::{Meter, query::CombatReader};
use std::sync::{Arc, Mutex};
use v1::{
    Region::{Jp, Tw},
    event::Body as Event,
};
const MON: i64 = 1797804000000;
const DAY: i64 = 86400000;

fn event(m: &mut Meter, body: Event) {
    m.observe(1, &v1::Event { body: Some(body) })
}
fn local(region: v1::Region, body: Body) -> v1::Fact {
    v1::Fact {
        source_generation: 2,
        region: region as i32,
        body: Some(body),
        ..Default::default()
    }
}
fn player(id: u64) -> Body {
    Body::Entity(v1::Entity {
        instance_id: id,
        character_id: Some("hero".into()),
        kind: v1::EntityKind::Player as i32,
        action: v1::EntityAction::Upsert as i32,
        is_local: Some(true),
        ..Default::default()
    })
}
fn full(ms: i64, details: bool, work: bool) -> Body {
    Body::Inventory(v1::InventorySnapshot {
        instance_id: 1,
        live_capture: true,
        character_id: "hero".into(),
        source_ms: ms,
        details: details.then(Default::default),
        progress: Some(v1::PersonalProgress {
            work: if work {
                vec![Entry {
                    key: 2,
                    count: Some(1),
                    finish_ms: Some(MON),
                    ..Default::default()
                }]
            } else {
                vec![]
            },
            ..Default::default()
        }),
        ..Default::default()
    })
}
fn send(m: &mut Meter, region: v1::Region, rows: Vec<Body>) {
    event(
        m,
        Event::Facts(v1::FactBatch {
            facts: rows.into_iter().map(|r| local(region, r)).collect(),
        }),
    )
}
fn page(region: v1::Region) -> v1::ContentReply {
    let items = [("1", "Daily"), ("4294967295", "Weekly")].map(|(key, cycle)| v1::ContentEntry {
        body: Some(v1::content_entry::Body::ShopProduct(v1::ShopProduct {
            key: key.into(),
            payment_item: 2,
            base_price: 1,
            restock_cycle: cycle.into(),
            restock_utc_offset_minutes: Some(if region == Tw { 480 } else { 540 }),
            ..Default::default()
        })),
    });
    v1::ContentReply {
        region: region as i32,
        source_generation: 2,
        revision: 7,
        stale_cursor: None,
        status: v1::ContentStatus::Ok as i32,
        body: Some(v1::content_reply::Body::Page(v1::ContentPage {
            items: items.into(),
            next_cursor: String::new(),
        })),
    }
}
fn setup(region: v1::Region, live: Option<bool>, ms: i64) -> Meter {
    let mut m = Meter::default();
    for _ in 0..3 {
        m.work.restock_page();
    }
    assert!(m.work.restock_bind(3, 1));
    m.configured(
        1,
        &v1::Configure {
            source: Some(v1::configure::Source::Live(Default::default())),
            client: Some(v1::Client {
                region: region as i32,
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    event(
        &mut m,
        Event::SourceStarted(v1::SourceStarted {
            source_generation: 2,
            live_capture: live,
        }),
    );
    send(&mut m, region, vec![player(1), full(ms, true, false)]);
    m.work.restock_revision(1, &page(region));
    m
}
fn intent(visit: u64, sequence: u64, products: &[&str]) -> Intent {
    Intent {
        page: 3,
        subscription: 1,
        process: "1".into(),
        source: "2".into(),
        visit: visit.to_string(),
        revision: "7".into(),
        sequence,
        policy: 0,
        preceding: vec![],
        products: products.iter().map(|k| k.to_string()).collect(),
    }
}
#[test]
fn expired_pending_catalog_does_not_reopen_on_clock_rollback() {
    let mut m = ready();
    let w = &mut m.work;
    let v = enable(w, &["1"]);
    let req = w.restock_query(MON - 1).unwrap();
    assert!(w.restock_apply(intent(v, 2, &[])));
    w.restock_complete(req, Some(&page(Tw)), MON);
    assert!(w.restock_apply(intent(v, 3, &["1"])));
    pump(w, &page(Tw), MON - 1);
    assert_eq!(notices(w, MON - 1), "[]");
    pump(w, &page(Tw), MON + DAY - 1);
    assert_eq!(notices(w, MON + DAY - 1), r#"["restock"]"#);
}

#[test]
fn a_hidden_or_reload_connection_cannot_reuse_the_previous_scope() {
    let mut m = ready();
    let w = &mut m.work;
    let visit = enable(w, &["1"]);
    let old = w.restock_query(MON - 1).unwrap();
    assert!(w.restock_apply(intent(visit, 3, &[])));
    assert!(!w.restock_apply(intent(visit, 2, &["1"])));
    w.restock_complete(old, Some(&page(Tw)), MON - 1);
    assert_eq!(notices(w, MON - 1), "[]");
    assert!(w.restock_bind(3, 2));
    assert!(!w.restock_bind(3, 1));
    assert!(!w.restock_apply(intent(visit, 4, &["1"])));
    assert!(!w.restock_apply(Intent {
        subscription: 2,
        ..intent(visit, 5, &["1"])
    }));
    w.restock_page();
    assert!(!w.restock_bind(3, 100));
}

#[test]
fn accepts_early_same_zone_baseline_and_suppresses_auth_after_foreign_or_lost_detail() {
    let mut m = ready();
    let mut entity = local(Tw, player(1));
    entity.personal_zone = Some(9);
    entity.ts_ns = MON * 1000000;
    let mut snapshot = local(Tw, full(MON - 50000, true, false));
    snapshot.personal_zone = Some(9);
    snapshot.ts_ns = (MON - 50000) * 1000000;
    let zone = local(
        Tw,
        Body::Zone(v1::Zone {
            zone_generation: 9,
            ..Default::default()
        }),
    );
    event(
        &mut m,
        Event::Facts(v1::FactBatch {
            facts: vec![zone, entity, snapshot.clone()],
        }),
    );
    let (v, i) = m.work.witness().unwrap();
    assert_eq!(i, 2);
    assert!(m.work.restock_apply(intent(v, 1, &["1"])));
    snapshot.personal_zone = Some(8);
    event(
        &mut m,
        Event::Facts(v1::FactBatch {
            facts: vec![snapshot],
        }),
    );
    assert!(m.work.witness().is_none());
    m.work.restock_lost();
    assert!(!m.work.restock_apply(intent(v, 2, &["1"])));
}

#[test]
fn observed_catalog_retirement_or_stream_gap_cuts_an_inflight_ticket() {
    for fault in 0..4 {
        let mut m = ready();
        enable(&mut m.work, &["1"]);
        pump(&mut m.work, &page(Tw), MON - 1);
        let t = m.work.take_due(MON - 1).unwrap();
        match fault {
            0 => m.work.restock_revision(
                1,
                &v1::ContentReply {
                    status: v1::ContentStatus::Stale as i32,
                    ..page(Tw)
                },
            ),
            1 | 2 => m.pong(
                1,
                &v1::Status {
                    state: v1::CaptureState::Running as i32,
                    gaps: u64::from(fault == 1),
                    resyncs: u64::from(fault == 2),
                    ..Default::default()
                },
            ),
            _ => m.pong(
                1,
                &v1::Status {
                    state: v1::CaptureState::Running as i32,
                    pcap_dropped: 1,
                    ..Default::default()
                },
            ),
        }
        assert!(!m.work.valid(&t, MON - 1), "fault {fault}");
    }
}

#[test]
fn account_confirmation_and_reactivation_cannot_reissue_a_claim() {
    let mut m = ready();
    enable(&mut m.work, &["1"]);
    pump(&mut m.work, &page(Tw), MON - 1);
    let t = m.work.take_due(MON - 1).unwrap();
    let mut account = local(Tw, player(1));
    account.source_zone = Some(3);
    account.account_id = Some("confirmed".to_owned());
    event(
        &mut m,
        Event::Facts(v1::FactBatch {
            facts: vec![account.clone()],
        }),
    );
    assert!(m.work.valid(&t, MON - 1));
    assert!(m.work.take_due(MON - 1).is_none());
    account.account_id = Some("changed".to_owned());
    event(
        &mut m,
        Event::Facts(v1::FactBatch {
            facts: vec![account],
        }),
    );
    assert!(!m.work.valid(&t, MON - 1));
    assert!(!m.work.restock_check(3, 1, 1));
}

#[test]
fn bounded_retries_and_expired_lease_never_reuse_a_saved_answer() {
    let mut m = ready();
    let w = &mut m.work;
    enable(w, &["1"]);
    let busy = v1::ContentReply {
        status: v1::ContentStatus::Busy as i32,
        ..page(Tw)
    };
    for _ in 0..3 {
        let req = w.restock_query(MON - 1).unwrap();
        w.restock_complete(req, Some(&busy), MON - 1);
        assert!(w.restock_query(MON - 1).is_none());
        w.restock.window.as_mut().unwrap().retry_after = None;
    }
    assert!(w.restock_query(MON - 1).is_none());
    let req = w.restock_query(MON + DAY - 1).unwrap();
    assert!(!w.restock_check(9, 1, 1));
    w.restock.renewed = Some(Instant::now() - LEASE);
    w.restock_complete(req, Some(&page(Tw)), MON + DAY - 1);
    assert!(w.take_due(MON + DAY - 1).is_none());
    assert!(!w.restock_check(3, 1, 1));
}

#[test]
fn quiet_disabled_and_unavailable_channels_consume_restock_without_retry() {
    for case in 0..3 {
        let mut m = ready();
        enable(&mut m.work, &["1"]);
        pump(&mut m.work, &page(Tw), MON - 1);
        let reader = CombatReader::new(Arc::new(Mutex::new(m)));
        let prefs = Desktop {
            in_app: true,
            windows: true,
            mobile: true,
            on_overlay: true,
            ..Default::default()
        };
        let first = match case {
            0 => Desktop::default(),
            1 => Desktop {
                quiet: true,
                start: 1320,
                end: 420,
                ..prefs
            },
            _ => prefs,
        };
        let mut attempts = 0;
        dispatch(
            &reader,
            first,
            0,
            || MON - 1,
            |_| {
                attempts += 1;
                Outcome::Unavailable
            },
        );
        assert_eq!(attempts, if case == 2 { 4 } else { 0 });
        dispatch(
            &reader,
            prefs,
            0,
            || MON - 1,
            |_| panic!("retried suppressed reminder"),
        );
    }
}

#[test]
fn add_a_daily_product_after_weekly_only_was_checked_on_tuesday() {
    let now = MON + DAY - 30000;
    let mut m = ready();
    let w = &mut m.work;
    let visit = enable(w, &["4294967295"]);
    pump(w, &page(Tw), now);
    assert!(w.take_due(now).is_none());
    assert!(w.restock_apply(intent(visit, 2, &["4294967295", "1"])));
    assert_eq!(notices(w, now + 1000), r#"["restock"]"#);
    assert_eq!(notices(w, now + 1001), "[]");
}
#[test]
fn jumping_over_an_unseen_clear_retires_only_the_old_shop_ticket() {
    let mut m = ready();
    let v = enable(&mut m.work, &["1"]);
    send(&mut m, Tw, vec![full(MON - 100, true, true)]);
    let w = &mut m.work;
    pump(w, &page(Tw), MON - 100);
    let t = w.take_due(MON - 100).unwrap();
    assert_eq!(w.notices(&t, MON - 100).len(), 2);
    assert!(w.restock_apply(intent(v, 3, &["1"])));
    assert!(!w.restock_apply(intent(v, 2, &[])));
    assert_eq!(w.notices(&t, MON - 100), BTreeSet::from([Notice::Work]));
    assert!(w.take_due(MON - 100).is_none());
}
#[test]
fn full_reordered_inside_a_millisecond_cannot_be_the_witness() {
    let mut m = ready();
    let mut fresh = local(Tw, full(MON - 100, true, false));
    fresh.ts_ns = (MON - 100) * 1000000 + 2;
    let mut stale = fresh.clone();
    stale.ts_ns -= 1;
    event(
        &mut m,
        Event::Facts(v1::FactBatch {
            facts: vec![fresh, stale],
        }),
    );
    assert_eq!(m.work.witness().unwrap().1, 0);
}
#[test]
fn full_without_details_still_advances_the_personal_inventory_cursor() {
    let mut m = ready();
    let mut invalid = local(Tw, full(MON - 100, false, false));
    invalid.ts_ns = (MON - 100) * 1000000 + 2;
    let mut stale = local(Tw, full(MON - 100, true, false));
    stale.ts_ns = invalid.ts_ns - 1;
    event(
        &mut m,
        Event::Facts(v1::FactBatch {
            facts: vec![invalid, stale],
        }),
    );
    assert!(m.work.witness().is_none());
}

#[test]
fn stale_cursor_on_current_catalog_preserves_consent_and_true_retirement_does_not() {
    let mut m = ready();
    let w = &mut m.work;
    let v = enable(w, &["1"]);
    pump(w, &page(Tw), MON - 1);
    let ticket = w.take_due(MON - 1).unwrap();
    let mut stale = v1::ContentReply {
        status: v1::ContentStatus::Stale as i32,
        stale_cursor: Some(true),
        body: None,
        ..page(Tw)
    };
    // The original request (including its cursor) may already have timed out.
    let meter = Mutex::new(m);
    let late = |reply: v1::ContentReply| {
        use prost::Message;
        let bytes = v1::Response {
            id: 91,
            body: Some(v1::response::Body::Content(reply)),
        }
        .encode_to_vec();
        let body = v1::Response::decode(bytes.as_slice())
            .unwrap()
            .body
            .unwrap();
        crate::sidecar::session::observe_content(&meter, 1, &body);
    };
    late(stale.clone());
    assert!(meter.lock().unwrap().work.valid(&ticket, MON - 1));
    stale.stale_cursor = None;
    late(stale);
    late(page(Tw));
    let w = &mut meter.lock().unwrap().work;
    assert!(!w.valid(&ticket, MON - 1));
    assert!(!w.restock_apply(intent(v, 2, &["1"])));
}

#[test]
fn restock_deadline_requires_a_current_visible_in_app_delivery() {
    use crate::desktop::reminders::restock_until;
    let mut m = ready();
    let visit = enable(&mut m.work, &["1"]);
    pump(&mut m.work, &page(Tw), MON - 100);
    let reader = CombatReader::new(Arc::new(Mutex::new(m)));
    let prefs = Desktop {
        in_app: true,
        ..Default::default()
    };
    let active = [dispatch(&reader, prefs, 0, || MON - 100, |_| Outcome::Submitted).unwrap()];
    reader.work(|w| {
        assert_eq!(restock_until(w, &active, prefs, 0, MON - 100), Some(MON));
        assert_eq!(
            restock_until(w, &active, Desktop::default(), 0, MON - 100),
            None
        );
        assert_eq!(
            restock_until(
                w,
                &active,
                Desktop {
                    quiet: true,
                    ..prefs
                },
                0,
                MON - 100
            ),
            None
        );
        assert_eq!(restock_until(w, &active, prefs, 0, MON), None);
        assert!(w.restock_apply(intent(visit, 2, &[])));
        assert_eq!(restock_until(w, &active, prefs, 0, MON - 100), None);
        Some(())
    });
}

#[test]
fn restock_quit_rejects_probe_while_write_is_still_pending() {
    let mut m = ready();
    enable(&mut m.work, &["1"]);
    send(&mut m, Tw, vec![full(MON - 200, true, true)]);
    let pending = m.work.restock_query(MON - 100).unwrap();
    let reader = Arc::new(CombatReader::new(Arc::new(Mutex::new(m))));
    let life = crate::desktop::Lifecycle::new(reader.clone());
    let _write = life.begin().unwrap();
    life.quit();
    reader.work(|w| {
        w.restock_complete(pending, Some(&page(Tw)), MON - 90);
        assert_eq!(notices(w, MON - 80), r#"["work"]"#);
        Some(())
    });
}

#[test]
fn restock_remote_change_retires_current_and_inflight_opt_in_without_muting_work() {
    use crate::meter::field_recording::{FieldRecording, SettingsValues};
    let off = Desktop::default();
    let windows = Desktop {
        windows: true,
        ..off
    };
    let overlay = Desktop {
        on_overlay: true,
        ..off
    };
    let quiet = Desktop {
        quiet: true,
        ..windows
    };
    for (before, target) in [
        (off, windows),
        (
            overlay,
            Desktop {
                overlay: true,
                ..overlay
            },
        ),
        (
            windows,
            Desktop {
                mobile: true,
                ..windows
            },
        ),
        (quiet, Desktop { end: 320, ..quiet }),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let settings = FieldRecording::load(Some(dir.path().to_owned()));
        let mut m = ready();
        let v = enable(&mut m.work, &["1"]);
        send(&mut m, Tw, vec![full(MON - 200, true, true)]);
        let pending = m.work.restock_query(MON - 100).unwrap();
        let reader = CombatReader::new(Arc::new(Mutex::new(m)));
        let values = SettingsValues {
            desktop: target,
            locale: None,
            field: false,
            automatic: true,
        };
        let baseline = || serde_json::to_value(settings.read_settings()).unwrap();
        settings
            .apply_settings(
                SettingsValues {
                    desktop: before,
                    ..values
                },
                baseline(),
            )
            .unwrap();
        assert_eq!(reader.work(|w| Some(w.policy())), Some(0));
        settings.apply_remote(values, baseline(), &reader).unwrap();
        settings
            .apply_settings(
                SettingsValues {
                    desktop: Desktop {
                        tray: true,
                        ..target
                    },
                    ..values
                },
                baseline(),
            )
            .unwrap();
        assert_eq!(reader.work(|w| Some(w.policy())), Some(1));
        reader.work(|w| {
            w.restock_complete(pending, Some(&page(Tw)), MON - 90);
            assert_eq!(notices(w, MON - 80), r#"["work"]"#);
            assert!(!w.restock_apply(intent(v, 2, &["1"])));
            assert!(w.restock_apply(Intent {
                policy: w.policy(),
                ..intent(v, 3, &["1"])
            }));
            pump(w, &page(Tw), MON - 70);
            assert_eq!(notices(w, MON - 70), r#"["restock"]"#);
            Some(())
        });
    }
}

#[test]
fn continuous_eligible_selection_preserves_ticket_despite_reordering() {
    let mut m = ready();
    let w = &mut m.work;
    let v = enable(w, &["1"]);
    pump(w, &page(Tw), MON - 100);
    let t = w.take_due(MON - 100).unwrap();
    assert!(w.restock_apply(Intent {
        preceding: vec![vec!["1".to_owned(), "4294967295".to_owned()]],
        ..intent(v, 3, &["4294967295"])
    }));
    assert!(w.valid(&t, MON - 100));
    assert!(w.restock_apply(Intent {
        preceding: vec![vec![]],
        ..intent(v, 5, &["4294967295"])
    }));
    assert!(!w.valid(&t, MON - 100));
    assert!(w.take_due(MON - 100).is_none());
}

fn ready() -> Meter {
    setup(Tw, Some(true), MON - 70000)
}
fn enable(w: &mut Work, products: &[&str]) -> u64 {
    let (v, i) = w.witness().expect("tag the accepted live full snapshot");
    assert_eq!(i, 1);
    assert!(w.restock_apply(intent(v, 1, products)));
    v
}
fn pump(w: &mut Work, reply: &v1::ContentReply, now: i64) {
    if let Some(req) = w.restock_query(now) {
        assert!(w.restock_query(now).is_none());
        w.restock_complete(req, Some(reply), now);
    }
}
fn notices(w: &mut Work, now: i64) -> String {
    let Some(t) = w.take_due(now) else {
        return "[]".into();
    };
    serde_json::to_string(&w.notices(&t, now)).unwrap()
}

#[test]
fn only_a_witnessed_current_live_visit_can_opt_in() {
    for flag in [Some(false), None] {
        let mut m = setup(Tw, flag, MON - 70000);
        assert!(m.work.witness().is_none());
        assert!(!m.work.restock_apply(intent(1, 1, &["1"])));
    }
    let mut m = ready();
    let old = enable(&mut m.work, &["1"]);
    let req = m.work.restock_query(MON - 1).unwrap();
    send(
        &mut m,
        Tw,
        vec![player(2), player(1), full(MON - 50000, true, false)],
    );
    let next = m.work.witness().unwrap().0;
    assert_ne!(next, old);
    assert!(!m.work.restock_apply(intent(old, 3, &["1"])));
    m.work.restock_complete(req, Some(&page(Tw)), MON - 1);
    assert_eq!(notices(&mut m.work, MON - 1), "[]");
    assert!(m.work.restock_apply(intent(next, 4, &["1"])));
    send(
        &mut m,
        Tw,
        vec![
            full(MON - 40000, false, false),
            full(MON - 40000, true, false),
        ],
    );
    assert_ne!(m.work.witness().unwrap().0, next);
    assert!(m.work.restock_query(MON - 1).is_none());
}

#[test]
fn only_the_last_minute_in_the_verified_region_and_weekday() {
    for (region, end) in [(Tw, MON), (Jp, 1797800400000)] {
        for (day, keys, due) in [
            (0, &["1", "4294967295"][..], true),
            (1, &["4294967295"][..], false),
            (1, &["1"][..], true),
            (7, &["4294967295"][..], true),
        ] {
            for lead in [60001, 60000, 1, 0, -1] {
                let finish = end + day * DAY;
                let now = finish - lead;
                let mut m = setup(region, Some(true), finish - 70000);
                enable(&mut m.work, keys);
                pump(&mut m.work, &page(region), now);
                assert_eq!(m.work.seconds(now), None);
                assert_eq!(
                    notices(&mut m.work, now),
                    if due && [1, 60000].contains(&lead) {
                        r#"["restock"]"#
                    } else {
                        "[]"
                    }
                );
                assert_eq!(notices(&mut m.work, now), "[]");
                assert!(m.work.restock_query(now).is_none());
            }
        }
    }
}

#[test]
fn stale_or_invalid_catalogs_cannot_supply_the_deadline() {
    for fault in 0..14 {
        let mut m = ready();
        enable(&mut m.work, &["1"]);
        let mut reply = page(Tw);
        let Some(v1::content_reply::Body::Page(p)) = &mut reply.body else {
            unreachable!()
        };
        let Some(v1::content_entry::Body::ShopProduct(row)) = &mut p.items[0].body else {
            unreachable!()
        };
        match fault {
            0 => reply.region = Jp as i32,
            1 => reply.source_generation = 3,
            2 => reply.revision = 6,
            3 => reply.status = v1::ContentStatus::Missing as i32,
            4 => p.items.push(p.items[0].clone()),
            5 => p.next_cursor = "2".into(),
            6 => row.payment_item = 0,
            7 => row.base_price = 0,
            8 => row.restock_utc_offset_minutes = Some(540),
            9 => row.restock_cycle = "None".into(),
            10 => row.key = "01".into(),
            12 => reply.stale_cursor = Some(true),
            11 => {
                p.items.remove(0);
            }
            _ => m.work.restock_revision(
                1,
                &v1::ContentReply {
                    revision: 8,
                    ..page(Tw)
                },
            ),
        }
        pump(&mut m.work, &reply, MON - 1);
        assert_eq!(notices(&mut m.work, MON - 1), "[]", "fault {fault}");
    }
}

#[test]
fn a_revoked_category_stays_out_of_the_remaining_routes_and_phone_checks() {
    let mut m = ready();
    let v = enable(&mut m.work, &["1", "4294967295"]);
    pump(&mut m.work, &page(Tw), MON - 1);
    send(&mut m, Tw, vec![full(MON - 1, true, true)]);
    let reader = CombatReader::new(Arc::new(Mutex::new(m)));
    let mut routes = Vec::new();
    dispatch(
        &reader,
        Desktop {
            in_app: true,
            windows: true,
            mobile: true,
            on_overlay: true,
            ..Default::default()
        },
        0,
        || MON - 1,
        |(_, ticket, kinds)| {
            routes.push(serde_json::to_string(kinds).unwrap());
            if routes.len() == 1 {
                reader.work(|w| {
                    assert!(w.restock_apply(intent(v, 2, &["4294967295"])));
                    assert_eq!(w.notices(ticket, MON - 1).len(), 2);
                    assert!(w.restock_apply(intent(v, 3, &[])));
                    assert!(w.restock_apply(intent(v, 4, &["1"])));
                    pump(w, &page(Tw), MON - 1);
                    assert!(w.valid(ticket, MON - 1));
                    assert_eq!(w.notices(ticket, MON - 1).len(), 1);
                    assert!(w.take_due(MON - 1).is_none());
                    Some(())
                });
            }
            Outcome::Failed
        },
    );
    assert_eq!(
        routes,
        [
            r#"["work","restock"]"#,
            r#"["work"]"#,
            r#"["work"]"#,
            r#"["work"]"#
        ]
    );
}

fn visit(zone: u64, body: Body) -> v1::Fact {
    let mut f = local(Tw, body);
    f.personal_zone = Some(zone);
    f.ts_ns = (MON - 30_000) * 1_000_000;
    f
}

fn enter(zone_generation: u64) -> v1::Fact {
    local(
        Tw,
        Body::Zone(v1::Zone {
            zone_generation,
            zone_id: Some(3),
            ..Default::default()
        }),
    )
}

fn batch(m: &mut Meter, facts: Vec<v1::Fact>) {
    event(m, Event::Facts(v1::FactBatch { facts }));
}

fn timers(id: u64) -> Body {
    // A queued full that predates entry and appearance, released after both.
    let Body::Inventory(mut i) = full(MON - 40_000, true, true) else {
        unreachable!()
    };
    i.instance_id = id;
    let p = i.progress.as_mut().unwrap();
    p.daily_reset = Some(MON);
    p.account_reset = Some(MON);
    let unclaimed = Entry {
        key: 1,
        claimed: Some(false),
        ..Default::default()
    };
    p.daily.push(unclaimed.clone());
    p.weekly.push(unclaimed.clone());
    p.quests_ready = true;
    p.quests.push(Entry {
        quest_instance: Some(4),
        time_raw: Some(MON),
        ..unclaimed
    });
    Body::Inventory(i)
}

fn baseline(zone: u64, instance: u64) -> v1::Fact {
    let mut f = visit(zone, timers(instance));
    f.ts_ns = (MON - 40_000) * 1_000_000;
    f
}

fn mixed() -> Meter {
    let mut m = ready();
    batch(&mut m, vec![enter(1), visit(1, player(1)), baseline(1, 1)]);
    let (v, i) = m.work.witness().unwrap();
    assert_eq!(i, 2);
    assert!(m.work.restock_apply(intent(v, 1, &["1"])));
    pump(&mut m.work, &page(Tw), MON - 1);
    m
}

const ALL: [Notice; 5] = [
    Notice::Work,
    Notice::Daily,
    Notice::Weekly,
    Notice::Quest,
    Notice::Restock,
];

#[test]
fn scope_old_connection_cannot_seed_timers_while_the_next_player_is_unknown() {
    let mut m = ready();
    batch(
        &mut m,
        vec![enter(1), visit(1, player(1)), enter(2), baseline(1, 1)],
    );
    assert!(m.work.take_due(MON - 1).is_none());
    batch(&mut m, vec![visit(1, player(1)), baseline(1, 1)]);
    assert_eq!(m.work.seconds(MON - 1), None);
    assert!(m.work.take_due(MON - 1).is_none());
    assert!(m.work.witness().is_none());

    // Unproven legacy input cannot reclaim the previous visit.
    send(&mut m, Tw, vec![player(1), timers(1)]);
    assert!(m.work.take_due(MON - 1).is_none());
    batch(&mut m, vec![visit(2, player(2)), baseline(1, 2)]);
    assert!(m.work.take_due(MON - 1).is_none());
    batch(&mut m, vec![baseline(2, 2)]);
    assert_eq!(
        notices(&mut m.work, MON - 1),
        r#"["work","daily","weekly","quest"]"#
    );
}

#[test]
fn scope_new_zone_cuts_held_tickets_without_reissuing_the_same_jobs() {
    let mut m = mixed();
    let t = m.work.take_due(MON - 1).unwrap();
    assert_eq!(m.work.notices(&t, MON - 1), ALL.into());
    batch(&mut m, vec![enter(2)]);
    assert!(!m.work.valid(&t, MON - 1));
    assert_eq!(m.work.seconds(MON - 1), None);
    batch(
        &mut m,
        vec![
            visit(1, full(MON - 1, true, false)),
            visit(2, player(2)),
            baseline(2, 2),
        ],
    );
    assert_eq!(m.work.seconds(MON - 1), Some(1));
    let (v, i) = m.work.witness().unwrap();
    assert_eq!(i, 2);
    assert!(m.work.restock_apply(intent(v, 2, &["1"])));
    pump(&mut m.work, &page(Tw), MON - 1);
    assert!(!m.work.valid(&t, MON - 1));
    assert!(m.work.take_due(MON - 1).is_none());
}

#[test]
fn scope_late_player_full_and_retirement_cannot_cancel_new_visit() {
    let mut m = ready();
    batch(
        &mut m,
        vec![
            enter(1),
            visit(1, player(1)),
            enter(2),
            visit(2, player(2)),
            baseline(2, 2),
        ],
    );
    let (v, i) = m.work.witness().unwrap();
    assert_eq!(i, 4);
    assert!(m.work.restock_apply(intent(v, 1, &["1"])));
    pump(&mut m.work, &page(Tw), MON - 1);
    let t = m.work.take_due(MON - 1).unwrap();
    // Older clients send untagged deltas on both connections. The core
    // assigns a different instance to every appearance within a source.
    let Body::Inventory(mut old_delta) = full(MON - 1, false, false) else {
        unreachable!()
    };
    old_delta.facility_update = Some(1);
    let mut conflict = visit(2, player(1));
    conflict.source_zone = Some(1);
    let gone = |id| {
        local(
            Tw,
            Body::Entity(v1::Entity {
                instance_id: id,
                action: v1::EntityAction::Remove as i32,
                ..Default::default()
            }),
        )
    };
    batch(
        &mut m,
        vec![
            enter(1),
            enter(2),
            visit(1, player(1)),
            visit(1, full(MON - 1, true, false)),
            conflict,
            local(Tw, Body::Inventory(old_delta)),
            gone(1),
        ],
    );
    assert_eq!(m.work.notices(&t, MON - 1), ALL.into());
    let mut account = visit(2, player(2));
    account.source_zone = Some(2);
    account.account_id = Some("verified".into());
    batch(&mut m, vec![account]);
    assert_eq!(m.work.notices(&t, MON - 1), ALL.into());
    assert!(m.work.take_due(MON - 1).is_none());
    batch(&mut m, vec![gone(2)]);
    assert!(!m.work.valid(&t, MON - 1));
}

#[test]
fn scope_unstamped_current_deltas_survive_zone_filtering() {
    let mut m = mixed();
    let now = MON - 1;
    let t = m.work.take_due(now).unwrap();
    let update = |facility_update, mission_update, quest_update| {
        Body::Inventory(v1::InventorySnapshot {
            instance_id: 1,
            live_capture: true,
            character_id: "hero".into(),
            source_ms: now,
            progress: Some(v1::PersonalProgress {
                daily: vec![Entry {
                    key: 1,
                    claimed: Some(true),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            facility_update,
            mission_update,
            quest_update,
            ..Default::default()
        })
    };
    send(
        &mut m,
        Tw,
        vec![
            update(Some(1), false, None),
            update(None, true, None),
            update(
                None,
                false,
                Some(v1::QuestUpdate {
                    change: Some(v1::quest_update::Change::Remove(4)),
                }),
            ),
        ],
    );
    assert_eq!(
        m.work.notices(&t, now),
        [Notice::Weekly, Notice::Restock].into()
    );
    assert_eq!(m.work.seconds(now), None);
}

#[test]
fn scope_reader_close_blocks_claims_before_supervisor_cleanup() {
    use crate::sidecar::session::{SessionFailure, tests::finish_reader};
    for (bytes, failure) in [
        (&[][..], SessionFailure::Eof),
        (&[1, 0][..], SessionFailure::Truncated),
        (&[1, 0, 0, 0, 0xff][..], SessionFailure::Decode),
    ] {
        let meter = Arc::new(Mutex::new(mixed()));
        let v = meter.lock().unwrap().work.witness().unwrap().0;
        assert_eq!(finish_reader(&meter, 1, bytes), failure);
        let mut m = meter.lock().unwrap();
        assert!(m.work.take_due(MON - 1).is_none());
        assert_eq!(m.work.seconds(MON - 1), None);
        assert!(!m.work.restock_apply(intent(v, 2, &["1"])));
        batch(&mut m, vec![visit(1, player(1)), baseline(1, 1)]);
        assert!(m.work.witness().is_none());
        assert!(m.work.take_due(MON - 1).is_none());
        m.process_ended(1);
        assert!(m.work.take_due(MON - 1).is_none());
    }
}

#[test]
fn scope_interruption_revalidates_each_route_and_phone() {
    use crate::sidecar::session::tests::finish_reader;
    for boundary in ["eof", "truncated", "ended", "zone", "repeat"] {
        for at in 1..=4 {
            let meter = Arc::new(Mutex::new(mixed()));
            let reader = CombatReader::new(meter.clone());
            let now = MON - 1;
            let mut submitted = 0;
            let survives = boundary == "repeat";
            dispatch(
                &reader,
                Desktop {
                    in_app: true,
                    windows: true,
                    mobile: true,
                    on_overlay: true,
                    ..Default::default()
                },
                0,
                || now,
                |(_, ticket, notices)| {
                    submitted += 1;
                    assert_eq!(*notices, ALL.into());
                    if submitted == at {
                        // Check the same ticket as each device does before committing.
                        assert!(reader.work(|w| Some(w.valid(ticket, now))).unwrap());
                        match boundary {
                            "zone" => batch(&mut meter.lock().unwrap(), vec![enter(2)]),
                            "ended" => event(
                                &mut meter.lock().unwrap(),
                                Event::CaptureEnded(v1::CaptureEnded {
                                    source_generation: 2,
                                    recording_eof_ns: None,
                                }),
                            ),
                            "repeat" => batch(&mut meter.lock().unwrap(), vec![enter(1)]),
                            "truncated" => {
                                finish_reader(&meter, 1, &[1]);
                            }
                            _ => {
                                finish_reader(&meter, 1, &[]);
                            }
                        }
                        assert_eq!(
                            reader.work(|w| Some(w.valid(ticket, now))),
                            Some(survives),
                            "{boundary}"
                        );
                        assert_eq!(reader.work(|w| w.seconds(now)), survives.then_some(1));
                    }
                    Outcome::Submitted
                },
            );
            assert_eq!(submitted, if survives { 4 } else { at });
            assert!(reader.work(|w| w.take_due(now)).is_none());
        }
    }
}

#[test]
fn scope_only_complete_progress_can_authorize_deltas() {
    for had_progress in [false, true] {
        let mut m = ready();
        batch(&mut m, vec![enter(1), visit(1, player(1))]);
        let ticket = had_progress.then(|| {
            batch(&mut m, vec![baseline(1, 1)]);
            m.work.take_due(MON - 1).unwrap()
        });
        let Body::Inventory(mut i) = timers(1) else {
            unreachable!()
        };
        i.source_ms += 1;
        let mut invalid = i.clone();
        invalid.progress = None;
        batch(
            &mut m,
            vec![visit(1, Body::Inventory(invalid)), baseline(1, 1)],
        );
        assert_eq!(m.work.seconds(MON - 1), None);
        if let Some(t) = ticket {
            assert!(!m.work.valid(&t, MON - 1));
        }
        i.source_ms += 1;
        i.details = None;
        i.progress.as_mut().unwrap().work[0].key = 5;
        for facility in [true, false] {
            let mut delta = i.clone();
            delta.facility_update = facility.then_some(1);
            delta.mission_update = !facility;
            send(&mut m, Tw, vec![Body::Inventory(delta)]);
        }
        assert!(m.work.take_due(MON - 1).is_none());
        assert_eq!(m.work.seconds(MON - 1), None);

        // Full progress without bag details restores timers, never shop consent.
        batch(&mut m, vec![visit(1, Body::Inventory(i))]);
        assert!(m.work.witness().is_none());
        let fresh = m.work.take_due(MON - 1).unwrap();
        assert!(m.work.notices(&fresh, MON - 1).contains(&Notice::Work));
    }
}

#[test]
fn scope_late_reader_cannot_revoke_the_next_process_with_the_same_source_number() {
    use crate::sidecar::session::tests::finish_reader;
    let meter = Arc::new(Mutex::new(mixed()));
    let old = meter.lock().unwrap().work.take_due(MON - 1).unwrap();
    finish_reader(&meter, 1, &[]);
    let mut m = meter.lock().unwrap();
    m.process_ended(1);
    m.configured(
        2,
        &v1::Configure {
            source: Some(v1::configure::Source::Live(Default::default())),
            client: Some(v1::Client {
                region: Tw as i32,
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    m.observe(
        2,
        &v1::Event {
            body: Some(Event::SourceStarted(v1::SourceStarted {
                live_capture: Some(true),
                source_generation: 2,
            })),
        },
    );
    m.observe(
        2,
        &v1::Event {
            body: Some(Event::Facts(v1::FactBatch {
                facts: vec![enter(1), visit(1, player(1)), baseline(1, 1)],
            })),
        },
    );
    drop(m);
    finish_reader(&meter, 1, &[]);
    let t = meter.lock().unwrap().work.take_due(MON - 1).unwrap();
    finish_reader(&meter, 1, &[1]);
    let mut m = meter.lock().unwrap();
    assert!(!m.work.valid(&old, MON - 1));
    assert_eq!(
        m.work.notices(&t, MON - 1),
        [Notice::Work, Notice::Daily, Notice::Weekly, Notice::Quest].into()
    );
    assert!(m.work.take_due(MON - 1).is_none());
}

#[test]
fn scope_reconfirmation_after_a_zone_switch_rechecks_known_claims() {
    let confirmed = |zone, account: &str| {
        let mut f = visit(zone, player(zone));
        f.source_zone = Some(zone);
        f.account_id = Some(account.into());
        f
    };
    for account in ["same", "other"] {
        let mut m = mixed();
        let now = MON - 1;
        let old = m.work.take_due(now).unwrap();
        batch(
            &mut m,
            vec![
                confirmed(1, "same"),
                enter(2),
                visit(2, player(2)),
                baseline(2, 2),
            ],
        );
        assert!(!m.work.valid(&old, now));
        assert!(m.work.take_due(now).is_none());
        batch(&mut m, vec![confirmed(2, account)]);
        assert_eq!(m.work.take_due(now).is_some(), account == "other");
        assert!(!m.work.valid(&old, now));
        assert!(m.work.take_due(now).is_none());
    }
}

fn next_player(zone: u64) -> (v1::Fact, v1::Fact) {
    let mut actor = visit(zone, player(zone));
    let Some(Body::Entity(e)) = &mut actor.body else {
        unreachable!()
    };
    e.character_id = Some("2".into());
    let mut progress = baseline(zone, zone);
    let Some(Body::Inventory(i)) = &mut progress.body else {
        unreachable!()
    };
    i.character_id = "2".into();
    (actor, progress)
}

fn drop_status(m: &mut Meter) {
    m.pong(
        1,
        &v1::Status {
            state: v1::CaptureState::Running as i32,
            facts_dropped: 1,
            ..Default::default()
        },
    );
}

#[test]
fn missing_zone_new_local_revokes_old_ticket_before_progress_or_drop_status() {
    let now = MON - 1;
    let mut m = mixed();
    let (old_visit, _) = m.work.witness().unwrap();
    let old = m.work.take_due(now).unwrap();
    let (actor, progress) = next_player(2);
    batch(&mut m, vec![actor.clone()]);
    assert!(!m.work.valid(&old, now));
    assert!(m.work.seconds(now).is_none());
    batch(&mut m, vec![baseline(1, 1), progress.clone()]);
    let (v, index) = m.work.witness().unwrap();
    assert_eq!(index, 1);
    assert_ne!(v, old_visit);
    assert!(!m.work.restock_apply(intent(old_visit, 2, &["1"])));
    assert!(m.work.restock_query(now).is_none());
    let t = m.work.take_due(now).unwrap();
    assert_eq!(
        m.work.notices(&t, now),
        [Notice::Work, Notice::Daily, Notice::Weekly, Notice::Quest].into()
    );
    assert!(m.work.restock_apply(intent(v, 2, &["1"])));
    pump(&mut m.work, &page(Tw), now);
    assert_eq!(notices(&mut m.work, now), r#"["restock"]"#);

    // A later drop count invalidates even a freshly inferred visit.
    drop_status(&mut m);
    assert!(!m.work.valid(&t, now));
    batch(&mut m, vec![progress.clone(), actor, baseline(1, 1)]);
    assert_eq!(m.work.seconds(now), None);
    batch(&mut m, vec![progress]);
    assert_eq!(m.work.seconds(now), Some(1));
    assert!(m.work.take_due(now).is_none());
}

#[test]
fn missing_zone_recovers_after_prior_drop_without_accepting_a_downgrade() {
    let now = MON - 1;
    let mut m = mixed();
    drop_status(&mut m);
    let (mut actor, mut progress) = next_player(3);
    actor.source_zone = Some(3);
    progress.source_zone = Some(3);
    batch(
        &mut m,
        vec![
            actor,
            progress,
            enter(2),
            visit(2, player(2)),
            baseline(2, 2),
        ],
    );
    assert_eq!(m.work.witness().map(|(_, index)| index), Some(1));
    let t = m.work.take_due(now).unwrap();
    batch(&mut m, vec![enter(3), visit(1, player(1)), baseline(1, 1)]);
    assert!(m.work.valid(&t, now));
    assert!(m.work.take_due(now).is_none());
    let Body::Inventory(mut delta) = full(now, false, false) else {
        unreachable!()
    };
    delta.instance_id = 3;
    delta.character_id = "2".into();
    delta.facility_update = Some(1);
    send(&mut m, Tw, vec![Body::Inventory(delta)]);
    assert_eq!(
        m.work.notices(&t, now),
        [Notice::Daily, Notice::Weekly, Notice::Quest].into()
    );
}

#[test]
fn missing_zone_first_appearance_prevents_late_older_connections_taking_over() {
    let now = MON - 1;
    let mut m = ready();
    let (actor, progress) = next_player(3);
    batch(&mut m, vec![actor, progress]);
    let t = m.work.take_due(now).unwrap();
    batch(&mut m, vec![visit(2, player(2)), baseline(2, 2)]);
    assert!(m.work.valid(&t, now));
    batch(&mut m, vec![enter(1), enter(3)]);
    assert!(m.work.valid(&t, now));
    drop_status(&mut m);
    batch(&mut m, vec![visit(2, player(2)), baseline(2, 2)]);
    assert_eq!(m.work.seconds(now), None);
}

#[test]
fn missing_zone_needs_a_proven_local_player_to_advance() {
    let now = MON - 1;
    let mut m = mixed();
    let t = m.work.take_due(now).unwrap();
    let (actor, progress) = next_player(3);
    batch(&mut m, vec![progress.clone()]);
    assert_eq!(m.work.notices(&t, now), ALL.into());
    for case in 0..9 {
        let mut bad = actor.clone();
        let Some(Body::Entity(e)) = &mut bad.body else {
            unreachable!()
        };
        match case {
            0 => bad.source_zone = Some(2),
            1 => bad.region = Jp as i32,
            2 => bad.source_generation += 1,
            3 => e.is_local = None,
            4 => e.instance_id = 0,
            5 => e.kind = v1::EntityKind::Pet as i32,
            6 => e.action = v1::EntityAction::Remove as i32,
            7 => e.character_id = None,
            _ => e.character_id = Some("0".into()),
        }
        batch(&mut m, vec![bad, progress.clone()]);
        assert_eq!(m.work.notices(&t, now), ALL.into(), "case {case}");
        assert!(m.work.witness().is_none());
    }
    batch(&mut m, vec![actor, progress]);
    assert!(!m.work.valid(&t, now));
}

#[test]
fn missing_zone_legacy_source_only_can_advance_after_known_zone_but_needs_matching_full() {
    let mut m = mixed();
    let t = m.work.take_due(MON - 1).unwrap();
    let (mut actor, mut progress) = next_player(2);
    actor.source_zone = actor.personal_zone.take();
    progress.source_zone = progress.personal_zone.take();
    batch(&mut m, vec![actor, baseline(1, 1)]);
    assert!(!m.work.valid(&t, MON - 1));
    assert!(m.work.take_due(MON - 1).is_none());
    batch(&mut m, vec![progress]);
    assert!(m.work.take_due(MON - 1).is_some());
}

#[test]
fn missing_zone_legacy_confirmation_without_any_marker_keeps_compatible_recovery() {
    let mut m = ready();
    let now = MON - 1;
    send(&mut m, Tw, vec![timers(1)]);
    let t = m.work.take_due(now).unwrap();
    let mut account = local(Tw, player(1));
    account.source_zone = Some(1);
    account.account_id = Some("confirmed".into());
    batch(&mut m, vec![account]);
    assert!(m.work.valid(&t, now));
    drop_status(&mut m);
    let mut fresh = timers(2);
    let Body::Inventory(i) = &mut fresh else {
        unreachable!()
    };
    i.progress.as_mut().unwrap().work[0].key = 8;
    send(&mut m, Tw, vec![player(2), fresh]);
    assert_eq!(m.work.seconds(now), Some(1));
    assert_eq!(notices(&mut m.work, now), r#"["work"]"#);
    assert!(m.work.take_due(now).is_none());
}

#[test]
fn missing_zone_invalid_first_player_cannot_supply_a_baseline() {
    for (zone, id) in [
        (0, "2"),
        (3, "0"),
        (3, "-1"),
        (3, "opaque"),
        (3, "02"),
        (3, "+2"),
        (3, "9223372036854775808"),
    ] {
        let mut m = ready();
        let (mut actor, mut progress) = next_player(3);
        actor.personal_zone = Some(zone);
        progress.personal_zone = Some(zone);
        let Some(Body::Entity(e)) = &mut actor.body else {
            unreachable!()
        };
        e.character_id = Some(id.into());
        let Some(Body::Inventory(i)) = &mut progress.body else {
            unreachable!()
        };
        i.character_id = id.into();
        batch(&mut m, vec![actor, progress]);
        assert!(m.work.witness().is_none(), "zone {zone}, id {id}");
        assert!(m.work.take_due(MON - 1).is_none());
        let (actor, progress) = next_player(2);
        batch(&mut m, vec![actor, progress]);
        assert!(m.work.take_due(MON - 1).is_some());
    }
}

#[test]
fn missing_zone_inferred_visit_requires_valid_ids_until_matching_marker() {
    let mut m = ready();
    let (actor, progress) = next_player(2);
    batch(&mut m, vec![actor, progress]);
    let t = m.work.take_due(MON - 1).unwrap();
    batch(&mut m, vec![visit(2, player(3)), baseline(2, 3)]);
    assert!(m.work.valid(&t, MON - 1));
    assert!(m.work.witness().is_none());
    batch(&mut m, vec![enter(2), visit(2, player(3)), baseline(2, 3)]);
    assert!(!m.work.valid(&t, MON - 1));
    assert!(m.work.witness().is_some());
}
