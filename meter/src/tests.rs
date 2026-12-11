use super::*;
use mmk_proto::v1::ActorKind;

fn ev(k: Kind) -> v1::Event {
    v1::Event { kind: Some(k) }
}

fn hit(seq: u64, t: f64, src: u64, dst: u64, skill: u32, amount: u64, flags: u64) -> v1::Event {
    ev(Kind::Hit(v1::Hit {
        seq,
        t,
        src,
        dst,
        source: crate::source_of(skill),
        amount,
        flags,
        ..Default::default()
    }))
}

fn zone(t: f64, z: u32) -> v1::Event {
    ev(Kind::Zone(v1::Zone { t, zone: z }))
}

fn actor(id: u64, kind: ActorKind, name: Option<&str>) -> v1::Actor {
    v1::Actor {
        id,
        kind: kind as i32,
        name: name.map(Into::into),
        ..Default::default()
    }
}

fn run(f: &mut Fights, evs: &[v1::Event]) {
    for e in evs {
        f.event(e);
    }
}

#[test]
fn idle_and_zones_split_fights() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            hit(1, 0.0, 1, 9, 5, 10, 0),
            hit(2, 10.0, 1, 9, 5, 10, 0),
            hit(3, 31.0, 1, 9, 5, 10, 0),
            hit(4, 31.5, 1, 9, 5, 10, 0),
            zone(32.0, 8),
            hit(5, 33.0, 1, 9, 5, 10, 0),
        ],
    );
    let ids: Vec<(u32, Option<u32>, u64)> = f.all().map(|x| (x.id, x.zone, x.total())).collect();
    assert_eq!(ids, [(1, Some(7), 20), (2, Some(7), 20), (3, Some(8), 10)]);
}

#[test]
fn a_skill_named_later_moves_the_hit() {
    let mut f = Fights::new(20.0);
    f.keep_hits();
    run(
        &mut f,
        &[
            hit(1, 0.0, 1, 9, 0, 50, 1),
            hit(2, 0.1, 1, 9, 0, 60, 0),
            ev(Kind::HitCorrected(v1::HitCorrected {
                seq: 2,
                source: crate::source_of(77),
            })),
        ],
    );
    let a = &f.current.actors[&1];
    assert_eq!(
        (a.skills[&0].total, a.skills[&0].hits, a.skills[&77].total),
        (50, 1, 60)
    );
    assert_eq!(f.current.hits.as_ref().unwrap()[1].skill, 77);
    // A correction for a hit of a fight already closed is left as is.
    run(
        &mut f,
        &[
            hit(3, 30.0, 1, 9, 5, 1, 0),
            ev(Kind::HitCorrected(v1::HitCorrected {
                seq: 1,
                source: crate::source_of(78),
            })),
        ],
    );
    assert_eq!((f.late, f.done[0].actors[&1].skills[&0].total), (1, 50));
}

#[test]
fn hit_kinds_follow_a_hit_named_later() {
    use mmk_proto::v1::HitMark as F;
    let (p, d) = (1u64 << F::Powerful as u64, 1u64 << F::DoubleHit as u64);
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            hit(1, 0.0, 1, 9, 0, 50, p | d),
            ev(Kind::HitCorrected(v1::HitCorrected {
                seq: 1,
                source: crate::source_of(77),
            })),
        ],
    );
    let a = &f.current.actors[&1];
    assert!(!a.skills.contains_key(&0));
    let s = &a.skills[&77];
    assert_eq!((s.hits, s.powerful, s.rapid, s.double), (1, 1, 0, 1));
}

#[test]
fn skill_uses_just_before_belong_to_the_fight_they_open() {
    let cast = |t, skill| ev(Kind::Cast(v1::Cast { t, src: 1, skill }));
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            cast(0.0, 1),
            cast(8.0, 2),
            hit(1, 10.0, 1, 9, 2, 5, 0),
            cast(12.0, 3),
        ],
    );
    assert_eq!(f.current.casts[&1], [(8.0, 2), (12.0, 3)]);
}

#[test]
fn hits_on_a_broken_target_are_one_break() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            hit(1, 0.0, 1, 9, 5, 1, 0),
            hit(2, 1.0, 1, 9, 5, 1, 2),
            hit(3, 2.0, 1, 9, 5, 1, 2),
            hit(4, 9.0, 1, 9, 5, 1, 4),
        ],
    );
    assert_eq!(f.current.breaks, [(1.0, 9), (9.0, 9)]);
}

#[test]
fn a_new_id_mid_fight_is_the_same_one() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            ev(Kind::Actor(v1::Actor {
                pet: Some(30),
                owner: Some(1),
                ..actor(4, ActorKind::Pet, None)
            })),
            hit(1, 0.0, 1, 9, 5, 10, 0),
            hit(2, 0.5, 2, 9, 0, 3, 0),
            ev(Kind::IdChanged(v1::IdChanged {
                t: 1.0,
                old: 1,
                new: 11,
            })),
            hit(3, 1.5, 11, 9, 5, 7, 0),
            ev(Kind::IdChanged(v1::IdChanged {
                t: 1.6,
                old: 2,
                new: 12,
            })),
            ev(Kind::HitCorrected(v1::HitCorrected {
                seq: 2,
                source: crate::source_of(66),
            })),
        ],
    );
    assert!(!f.current.actors.contains_key(&1));
    assert_eq!(
        (f.current.actors[&11].total, f.current.actors[&11].hits),
        (17, 2)
    );
    assert_eq!(f.current.actors[&12].skills[&66].total, 3);
    assert_eq!(f.roster.pets[&4], (11, 30));
}

