//! One stream of meter updates: the window's, or web clients' (src-tauri/src/web.rs). The first of a
//! fight or of a chart resolution goes whole, and every `FULL_EVERY`th; the rest carry the end of the
//! timelines. What a tail leaves out must be as in the update before: whatever changed before the tail goes
//! whole. The receiving end is the UI's src/lib/tail.ts; src/lib/__tests__/replay.test.ts plays recorded
//! views through this (replay/feed.rs) into it.

use crate::view::MeterView;
use serde::Serialize;
use std::collections::HashMap;

/// Seconds of each timeline a tail carries.
pub const TAIL_SECS: f64 = 3.0;
/// Every this many updates, the whole view goes.
pub const FULL_EVERY: u32 = 40;

/// Damage and (hits, critical hits) per point.
type Lines = (Vec<u64>, Vec<(u32, u32)>);

/// An actor as the last update had it.
type Sent = (Lines, Vec<(f64, u32)>);

#[derive(Default)]
pub struct Feed {
    /// Fight and chart resolution of the last update.
    of: Option<(u32, f64)>,
    sent: u32,
    /// Number of the last update.
    seq: u64,
    /// The timelines of the last update, and of its actors that had one (with their skill uses).
    lines: Lines,
    actors: HashMap<u64, Sent>,
}

/// An update: a view, whole or cut to a tail.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Packed {
    #[serde(flatten)]
    pub view: MeterView,
    /// Index of the first timeline point sent; none in a whole view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tail_from: Option<usize>,
    /// In a tail, the actors sent whole; the others carry their timelines from `tail_from` on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whole_actors: Option<Vec<u64>>,
    /// Number of the update in its stream, from 1.
    pub seq: u64,
}

impl Feed {
    /// `v` as the next update of the stream.
    pub fn pack(&mut self, mut v: MeterView) -> Packed {
        // From the last `TAIL_SECS`, and never past the last point of the update before: hits land on
        // that point and the ones after it, so a receiver that has the update before misses nothing.
        let from = tail_start(&v).min(self.lines.0.len().saturating_sub(1));
        let whole = self.of != Some((v.id, v.step))
            || self.sent.is_multiple_of(FULL_EVERY)
            // Changed before the tail (who is on our side can change after the fact).
            || !kept(&self.lines.0, &v.timeline, from)
            || !kept(&self.lines.1, &v.hit_timeline, from);
        let tail_from = (!whole).then_some(from);
        self.of = Some((v.id, v.step));
        self.sent = if whole { 1 } else { self.sent.wrapping_add(1) };
        self.seq += 1;
        self.lines = (v.timeline.clone(), v.hit_timeline.clone());
        let before = std::mem::replace(
            &mut self.actors,
            v.actors
                .iter()
                .filter(|a| !a.timeline.is_empty())
                .map(|a| {
                    (
                        a.id,
                        (
                            (a.timeline.clone(), a.hit_timeline.clone()),
                            a.casts.clone(),
                        ),
                    )
                })
                .collect(),
        );
        let whole_actors = tail_from.map(|from| cut(&mut v, from, &before));
        Packed {
            view: v,
            tail_from,
            whole_actors,
            seq: self.seq,
        }
    }

    /// Number of the last update (0: none yet).
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The next update goes whole; numbers go on from where they were, so a view fetched before it
    /// still joins.
    pub fn start_over(&mut self) {
        *self = Feed {
            seq: self.seq,
            ..Feed::default()
        };
    }
}

/// Whether `new`, cut at `from`, joins onto `old` to make itself: it only grew, and before `from` it
/// is `old` followed by empty points.
fn kept<T: PartialEq + Default>(old: &[T], new: &[T], from: usize) -> bool {
    let n = old.len().min(from);
    new.len() >= old.len()
        && new[..n] == old[..n]
        && new[n..from.min(new.len())]
            .iter()
            .all(|x| *x == T::default())
}

/// First point of the last `TAIL_SECS` of the timelines.
fn tail_start(v: &MeterView) -> usize {
    v.timeline
        .len()
        .saturating_sub((TAIL_SECS / v.step.max(0.01)).ceil() as usize)
}

