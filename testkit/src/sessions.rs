//! Strategies of event streams that look like a session. They are made for state-aware tests: the moves are the ones the
//! modules keep state across (who is who, zones, idle gaps, our name told late), in an order a proptest can shrink.

use crate::events::{actor, hit, self_named, zone};
use mmk_proto::v1::{self, ActorKind};
use proptest::prelude::*;

/// Players are `1..=PLAYERS`, monsters start at `MONSTER`.
pub const PLAYERS: u64 = 4;
pub const MONSTER: u64 = 100;

#[derive(Clone, Debug)]
enum Step {
    Hit {
        src: u64,
        dst: u64,
        skill: u32,
        amount: u64,
        flags: u64,
    },
    Zone(u32),
    Actor(u64),
    SelfNamed,
}

fn step() -> impl Strategy<Value = (f64, Step)> {
    // Mostly short gaps; now and then one longer than any idle time a module uses.
    let dt = prop_oneof![8 => 0.0..2.0f64, 1 => 5.0..60.0f64, 1 => 120.0..600.0f64];
    let what = prop_oneof![
        12 => (1..=PLAYERS, MONSTER..MONSTER + 3, 0..6u32, 1..10_000u64, 0..8u64)
            .prop_map(|(src, dst, skill, amount, flags)| Step::Hit { src, dst, skill, amount, flags }),
        1 => (1..4u32).prop_map(Step::Zone),
        2 => (1..=PLAYERS + 3).prop_map(Step::Actor),
        1 => Just(Step::SelfNamed),
    ];
    (dt, what)
}

/// A session of up to `max` steps: the actors told first, then hits, zone changes, actors told again and our name told
/// at some point. Times never go back; the hits' numbers (`seq`) go up by one.
pub fn session(max: usize) -> impl Strategy<Value = Vec<v1::Event>> {
    proptest::collection::vec(step(), 0..=max).prop_map(|steps| {
        let mut out = vec![zone(0.0, 1)];
        for p in 1..=PLAYERS {
            out.push(actor(0.0, p, ActorKind::Player, Some(&format!("p{p}"))));
        }
        for m in MONSTER..MONSTER + 3 {
            out.push(actor(0.0, m, ActorKind::Npc, None));
        }
        let (mut t, mut seq) = (0.0, 0u64);
        for (dt, s) in steps {
            t += dt;
            out.push(match s {
                Step::Hit {
                    src,
                    dst,
                    skill,
                    amount,
                    flags,
                } => {
                    seq += 1;
                    hit(seq, t, src, dst, skill, amount, flags)
                }
                Step::Zone(z) => zone(t, z),
                Step::Actor(id) => {
                    let kind = if id <= PLAYERS {
                        ActorKind::Player
                    } else {
                        ActorKind::Npc
                    };
                    actor(t, id, kind, None)
                }
                Step::SelfNamed => self_named(t, "p1"),
            });
        }
        out
    })
}