#[test]
fn field_zones_count_nothing_unless_asked() {
    let mut f = Fights::new(20.0);
    f.fields.insert(7);
    run(&mut f, &[zone(0.0, 7), hit(1, 0.0, 1, 9, 5, 10, 0)]);
    assert!(f.current.is_empty());
    f.record_fields = true;
    run(&mut f, &[hit(2, 1.0, 1, 9, 5, 10, 0)]);
    assert_eq!(f.current.total(), 10);
}

/// Fights in zone 7 from our hits at 0 and 1 s, another player's at 12 s, a monster's on us at 18 s, another
/// player's at 30 s and ours at 35 and 36 s: (start, hits) of each, with zone 7 a field or not, ours known or not.
fn split_by_whose_hits(field: bool, self_known: bool) -> Vec<(Option<f64>, u32)> {
    let mine = |seq, t| hit(seq, t, 1, 9, 5, 10, 0);
    let others = |seq, t| hit(seq, t, 2, 9, 5, 10, 0);
    let mut f = Fights::new(20.0);
    f.record_fields = true;
    if field {
        f.fields.insert(7);
    }
    run(&mut f, &[zone(0.0, 7)]);
    if self_known {
        run(
            &mut f,
            &[ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me"))))],
        );
    }
    run(&mut f, &[mine(1, 0.0), mine(2, 1.0), others(3, 12.0)]);
    run(&mut f, &[hit(4, 18.0, 9, 1, 5, 10, 0)]);
    if field && self_known {
        // The idle time counts from our last hit.
        assert_eq!(f.current.active, 1.0);
    }
    run(&mut f, &[others(5, 30.0), mine(6, 35.0), mine(7, 36.0)]);
    f.all().map(|x| (x.start, x.hit_count())).collect()
}

#[test]
fn in_a_field_only_our_own_hits_keep_a_fight_going() {
    // 29 s after our last hit: the next hit, whoever's, starts a new fight.
    assert_eq!(
        split_by_whose_hits(true, true),
        [(Some(0.0), 4), (Some(30.0), 3)]
    );
}

#[test]
fn elsewhere_or_while_ours_is_not_known_every_hit_keeps_a_fight_going() {
    assert_eq!(split_by_whose_hits(false, true), [(Some(0.0), 7)]);
    assert_eq!(split_by_whose_hits(true, false), [(Some(0.0), 7)]);
}

#[test]
fn a_fields_boss_map_is_counted_whatever_the_setting_and_split_as_a_field_is() {
    let mine = |seq, t| hit(seq, t, 1, 9, 5, 10, 0);
    let others = |seq, t| hit(seq, t, 2, 9, 5, 10, 0);
    let mut f = Fights::new(20.0);
    f.fields.insert(8);
    f.field_boss_zones.insert(7);
    assert!(!f.record_fields);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me")))),
            mine(1, 0.0),
            mine(2, 1.0),
            others(3, 12.0),
            hit(4, 18.0, 9, 1, 5, 10, 0),
            others(5, 30.0),
            mine(6, 35.0),
            mine(7, 36.0),
        ],
    );
    // As in a field: 29 s after our last hit, the next hit starts a new fight.
    assert_eq!(
        f.all()
            .map(|x| (x.start, x.hit_count()))
            .collect::<Vec<_>>(),
        [(Some(0.0), 4), (Some(30.0), 3)]
    );
    // A field, the setting off: not counted.
    run(&mut f, &[zone(40.0, 8), mine(8, 41.0), mine(9, 42.0)]);
    assert!(f.current.is_empty());
}

#[test]
fn in_a_field_a_fight_is_over_the_idle_time_after_our_own_last_hit() {
    let mut f = Fights::new(20.0);
    f.record_fields = true;
    f.fields.insert(7);
    f.set_recording(true);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me")))),
            hit(1, 0.0, 1, 9, 5, 10, 0),
            hit(2, 2.0, 2, 9, 5, 10, 0),
            hit(3, 15.0, 2, 9, 5, 10, 0),
        ],
    );
    // One hit of ours, and 20 s since it, others still fighting: dropped.
    assert!(f.close_idle(21.0));
    assert!(f.current.is_empty() && f.done.is_empty());
}

/// Field fights in zone 7, recorded, with our character (1) known: a pet of ours is 3, of another player 4.
fn field_fights() -> Fights {
    let mut f = Fights::new(20.0);
    f.record_fields = true;
    f.fields.insert(7);
    f.set_recording(true);
    let pet = |id, owner| {
        ev(Kind::Actor(v1::Actor {
            pet: Some(50),
            owner: Some(owner),
            ..actor(id, ActorKind::Pet, None)
        }))
    };
    run(
        &mut f,
        &[
            zone(0.0, 7),
            ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me")))),
            pet(3, 1),
            pet(4, 2),
        ],
    );
    f
}

#[test]
fn in_a_field_our_pets_hits_keep_a_fight_going_and_other_pets_do_not() {
    let mut f = field_fights();
    // Ours at 0, our pet at 15 and 30, ours again at 45: no pause of 20 s on our side.
    run(
        &mut f,
        &[
            hit(1, 0.0, 1, 9, 5, 10, 0),
            hit(2, 15.0, 3, 9, 5, 10, 0),
            hit(3, 30.0, 3, 9, 5, 10, 0),
            hit(4, 45.0, 1, 9, 5, 10, 0),
        ],
    );
    assert_eq!(f.current.active, 45.0);
    assert!(f.done.is_empty());
    // Another player's pet at 50 keeps nothing going: ours at 70, 25 s after our last, is a new fight's.
    run(
        &mut f,
        &[hit(5, 50.0, 4, 9, 5, 10, 0), hit(6, 70.0, 1, 9, 5, 10, 0)],
    );
    assert_eq!(f.current.active, 70.0);
    assert_eq!(f.current.start, Some(70.0));
    assert_eq!(f.done.len(), 1);
}

