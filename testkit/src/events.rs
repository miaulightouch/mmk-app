//! Builders of the core's events.

use mmk_proto::v1::{self, ActorKind, event::Kind, hit_source::Of};

pub fn ev(k: Kind) -> v1::Event {
    v1::Event { kind: Some(k) }
}

/// What a hit says made it: a skill, or none for `0`.
pub fn skill_source(skill: u32) -> Option<v1::HitSource> {
    (skill != 0).then_some(v1::HitSource {
        of: Some(Of::Skill(skill)),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn hit(seq: u64, t: f64, src: u64, dst: u64, skill: u32, amount: u64, flags: u64) -> v1::Event {
    ev(Kind::Hit(v1::Hit {
        seq,
        t,
        src,
        dst,
        source: skill_source(skill),
        amount,
        flags,
        ..Default::default()
    }))
}

pub fn zone(t: f64, zone: u32) -> v1::Event {
    ev(Kind::Zone(v1::Zone { t, zone }))
}

pub fn actor(t: f64, id: u64, kind: ActorKind, name: Option<&str>) -> v1::Event {
    ev(Kind::Actor(v1::Actor {
        t,
        id,
        kind: kind as i32,
        name: name.map(Into::into),
        ..Default::default()
    }))
}

pub fn self_named(t: f64, name: &str) -> v1::Event {
    ev(Kind::SelfNamed(v1::SelfNamed {
        t,
        name: name.into(),
        job: None,
    }))
}