/// Keep only the timelines from point `from` on (and the skill uses from then), but whole those of
/// actors without a timeline, and of those whose timeline or skill uses before the cut are not the
/// ones in `before` (the update before's); returns the actors kept whole.
fn cut(v: &mut MeterView, from: usize, before: &HashMap<u64, Sent>) -> Vec<u64> {
    let at = from as f64 * v.step;
    fn keep<T>(a: &mut Vec<T>, from: usize) {
        a.drain(..from.min(a.len()));
    }
    keep(&mut v.timeline, from);
    keep(&mut v.hit_timeline, from);
    let mut whole = vec![];
    for a in v.actors.iter_mut() {
        let early = |c: &&(f64, u32)| c.0 < at;
        let joins = before.get(&a.id).is_some_and(|((tl, hits), casts)| {
            kept(tl, &a.timeline, from)
                && kept(hits, &a.hit_timeline, from)
                && casts.iter().filter(early).eq(a.casts.iter().filter(early))
        });
        if a.timeline.is_empty() || !joins {
            whole.push(a.id);
            continue;
        }
        keep(&mut a.timeline, from);
        keep(&mut a.hit_timeline, from);
        a.casts.retain(|c| c.0 >= at);
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(id: u32, step: f64, points: u64) -> MeterView {
        let tl: Vec<u64> = (1..=points).collect();
        let hits: Vec<(u32, u32)> = (1..=points).map(|i| (i as u32, 0)).collect();
        // Apart from the view's own: the macro stops at the depth of one literal this size.
        let actor = serde_json::json!({
            "id": 7, "name": null, "kind": "player", "job": null, "npc": null, "companion": null, "pet": null,
            "total": 0, "hits": 0, "crits": 0, "powerful": 0, "rapid": 0, "double": 0, "maxHit": 0,
            "dps": 0.0, "share": 1.0, "active": 0.0,
            "skills": [], "targets": [], "timeline": tl, "hitTimeline": hits,
            "casts": [[0.5, 1], [1.9, 2], [2.0, 3], [4.5, 4]],
            "skillsLeftOut": 0, "targetsLeftOut": 0, "castsLeftOut": 0,
        });
        serde_json::from_value(serde_json::json!({
            "id": id, "start": 0.0, "duration": points as f64 * step, "total": 0, "hits": 0, "crits": 0,
            "dps": 0.0, "actorCount": 1, "step": step, "timeline": tl, "hitTimeline": hits, "zone": null,
            "breaks": [], "breaksLeftOut": 0, "personalOnly": false,
            "actors": [actor],
        }))
        .unwrap()
    }

    #[test]
    fn whole_views_start_a_fight_and_a_resolution_and_come_every_full_every() {
        let mut f = Feed::default();
        let whole = |u: &Packed| u.tail_from.is_none();
        assert!(whole(&f.pack(view(1, 0.5, 10))));
        for _ in 1..FULL_EVERY {
            assert!(!whole(&f.pack(view(1, 0.5, 10))));
        }
        assert!(whole(&f.pack(view(1, 0.5, 10))));
        assert!(!whole(&f.pack(view(1, 0.5, 10))));
        assert!(whole(&f.pack(view(2, 0.5, 10))), "a new fight");
        assert!(!whole(&f.pack(view(2, 0.5, 10))));
        assert!(whole(&f.pack(view(2, 0.1, 10))), "a new chart resolution");
    }

    #[test]
    fn updates_are_numbered() {
        let mut f = Feed::default();
        let seqs: Vec<u64> = (0..3).map(|_| f.pack(view(1, 0.5, 10)).seq).collect();
        assert_eq!(seqs, vec![1, 2, 3]);
        let json = serde_json::to_value(f.pack(view(1, 0.5, 10))).unwrap();
        assert_eq!(json["seq"], 4);
        assert_eq!(json["tailFrom"], 4);
        let mut g = Feed::default();
        let json = serde_json::to_value(g.pack(view(1, 0.5, 10))).unwrap();
        assert!(
            json.get("tailFrom").is_none(),
            "a whole view has no tailFrom"
        );
    }

    #[test]
    fn a_tail_keeps_the_last_tail_secs() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // 0.5 s a point: the last 6 of 10 points, from point 4 (2.0 s) on.
        let u = f.pack(view(1, 0.5, 10));
        assert_eq!(u.tail_from, Some(4));
        assert_eq!(u.view.timeline, vec![5, 6, 7, 8, 9, 10]);
        assert_eq!(u.view.hit_timeline.len(), 6);
        let a = &u.view.actors[0];
        assert_eq!(a.timeline, vec![5, 6, 7, 8, 9, 10]);
        assert_eq!(a.hit_timeline.len(), 6);
        assert_eq!(a.casts, vec![(2.0, 3), (4.5, 4)]);
    }

    #[test]
    fn a_tail_reaches_back_to_the_last_point_of_the_update_before() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // 20 points later: the last 6 would start at 24, but the update before ended at point 9.
        let u = f.pack(view(1, 0.5, 30));
        assert_eq!(u.tail_from, Some(9));
        assert_eq!(u.view.timeline.len(), 21);
    }

    #[test]
    fn a_tail_of_a_short_fight_is_all_of_it() {
        let mut f = Feed::default();
        f.pack(view(1, 1.0, 2));
        let u = f.pack(view(1, 1.0, 2));
        assert_eq!(u.tail_from, Some(0));
        assert_eq!(u.view.timeline, vec![1, 2]);
        assert_eq!(u.view.actors[0].casts.len(), 4);
    }

    #[test]
    fn actors_without_a_timeline_in_the_update_before_go_whole() {
        let mut f = Feed::default();
        let mut first = view(1, 0.5, 10);
        first.actors[0].timeline.clear();
        f.pack(first);
        let mut v = view(1, 0.5, 10);
        let mut new = v.actors[0].clone();
        new.id = 8;
        v.actors.push(new);
        let u = f.pack(v);
        assert_eq!(u.tail_from, Some(4));
        // Actor 7 had none before (left out of those with timelines); actor 8 is new.
        for a in &u.view.actors {
            assert_eq!(a.timeline.len(), 10, "actor {}", a.id);
            assert_eq!(a.casts.len(), 4, "actor {}", a.id);
        }
        // The update after that cuts both.
        let mut v = view(1, 0.5, 10);
        let mut new = v.actors[0].clone();
        new.id = 8;
        v.actors.push(new);
        assert!(f.pack(v).view.actors.iter().all(|a| a.timeline.len() == 6));
    }
    fn whole_ids(u: &Packed) -> Vec<u64> {
        u.whole_actors.clone().unwrap_or_default()
    }

    #[test]
    fn an_actor_that_drops_out_and_comes_back_goes_whole_both_times() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // Left out of those with timelines: sent whole, empty.
        let mut out = view(1, 0.5, 10);
        out.actors[0].timeline.clear();
        out.actors[0].casts.clear();
        let u = f.pack(out);
        assert_eq!(u.tail_from, Some(4));
        assert_eq!(whole_ids(&u), vec![7]);
        assert!(u.view.actors[0].timeline.is_empty());
        // Back again: whole, as the receiver no longer has it.
        let u = f.pack(view(1, 0.5, 12));
        assert_eq!(whole_ids(&u), vec![7]);
        assert_eq!(u.view.actors[0].timeline.len(), 12);
        // Then cut again.
        let u = f.pack(view(1, 0.5, 12));
        assert!(whole_ids(&u).is_empty());
        assert_eq!(u.view.actors[0].timeline.len(), 6);
    }

    #[test]
    fn a_change_before_the_tail_sends_the_view_whole() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // Shorter than before.
        assert!(f.pack(view(1, 0.5, 8)).tail_from.is_none());
        assert!(f.pack(view(1, 0.5, 8)).tail_from.is_some());
        // An early point changed.
        let mut v = view(1, 0.5, 8);
        v.timeline[1] = 0;
        assert!(f.pack(v).tail_from.is_none());
        // Its hits.
        let mut v = view(1, 0.5, 8);
        v.timeline[1] = 0;
        f.pack(v.clone());
        v.hit_timeline[0] = (0, 0);
        assert!(f.pack(v).tail_from.is_none());
    }

    #[test]
    fn an_actor_changed_before_the_tail_goes_whole() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        let mut v = view(1, 0.5, 10);
        v.actors[0].timeline[0] = 99;
        let u = f.pack(v);
        assert_eq!(u.tail_from, Some(4));
        assert_eq!(whole_ids(&u), vec![7]);
        assert_eq!(u.view.actors[0].timeline.len(), 10);
    }

    #[test]
    fn an_actor_whose_skill_uses_before_the_tail_changed_goes_whole() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // A use recorded late, before the cut (at 2.0 s).
        let mut v = view(1, 0.5, 10);
        v.actors[0].casts.insert(1, (1.0, 9));
        let u = f.pack(v);
        assert_eq!(whole_ids(&u), vec![7]);
        assert_eq!(u.view.actors[0].casts.len(), 5);
        // Uses from the cut on only travel with the tail.
        let mut v = view(1, 0.5, 10);
        v.actors[0].casts.insert(1, (1.0, 9));
        v.actors[0].casts.push((4.8, 5));
        let u = f.pack(v);
        assert!(whole_ids(&u).is_empty());
        assert_eq!(u.view.actors[0].casts, vec![(2.0, 3), (4.5, 4), (4.8, 5)]);
    }

    #[test]
    fn an_actor_that_stopped_short_of_the_tail_is_cut() {
        let mut f = Feed::default();
        let mut v = view(1, 0.5, 10);
        v.actors[0].timeline.truncate(3);
        v.actors[0].hit_timeline.truncate(3);
        f.pack(v.clone());
        let u = f.pack(v);
        assert!(whole_ids(&u).is_empty());
        assert!(u.view.actors[0].timeline.is_empty());
        // Hits again later, after empty points: still a tail.
        let mut v = view(1, 0.5, 12);
        for i in 3..11 {
            v.actors[0].timeline[i] = 0;
            v.actors[0].hit_timeline[i] = (0, 0);
        }
        let u = f.pack(v);
        assert!(whole_ids(&u).is_empty());
        // From point 6 on.
        assert_eq!(u.view.actors[0].timeline, vec![0, 0, 0, 0, 0, 12]);
    }
}