#[test]
fn in_a_field_what_comes_after_the_idle_time_is_not_the_fights() {
    let mut f = field_fights();
    // Ours at 0 and 1, another player's at 12: the idle time ends at 21, not 32.
    run(
        &mut f,
        &[
            hit(1, 0.0, 1, 9, 5, 10, 0),
            hit(2, 1.0, 1, 9, 5, 10, 0),
            hit(3, 12.0, 2, 9, 5, 10, 0),
        ],
    );
    let recorded = |f: &mut Fights| -> u32 {
        f.take_records()
            .iter()
            .map(|o| match o {
                record::Out::Events { count, .. } => *count,
                _ => 0,
            })
            .sum()
    };
    assert_eq!(recorded(&mut f), 3);
    // A skill use and an effect at 25: after the idle time, so neither the fight's skill use nor in its record.
    run(
        &mut f,
        &[
            ev(Kind::Cast(v1::Cast {
                t: 25.0,
                src: 1,
                skill: 6,
            })),
            ev(Kind::Effect(v1::Effect {
                t: 25.0,
                entity: 9,
                instance: 1,
                key: 5,
                stacks: 1,
                caster: 1,
            })),
        ],
    );
    assert!(!f.current.casts.contains_key(&1));
    assert_eq!(recorded(&mut f), 0);
}

#[test]
fn a_zone_not_known_is_no_zone() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            hit(1, 1.0, 1, 9, 5, 10, 0),
            hit(11, 1.5, 1, 9, 5, 10, 0),
        ],
    );
    assert_eq!(f.current.zone, Some(7));
    // Entered a zone whose start was not seen: the fight ends, and the next one is in no zone (not in 7, not in "0").
    run(&mut f, &[zone(2.0, 0), hit(2, 3.0, 1, 9, 5, 10, 0)]);
    assert_eq!(f.done.last().and_then(|d| d.zone), Some(7));
    assert_eq!(f.current.zone, None);
}

#[test]
fn a_zone_entered_again_starts_over() {
    let mut f = Fights::new(20.0);
    let actor = |id: u64, kind: v1::ActorKind| {
        ev(Kind::Actor(v1::Actor {
            id,
            kind: kind as i32,
            name: Some("me".into()),
            ..Default::default()
        }))
    };
    run(
        &mut f,
        &[
            zone(0.0, 7),
            actor(1, v1::ActorKind::Self_),
            hit(1, 1.0, 1, 9, 5, 10, 0),
            hit(11, 1.5, 1, 9, 5, 10, 0),
        ],
    );
    let first = f.current.id;
    // The same dungeon once more: a new fight, and our character has a new id.
    run(
        &mut f,
        &[
            zone(2.0, 7),
            actor(3, v1::ActorKind::Self_),
            hit(2, 3.0, 3, 9, 5, 10, 0),
        ],
    );
    assert_eq!(f.done.last().map(|d| d.id), Some(first));
    assert_eq!(f.roster.self_ids.iter().copied().collect::<Vec<_>>(), [3]);
    assert_eq!(
        f.done
            .last()
            .unwrap()
            .roster
            .as_ref()
            .unwrap()
            .self_ids
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [1]
    );
}

#[test]
fn a_restart_closes_the_fight_and_forgets_the_zone() {
    let mut f = Fights::new(20.0);
    f.fields.insert(7);
    run(
        &mut f,
        &[
            zone(0.0, 8),
            hit(1, 1.0, 1, 9, 5, 10, 0),
            hit(11, 1.5, 1, 9, 5, 10, 0),
        ],
    );
    let id = f.current.id;
    assert!(f.restart());
    assert_eq!(f.done.last().map(|d| d.id), Some(id));
    assert_eq!((f.zone, f.current.id), (None, id + 1));
    // Until the zone is told again, hits count (as the app does at its start).
    run(&mut f, &[hit(2, 2.0, 1, 9, 5, 10, 0)]);
    assert_eq!(f.current.total(), 10);
    // That one hit alone is no fight: it is not kept.
    assert!(f.restart());
    assert_eq!(f.done.len(), 1);
    run(&mut f, &[zone(3.0, 7), hit(3, 4.0, 1, 9, 5, 10, 0)]);
    assert!(f.current.is_empty());
}

#[test]
fn who_is_who_starts_over_in_each_zone_and_a_closed_fight_keeps_its_own() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            ev(Kind::Actor(v1::Actor {
                job: Some(3),
                ..actor(1, ActorKind::Self_, Some("me"))
            })),
            ev(Kind::SkillGrades(v1::SkillGrades {
                grades: [(5, 20)].into(),
            })),
            hit(1, 0.1, 1, 9, 5, 5, 0),
            hit(2, 0.2, 1, 9, 5, 5, 0),
            zone(1.0, 8),
        ],
    );
    assert!(f.roster.names.is_empty() && f.roster.self_ids.is_empty());
    assert_eq!(f.roster.grades[&5], 20, "grades are the character's");
    let r = f.roster_of(&f.done[0]);
    assert_eq!((r.names[&1].as_str(), r.jobs[&1]), ("me", 3));
    assert!(r.self_ids.contains(&1));
}

