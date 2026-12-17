//! Fixed synthetic encounters for the recording-mode desktop test.
//! No caller-supplied facts, file paths or web commands.
use crate::meter::Meter;
use mmk_proto::v1::{self, event::Body as Event, fact::Body};

pub(crate) struct Fixture;

pub(crate) fn seed(meter: &mut Meter) {
    let region = v1::Region::Tw as i32;
    meter.configured(
        1,
        &v1::Configure {
            source: Some(v1::configure::Source::Recording(Default::default())),
            client: Some(v1::Client {
                region,
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let mut observe = |body| meter.observe(1, &v1::Event { body: Some(body) });
    observe(Event::SourceStarted(v1::SourceStarted {
        source_generation: 1,
    }));
    let fact = |seconds: i64, body| v1::Fact {
        source_generation: 1,
        region,
        account_id: Some("synthetic-history".into()),
        ts_ns: 9_007_199_254_740_993 + seconds * 1_000_000_000,
        body: Some(body),
    };
    let mut facts = vec![fact(
        -1,
        Body::Entity(v1::Entity {
            instance_id: 7,
            action: v1::EntityAction::Upsert as i32,
            kind: v1::EntityKind::Player as i32,
            is_local: Some(true),
            character_id: Some("synthetic-player".into()),
            ..Default::default()
        }),
    )];
    for i in 0..12 {
        for (offset, revision, damage) in [(0, 1, 100), (10, 2, 120)] {
            facts.push(fact(
                i * 20 + offset,
                Body::Hit(v1::Hit {
                    hit_id: i as u64 + 1,
                    revision,
                    attacker_instance_id: Some(7),
                    damage: Some(damage),
                    countable: true,
                    ..Default::default()
                }),
            ));
        }
    }
    facts.push(fact(235, Body::CharacterPosition(Default::default())));
    observe(Event::Facts(v1::FactBatch { facts }));
}