#[test]
fn a_pet_taken_for_ours_is_put_right() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            ev(Kind::Actor(actor(4, ActorKind::Self_, None))),
            ev(Kind::Actor(actor(1, ActorKind::Self_, None))),
            ev(Kind::Actor(v1::Actor {
                pet: Some(30),
                owner: Some(1),
                ..actor(4, ActorKind::Pet, None)
            })),
        ],
    );
    assert_eq!(f.roster.self_ids, [1].into());
    assert_eq!(f.roster.pets[&4], (1, 30));
}

#[test]
fn our_name_told_later_names_the_fights_before() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            ev(Kind::Actor(actor(1, ActorKind::Self_, None))),
            hit(1, 0.0, 1, 9, 5, 5, 0),
            hit(11, 0.5, 1, 9, 5, 5, 0),
            zone(1.0, 8),
            ev(Kind::Actor(actor(2, ActorKind::Self_, None))),
            hit(2, 2.0, 2, 9, 5, 5, 0),
            hit(12, 2.5, 2, 9, 5, 5, 0),
            zone(3.0, 9),
            ev(Kind::SelfNamed(v1::SelfNamed {
                t: 4.0,
                name: "me".into(),
                job: Some(3),
            })),
        ],
    );
    assert_eq!(
        f.take_named(),
        [
            (2, "me".to_string(), Some(3)),
            (1, "me".to_string(), Some(3))
        ]
    );
    assert_eq!(f.roster_of(&f.done[0]).names[&1], "me");
    assert_eq!(f.roster_of(&f.done[1]).jobs[&2], 3);
}

#[test]
fn timelines_are_per_tick_from_the_first_hit() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            hit(1, 5.0, 1, 9, 5, 10, 1),
            hit(2, 5.25, 1, 9, 5, 20, 0),
            hit(3, 5.28, 1, 9, 6, 1, 0),
        ],
    );
    let a = &f.current.actors[&1];
    assert_eq!(a.timeline, [10, 0, 21]);
    assert_eq!(a.hit_timeline, [(1, 1), (0, 0), (2, 0)]);
    assert_eq!(a.skills[&5].slots, [(0, 10, 1, 1), (2, 20, 1, 0)]);
    assert_eq!((a.crits, a.max_hit, a.targets[&9]), (1, 20, 31));
}

#[test]
fn powerful_and_rapid_hits_are_counted() {
    use mmk_proto::v1::HitMark as F;
    let (p, r) = (1u64 << F::Powerful as u64, 1u64 << F::Rapid as u64);
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            hit(1, 5.0, 1, 9, 5, 10, p),
            hit(2, 5.5, 1, 9, 5, 20, p | r),
            hit(3, 6.0, 1, 9, 5, 1, 0),
        ],
    );
    let a = &f.current.actors[&1];
    assert_eq!((a.hits, a.powerful, a.rapid), (3, 2, 1));
}

#[test]
fn hit_kinds_are_counted_per_skill() {
    use mmk_proto::v1::HitMark as F;
    let (p, r, d) = (
        1u64 << F::Powerful as u64,
        1u64 << F::Rapid as u64,
        1u64 << F::DoubleHit as u64,
    );
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            hit(1, 5.0, 1, 9, 5, 10, p),
            hit(2, 5.5, 1, 9, 5, 20, p | r | d),
            hit(3, 6.0, 1, 9, 6, 1, d),
        ],
    );
    let a = &f.current.actors[&1];
    assert_eq!((a.hits, a.powerful, a.rapid, a.double), (3, 2, 1, 2));
    let s5 = &a.skills[&5];
    assert_eq!((s5.hits, s5.powerful, s5.rapid, s5.double), (2, 2, 1, 1));
    let s6 = &a.skills[&6];
    assert_eq!((s6.hits, s6.powerful, s6.rapid, s6.double), (1, 0, 0, 1));
}

mod records {
    use super::*;
    use crate::record::{self, Out};

    /// A session with what records have to carry: who is who learned before the fight, skill uses just before
    /// it, grades, a skill named later, an id change, someone learned mid-fight, effects, a pause and a zone.
    fn session() -> Vec<v1::Event> {
        let cast = |t, src, skill| ev(Kind::Cast(v1::Cast { t, src, skill }));
        let effect = |t, entity| {
            ev(Kind::Effect(v1::Effect {
                t,
                entity,
                instance: 1,
                key: 5,
                stacks: 1,
                caster: 1,
            }))
        };
        vec![
            zone(0.0, 7),
            ev(Kind::Actor(v1::Actor {
                job: Some(3),
                attack: Some(900),
                ..actor(1, ActorKind::Self_, Some("me"))
            })),
            ev(Kind::Actor(v1::Actor {
                npc: Some(100),
                defence: Some(50),
                ..actor(9, ActorKind::Npc, None)
            })),
            ev(Kind::Actor(v1::Actor {
                npc: Some(101),
                ..actor(8, ActorKind::Npc, None)
            })),
            ev(Kind::Actor(v1::Actor {
                pet: Some(30),
                owner: Some(1),
                ..actor(4, ActorKind::Pet, None)
            })),
            ev(Kind::SkillGrades(v1::SkillGrades {
                grades: [(5, 20)].into(),
            })),
            cast(0.5, 1, 1),
            cast(2.0, 1, 2),
            hit(1, 3.0, 1, 9, 2, 50, 1),
            effect(3.1, 9),
            effect(3.1, 8),
            hit(2, 3.2, 4, 9, 0, 10, 4),
            ev(Kind::HitCorrected(v1::HitCorrected {
                seq: 2,
                source: crate::source_of(66),
            })),
            ev(Kind::Actor(v1::Actor {
                name: Some("you".into()),
                job: Some(4),
                ..actor(2, ActorKind::Player, None)
            })),
            hit(3, 4.0, 2, 9, 7, 30, 0),
            ev(Kind::IdChanged(v1::IdChanged {
                t: 4.5,
                old: 9,
                new: 10,
            })),
            ev(Kind::Actor(v1::Actor {
                npc: Some(100),
                defence: Some(50),
                ..actor(10, ActorKind::Npc, None)
            })),
            hit(4, 5.0, 1, 10, 2, 70, 8),
            cast(30.0, 1, 3),
            hit(5, 31.0, 1, 10, 3, 5, 0),
            hit(7, 31.5, 1, 10, 3, 5, 0),
            zone(40.0, 8),
            hit(6, 41.0, 1, 3, 3, 1, 0),
        ]
    }

    fn same(a: &Fight, b: &Fight, ra: &Roster, rb: &Roster) {
        assert_eq!(
            (a.id, a.zone, a.start, a.last),
            (b.id, b.zone, b.start, b.last)
        );
        assert_eq!(a.actors, b.actors);
        assert_eq!(
            (&a.breaks, &a.casts, &a.hits),
            (&b.breaks, &b.casts, &b.hits)
        );
        // Those taking part are known alike (the snapshot keeps only them).
        for id in a
            .actors
            .keys()
            .chain(a.actors.values().flat_map(|x| x.targets.keys()))
        {
            assert_eq!(ra.actor(0.0, *id), rb.actor(0.0, *id), "actor {id}");
        }
        assert_eq!((&ra.self_ids, &ra.grades), (&rb.self_ids, &rb.grades));
    }

    #[test]
    fn records_give_their_fights_again() {
        let mut live = Fights::new(20.0);
        live.keep_hits();
        live.set_recording(true);
        run(&mut live, &session());
        // Each recording as it is written: id, start, snapshot, events, closed.
        type File = (u32, f64, Vec<u8>, Vec<u8>, bool);
        let mut files: Vec<File> = vec![];
        for o in live.take_records() {
            match o {
                Out::Open {
                    id,
                    start,
                    snapshot,
                } => files.push((id, start, snapshot, vec![], false)),
                Out::Events { id, bytes, .. } => files
                    .iter_mut()
                    .find(|f| f.0 == id)
                    .unwrap()
                    .3
                    .extend(bytes),
                Out::Close { id } => files.iter_mut().find(|f| f.0 == id).unwrap().4 = true,
                Out::Discard { id } => files.retain(|f| f.0 != id),
            }
        }
        assert_eq!(
            files.iter().map(|f| (f.0, f.1, f.4)).collect::<Vec<_>>(),
            [(1, 3.0, true), (2, 31.0, true), (3, 41.0, false)]
        );
        let fights: Vec<&Fight> = live.all().collect();
        for (f, (id, _, snap, events, _)) in fights.iter().zip(&files) {
            let snap = record::trim(snap, events).unwrap();
            let r = record::replay(&snap, events, *id, 20.0).unwrap();
            same(&r.current, f, &r.roster, live.roster_of(f));
        }
        // The second fight's skill use came before its first hit, after the first had gone idle.
        assert_eq!(fights[1].casts[&1], [(30.0, 3)]);
        // Effects during the fight are kept on anyone (who is hit later may have had one put on before);
        // the trimmed snapshot keeps only who took part.
        let evs = record::decode(&files[0].3).unwrap();
        assert_eq!(
            evs.iter()
                .filter(|e| matches!(e.kind, Some(Kind::Effect(_))))
                .count(),
            2
        );
        let snap = record::decode(&record::trim(&files[0].2, &files[0].3).unwrap()).unwrap();
        let ids: Vec<u64> = snap
            .iter()
            .filter_map(|e| {
                if let Some(Kind::Actor(a)) = &e.kind {
                    Some(a.id)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(ids, [1, 4, 9]);
        // An effect still on as the next fight starts is in its snapshot, under the id it has by then.
        let snap = record::decode(&record::trim(&files[1].2, &files[1].3).unwrap()).unwrap();
        let on: Vec<u64> = snap
            .iter()
            .filter_map(|e| {
                if let Some(Kind::Effect(x)) = &e.kind {
                    Some(x.entity)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(on, [10]);
    }

    #[test]
    fn our_name_can_be_given_later() {
        let mut live = Fights::new(20.0);
        live.set_recording(true);
        run(
            &mut live,
            &[
                ev(Kind::Actor(actor(1, ActorKind::Self_, None))),
                ev(Kind::Actor(v1::Actor {
                    job: Some(4),
                    ..actor(2, ActorKind::Player, Some("friend"))
                })),
                ev(Kind::Actor(v1::Actor {
                    job: Some(5),
                    ..actor(3, ActorKind::Player, Some("stranger"))
                })),
                hit(1, 0.0, 1, 9, 5, 1, 0),
                hit(2, 0.1, 2, 9, 5, 1, 0),
                hit(3, 0.2, 3, 9, 5, 1, 0),
            ],
        );
        let Out::Open { snapshot, .. } = &live.take_records()[0] else {
            panic!()
        };
        let named = |b: &[u8]| -> Vec<(u64, Option<String>)> {
            record::decode(b)
                .unwrap()
                .into_iter()
                .filter_map(|e| {
                    if let Some(Kind::Actor(a)) = e.kind {
                        Some((a.id, a.name))
                    } else {
                        None
                    }
                })
                .collect()
        };
        assert_eq!(
            named(snapshot),
            [
                (1, None),
                (2, Some("friend".into())),
                (3, Some("stranger".into()))
            ]
        );
        let (snap, _) = record::name_self(snapshot, &[], "me", Some(3))
            .unwrap()
            .unwrap();
        assert_eq!(named(&snap)[0], (1, Some("me".into())));
        assert!(
            record::name_self(&snap, &[], "me", Some(3))
                .unwrap()
                .is_none(),
            "named already"
        );
    }
}

#[test]
fn one_hit_is_no_fight() {
    let me = ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me"))));
    let mut f = Fights::new(20.0);
    f.set_recording(true);
    // One hit, then nothing for longer than the idle time; and one hit before the zone changes (also in no zone).
    run(
        &mut f,
        &[
            me.clone(),
            hit(1, 0.0, 1, 9, 5, 10, 0),
            hit(2, 30.0, 1, 9, 5, 10, 0),
            zone(31.0, 7),
        ],
    );
    // One hit of ours, however often we were hit.
    run(
        &mut f,
        &[
            me.clone(),
            hit(3, 32.0, 1, 9, 5, 10, 0),
            hit(4, 33.0, 9, 1, 5, 10, 0),
            hit(5, 34.0, 9, 1, 5, 10, 0),
            zone(35.0, 8),
        ],
    );
    assert!(f.done.is_empty());
    let outs = f.take_records();
    assert_eq!(
        outs.iter()
            .filter(|o| matches!(o, record::Out::Discard { .. }))
            .count(),
        3,
        "{outs:?}"
    );
    // One hit of ours, however often those with us hit.
    run(
        &mut f,
        &[
            me.clone(),
            hit(6, 36.0, 1, 9, 5, 10, 0),
            hit(7, 37.0, 2, 9, 5, 10, 0),
            hit(8, 38.0, 2, 9, 5, 10, 0),
            zone(39.0, 7),
        ],
    );
    assert!(f.done.is_empty());
    // One hit by another with us and none of ours: the only one of our side.
    run(
        &mut f,
        &[me.clone(), hit(9, 40.0, 2, 9, 5, 10, 0), zone(41.0, 8)],
    );
    assert!(f.done.is_empty());
    // Two of ours are a fight; its number is not one given before.
    run(
        &mut f,
        &[
            me,
            hit(10, 42.0, 1, 9, 5, 10, 0),
            hit(11, 43.0, 1, 9, 5, 10, 0),
        ],
    );
    assert!(f.split());
    assert_eq!(f.done.iter().map(|d| d.id).collect::<Vec<_>>(), [6]);
}

#[test]
fn a_fight_ours_never_hit_in_is_not_kept() {
    let me = |id| ev(Kind::Actor(actor(id, ActorKind::Self_, Some("me"))));
    let other = |seq, t| hit(seq, t, 2, 9, 5, 10, 0);
    let mut f = Fights::new(20.0);
    // Others fight next to us, and we are hit: shown while it goes on, gone once it is over.
    run(
        &mut f,
        &[
            zone(0.0, 7),
            me(1),
            other(1, 1.0),
            other(2, 2.0),
            hit(3, 2.5, 9, 1, 5, 3, 0),
        ],
    );
    assert_eq!(f.current.hit_count(), 3);
    run(
        &mut f,
        &[
            other(4, 30.0),
            hit(5, 31.0, 1, 9, 5, 10, 0),
            hit(15, 31.5, 1, 9, 5, 10, 0),
        ],
    );
    assert!(f.done.is_empty());
    // We hit in this one: kept.
    run(&mut f, &[other(6, 60.0), other(7, 61.0)]);
    assert_eq!(f.done.iter().map(|d| d.id).collect::<Vec<_>>(), [2]);
    // While which one is ours is not known, what others fought is kept.
    run(
        &mut f,
        &[zone(70.0, 8), other(8, 71.0), other(9, 72.0), zone(80.0, 7)],
    );
    assert_eq!(
        f.done.iter().map(|d| (d.id, d.zone)).collect::<Vec<_>>(),
        [(2, Some(7)), (4, Some(8))]
    );
}

#[test]
fn a_boss_met_after_a_wait_is_a_fight_of_its_own() {
    let npc = |id: u64, key: u32| {
        ev(Kind::Actor(v1::Actor {
            npc: Some(key),
            ..actor(id, ActorKind::Npc, None)
        }))
    };
    let me = ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me"))));
    let mut f = Fights::new(20.0);
    f.bosses.insert(900);
    // On the way: two hits, then the boss first hit 12 s later, while what was fought before still hits us.
    run(
        &mut f,
        &[
            zone(0.0, 7),
            me,
            npc(8, 100),
            npc(9, 900),
            hit(1, 1.0, 1, 8, 5, 10, 0),
            hit(2, 2.0, 1, 8, 5, 10, 0),
            hit(3, 9.0, 8, 1, 5, 3, 0),
        ],
    );
    run(&mut f, &[hit(4, 14.0, 1, 9, 5, 10, 0)]);
    assert_eq!(
        f.done
            .iter()
            .map(|d| (d.id, d.hit_count()))
            .collect::<Vec<_>>(),
        [(1, 3)]
    );
    // Once it was hit, a pause to dodge splits nothing, nor does what comes with it.
    run(
        &mut f,
        &[
            hit(5, 15.0, 9, 1, 5, 3, 0),
            hit(6, 27.0, 1, 9, 5, 10, 0),
            hit(7, 28.0, 1, 8, 5, 10, 0),
            hit(8, 45.0, 1, 9, 5, 10, 0),
        ],
    );
    assert_eq!(
        (f.done.len(), f.current.id, f.current.hit_count()),
        (1, 2, 5)
    );
    // What comes right before a boss (less than the wait) is of its fight.
    run(
        &mut f,
        &[
            zone(50.0, 7),
            ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me")))),
            npc(8, 100),
            npc(9, 900),
        ],
    );
    run(
        &mut f,
        &[
            hit(9, 51.0, 1, 8, 5, 10, 0),
            hit(10, 52.0, 1, 8, 5, 10, 0),
            hit(11, 58.0, 1, 9, 5, 10, 0),
        ],
    );
    assert_eq!(
        (f.done.len(), f.current.id, f.current.hit_count()),
        (2, 3, 3)
    );
}

#[test]
fn a_boss_killed_ends_its_fight() {
    let npc = |id: u64, key: u32| {
        ev(Kind::Actor(v1::Actor {
            npc: Some(key),
            ..actor(id, ActorKind::Npc, None)
        }))
    };
    let me = ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me"))));
    let killed = 1u64 << v1::HitMark::Killed as u64;
    let mut f = Fights::new(20.0);
    f.bosses.extend([900, 901]);
    f.field_bosses.insert(900);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            me,
            npc(8, 900),
            npc(9, 901),
            npc(10, 900),
            npc(11, 100),
            npc(12, 901),
        ],
    );
    // Another boss dies and one more of its kind is fought (not of a field: things of one fight), then the field
    // boss: one fight. What is left after it died is still of its fight.
    run(
        &mut f,
        &[
            hit(1, 1.0, 1, 9, 5, 10, 0),
            hit(2, 2.0, 1, 9, 5, 10, killed),
            hit(8, 2.5, 1, 12, 5, 10, 0),
            hit(3, 3.0, 1, 8, 5, 10, 0),
            hit(4, 4.0, 1, 8, 5, 10, killed),
            hit(13, 4.0, 1, 8, 5, 10, 0),
            hit(5, 5.0, 1, 11, 5, 10, 0),
        ],
    );
    assert!(f.done.is_empty());
    // The next of its kind, met right away: a new fight.
    run(
        &mut f,
        &[hit(6, 9.0, 1, 10, 5, 10, 0), hit(7, 10.0, 1, 10, 5, 10, 0)],
    );
    assert_eq!(
        (
            f.done
                .iter()
                .map(|d| (d.id, d.hit_count()))
                .collect::<Vec<_>>(),
            f.current.hit_count()
        ),
        (vec![(1, 7)], 2)
    );
}

#[test]
fn in_a_zone_not_known_the_one_told_as_ours_is_not_counted_on() {
    let me = ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me"))));
    let mut f = Fights::new(20.0);
    // The zone's start was not seen: who is told as ours may be of the zone before, and a fight it is not in
    // may well be ours.
    run(
        &mut f,
        &[
            zone(0.0, 0),
            me,
            hit(1, 1.0, 5, 9, 5, 10, 0),
            hit(2, 2.0, 5, 9, 5, 10, 0),
            zone(10.0, 7),
        ],
    );
    assert_eq!(
        f.done.iter().map(|d| (d.id, d.zone)).collect::<Vec<_>>(),
        [(1, None)]
    );
}

#[test]
fn a_fight_not_worth_keeping_is_dropped_when_its_idle_time_is_up() {
    let me = ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me"))));
    let other = |seq, t| hit(seq, t, 2, 9, 5, 10, 0);
    let mut f = Fights::new(20.0);
    f.set_recording(true);
    run(
        &mut f,
        &[
            zone(0.0, 7),
            me,
            other(1, 1.0),
            other(2, 2.0),
            hit(3, 3.0, 1, 9, 5, 10, 0),
        ],
    );
    // Not over yet.
    assert!(!f.close_idle(22.0));
    assert!(!f.current.is_empty());
    // Over, and ours was one hit: dropped, its record too.
    assert!(f.close_idle(24.0));
    assert!(f.current.is_empty() && f.done.is_empty());
    assert!(
        f.take_records()
            .iter()
            .any(|o| matches!(o, record::Out::Discard { .. }))
    );
    assert!(!f.close_idle(100.0));
    // A fight worth keeping stays as the current one, until the next hit or zone.
    run(
        &mut f,
        &[hit(4, 30.0, 1, 9, 5, 10, 0), hit(5, 31.0, 1, 9, 5, 10, 0)],
    );
    assert!(!f.close_idle(100.0));
    assert_eq!(f.current.hit_count(), 2);
    run(&mut f, &[hit(6, 200.0, 1, 9, 5, 10, 0)]);
    assert_eq!(f.done.len(), 1);
}

#[test]
fn our_name_told_later_drops_the_fights_kept_while_we_were_not_known() {
    let named = |id, n| ev(Kind::Actor(actor(id, ActorKind::Player, Some(n))));
    let mut f = Fights::new(20.0);
    f.set_recording(true);
    let hits = |from: u64, t: f64, src| {
        [
            hit(from, t, src, 9, 5, 10, 0),
            hit(from + 1, t + 1.0, src, 9, 5, 10, 0),
            hit(from + 2, t + 2.0, src, 9, 5, 10, 0),
        ]
    };
    // Which one is ours is not known: a fight of another player (named), one of an unnamed one, and one of ours.
    run(&mut f, &[zone(0.0, 7), named(2, "other"), named(3, "me")]);
    run(&mut f, &hits(1, 1.0, 2));
    run(&mut f, &[zone(10.0, 7)]);
    run(&mut f, &hits(10, 11.0, 4));
    run(&mut f, &[zone(20.0, 7), named(3, "me")]);
    run(&mut f, &hits(20, 21.0, 3));
    run(&mut f, &[zone(30.0, 7)]);
    assert_eq!(f.done.iter().map(|d| d.id).collect::<Vec<_>>(), [1, 2, 3]);
    f.take_records();
    run(
        &mut f,
        &[ev(Kind::SelfNamed(v1::SelfNamed {
            t: 31.0,
            name: "me".into(),
            job: None,
        }))],
    );
    // Only the one of the other, named player is dropped; the unnamed one may be ours.
    assert_eq!(f.done.iter().map(|d| d.id).collect::<Vec<_>>(), [2, 3]);
    let outs = f.take_records();
    assert_eq!(outs, [record::Out::Discard { id: 1 }]);
}

#[test]
fn breaks_and_skill_uses_past_what_a_fight_keeps_are_counted_and_follow_a_new_id() {
    use crate::fight::{MAX_BREAKS, MAX_CASTS};
    let mut f = Fights::new(1e6);
    // Hits on broken 9, each more than BREAK_GAP after the one before: a break each.
    let evs: Vec<_> = (0..MAX_BREAKS + 3)
        .map(|i| hit(i as u64 + 1, i as f64 * 4.0, 1, 9, 5, 1, 2))
        .collect();
    run(&mut f, &evs);
    assert_eq!(f.current.breaks.len(), MAX_BREAKS);
    assert_eq!(f.current.breaks_left_out, HashMap::from([(9, 3)]));
    for i in 0..MAX_CASTS + 2 {
        f.current.cast(i as f64, 1, 5);
    }
    f.current.cast(0.0, 2, 5);
    assert_eq!(f.current.casts[&1].len(), MAX_CASTS);
    assert_eq!(f.current.casts_left_out, HashMap::from([(1, 2)]));
    // 1 goes on as 2: its kept uses and 2's one are more than a fight keeps, and what was left out goes along.
    f.current.rename(1, 2);
    f.current.rename(9, 8);
    assert_eq!(f.current.casts[&2].len(), MAX_CASTS);
    assert_eq!(f.current.casts_left_out, HashMap::from([(2, 3)]));
    assert_eq!(f.current.breaks_left_out, HashMap::from([(8, 3)]));
}

#[test]
fn the_fights_waiting_for_our_name_are_only_those_still_kept() {
    let mut f = Fights::new(20.0);
    f.keep = 2;
    // Ours, with no name yet, in each of four fights (a zone change closes each).
    for i in 0..4u64 {
        let t = i as f64 * 10.0;
        run(
            &mut f,
            &[
                zone(t, 7 + i as u32),
                ev(Kind::Actor(actor(i + 1, ActorKind::Self_, None))),
                hit(i * 10 + 1, t + 1.0, i + 1, 9, 5, 5, 0),
                hit(i * 10 + 2, t + 2.0, i + 1, 9, 5, 5, 0),
            ],
        );
    }
    run(&mut f, &[zone(50.0, 20)]);
    let kept: Vec<u32> = f.done.iter().map(|d| d.id).collect();
    assert_eq!(kept.len(), 2);
    assert_eq!(f.unnamed, kept);
    // Which one is ours not known at all: each fight kept to be judged once it is.
    let mut f = Fights::new(20.0);
    f.keep = 2;
    for i in 0..4u64 {
        let t = i as f64 * 100.0;
        run(
            &mut f,
            &[
                hit(i * 10 + 1, t + 1.0, 2, 9, 5, 5, 0),
                hit(i * 10 + 2, t + 2.0, 2, 9, 5, 5, 0),
            ],
        );
    }
    f.split();
    let kept: Vec<u32> = f.done.iter().map(|d| d.id).collect();
    assert_eq!(kept.len(), 2);
    assert_eq!(f.unjudged, kept);
}

#[test]
fn a_hit_is_kept_under_the_skill_of_where_its_damage_comes_from() {
    use v1::hit_source::Of;
    let of = |o: Of| skill_of(Some(&v1::HitSource { of: Some(o) }));
    assert_eq!(of(Of::Skill(5)), 5);
    assert_eq!(of(Of::Effect(5)), EFFECT_SKILL | 5);
    assert_eq!(of(Of::Extra(v1::ExtraDamage {})), EXTRA_SKILL);
    assert_eq!(skill_of(Some(&v1::HitSource { of: None })), 0);
    assert_eq!(skill_of(None), 0);
    // The other way (tests' hits): each back to where it came from.
    for skill in [5, EFFECT_SKILL | 5, EXTRA_SKILL] {
        assert_eq!(skill_of(source_of(skill).as_ref()), skill);
    }
    assert_eq!(
        source_of(EFFECT_SKILL | 5).and_then(|s| s.of),
        Some(Of::Effect(5))
    );
    assert_eq!(source_of(0), None);
}

#[test]
fn a_core_reset_closes_the_fight_and_forgets_who_is_who_but_not_the_grades() {
    let mut f = Fights::new(20.0);
    run(
        &mut f,
        &[
            zone(0.0, 8),
            ev(Kind::Actor(actor(1, ActorKind::Self_, Some("me")))),
            ev(Kind::SkillGrades(v1::SkillGrades {
                grades: [(5, 3)].into(),
            })),
            hit(1, 1.0, 1, 9, 5, 10, 0),
            hit(2, 1.5, 1, 9, 5, 10, 0),
        ],
    );
    let id = f.current.id;
    let c = f.event(&ev(Kind::CoreReset(v1::CoreReset {
        t: 2.0,
        error: "x".into(),
    })));
    assert!(c.closed && c.updated);
    assert_eq!(f.done.last().map(|d| d.id), Some(id));
    assert_eq!((f.zone, f.current.zone), (None, None));
    assert!(f.roster.self_ids.is_empty() && f.roster.names.is_empty());
    assert_eq!(f.roster.grades, [(5, 3)].into());
    // Nothing going on: nothing to close.
    let c = f.event(&ev(Kind::CoreReset(v1::CoreReset::default())));
    assert!(!c.closed);
}
