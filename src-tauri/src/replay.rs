//! Saved fights played again, for each viewer on its own: a viewer keeps its own clock and speed and asks
//! for the fight as it stood a number of seconds in. Nothing here touches what is captured live or what
//! other viewers show; a few fights in play are kept, so a viewer going forward continues where it was.
use std::path::Path;

use mmk_meter::view::{self, MeterView, TimelineDetail};
use mmk_meter::{Fights, record};
use mmk_proto::v1::{self, event::Kind};
use parking_lot::Mutex;
use serde::Serialize;

use crate::history::playable;

/// Fights kept in play at once (a few viewers, or one going back and forth).
const KEEP: usize = 4;

/// A saved fight as it stood `at` seconds in.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub struct ReplayFrame {
    pub view: MeterView,
    /// Seconds from the fight's first hit (no further than the end).
    pub at: f64,
    /// Seconds from the fight's first hit to the last change of its numbers. What follows, while the fight
    /// waits to be over, is left out: it shows nothing new (skill uses after the last hit aside).
    pub end: f64,
}

/// A fight in play: tracked up to `pos` of its events.
struct Play {
    id: u32,
    fights: Fights,
    events: Vec<v1::Event>,
    /// Time of each event (one that tells none: that of the one before).
    times: Vec<f64>,
    pos: usize,
    /// Time of the fight's first hit (what comes before is shown from the start).
    t0: f64,
    /// Seconds in at which the fight's numbers are final.
    end: f64,
}

impl Play {
    fn open(id: u32, path: &Path) -> Result<Play, String> {
        let p = playable(path)?;
        let start = || -> Result<Fights, String> {
            let mut f = Fights::new(p.idle);
            f.number_from(p.id);
            for e in record::decode(&p.snapshot)? {
                f.event(&e);
            }
            Ok(f)
        };
        let events = record::decode(&p.events)?;
        let mut last = events.iter().find_map(record::time).unwrap_or(0.0);
        let times: Vec<f64> = events
            .iter()
            .map(|e| {
                last = record::time(e).unwrap_or(last);
                last
            })
            .collect();
        // Played through once on its own to find where the numbers stop changing: after it come hits by
        // others (on us, say), players told of again and skill uses past what the chart shows, none of it shown.
        let mut probe = start()?;
        let shown = |f: &Fights, e: &v1::Event| match &e.kind {
            Some(Kind::Actor(a)) => Some(format!(
                "{:?}",
                (
                    f.roster.names.get(&a.id),
                    f.roster.jobs.get(&a.id),
                    f.roster.self_ids.contains(&a.id)
                )
            )),
            Some(Kind::SelfNamed(_)) => Some(format!(
                "{:?}",
                f.roster
                    .self_ids
                    .iter()
                    .map(|i| f.roster.names.get(i))
                    .collect::<Vec<_>>()
            )),
            Some(Kind::Hit(_) | Kind::HitCorrected(_)) => {
                Some(format!("{:?}", view::shown_numbers(f, &f.current)))
            }
            // What these change is not shown by the replay: each kind listed, so a kind added to the contract is
            // decided here (it does not compile until it is).
            Some(
                Kind::Status(_)
                | Kind::Zone(_)
                | Kind::IdChanged(_)
                | Kind::Cast(_)
                | Kind::Effect(_)
                | Kind::EffectEnd(_)
                | Kind::SkillGrades(_)
                | Kind::RawPacket(_)
                | Kind::Joined(_)
                | Kind::Missions(_)
                | Kind::Records(_)
                | Kind::CaptureEnded(_)
                | Kind::GuildChat(_)
                | Kind::Character(_)
                | Kind::SelfIdentity(_)
                | Kind::Positions(_)
                | Kind::PartyRoster(_)
                | Kind::MapObject(_)
                | Kind::MapObjectGone(_)
                | Kind::PlaceSeen(_)
                | Kind::PositionGone(_)
                | Kind::CoreReset(_),
            ) => None,
            None => unreachable!("record::decode refuses an event with no kind"),
        };
        let mut casts = vec![];
        let last = events
            .iter()
            .zip(&times)
            .filter(|(e, ts)| {
                let before = shown(&probe, e);
                let updated = probe.event(e).updated;
                if updated && matches!(e.kind, Some(Kind::Cast(_))) {
                    casts.push(**ts);
                    return false;
                }
                updated && (before.is_none() || before != shown(&probe, e))
            })
            .last()
            .map(|(_, ts)| *ts);
        let t0 = probe
            .current
            .start
            .or(times.first().copied())
            .unwrap_or(0.0);
        let mut end = last
            .or(times.last().copied())
            .map_or(0.0, |ts| (ts - t0).max(0.0));
        // Skill uses are shown to the tenth of a second, up to our side's last hit.
        let hit = view::shown_numbers(&probe, &probe.current).last_hit;
        let span = (hit - t0).max(1.0);
        if let Some(c) = casts
            .iter()
            .rev()
            .find(|&&ts| ((ts - t0) * 10.0).round() / 10.0 <= span)
        {
            end = end.max(c - t0);
        }
        Ok(Play {
            id,
            fights: start()?,
            events,
            times,
            pos: 0,
            t0,
            end,
        })
    }

    fn at(&self) -> f64 {
        if self.pos == 0 {
            f64::MIN
        } else {
            self.times[self.pos - 1] - self.t0
        }
    }

    fn end(&self) -> f64 {
        self.end
    }

    /// Handle the events up to `at` seconds in.
    fn advance(&mut self, at: f64) {
        let until = self.t0 + at;
        while let Some(e) = self.events.get(self.pos) {
            if self.times[self.pos] > until {
                break;
            }
            self.fights.event(e);
            self.pos += 1;
        }
    }
}

#[derive(Default)]
pub struct Replays {
    /// Most recently used last.
    plays: Mutex<Vec<Play>>,
}

impl Replays {
    /// Run `f` on fight `id` (its record at `path`) tracked up to `at` seconds in. The fight is played on
    /// while the lock is held, so viewers wait for each other; at most [KEEP] fights in play are kept (one
    /// per viewer, for a few viewers).
    fn with<T>(
        &self,
        id: u32,
        path: &Path,
        at: f64,
        f: impl FnOnce(&Play) -> T,
    ) -> Result<T, String> {
        let at = at.max(0.0);
        let mut plays = self.plays.lock();
        // The one nearest before `at` continues (several viewers may play the same fight); with none, the
        // fight starts over.
        let i = plays
            .iter()
            .enumerate()
            .filter(|(_, p)| p.id == id && p.at() <= at)
            .max_by(|a, b| a.1.at().total_cmp(&b.1.at()))
            .map(|(i, _)| i);
        let mut play = match i {
            Some(i) => plays.remove(i),
            None => Play::open(id, path)?,
        };
        // No further than the end, so what is shown is what `at` says (later events show nothing new).
        play.advance(at.min(play.end));
        let out = f(&play);
        plays.push(play);
        if plays.len() > KEEP {
            plays.remove(0);
        }
        Ok(out)
    }

    /// The fight's view `at` seconds in, at `step` seconds per point with `chart` actors' timelines.
    pub fn view(
        &self,
        id: u32,
        path: &Path,
        at: f64,
        step: f64,
        chart: usize,
    ) -> Result<ReplayFrame, String> {
        self.with(id, path, at, |p| ReplayFrame {
            view: view::meter_view(&p.fights, &p.fights.current, step, chart),
            at: at.clamp(0.0, p.end()),
            end: p.end(),
        })
    }

    /// The fight's per-skill timeline `at` seconds in.
    pub fn detail(
        &self,
        id: u32,
        path: &Path,
        at: f64,
        step: f64,
    ) -> Result<TimelineDetail, String> {
        self.with(id, path, at, |p| {
            view::timeline_detail(&p.fights, &p.fights.current, step)
        })
    }

    /// Forget fights `ids` (deleted).
    pub fn forget(&self, ids: &[u32]) {
        self.plays.lock().retain(|p| !ids.contains(&p.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Record files in the folder named by `MMK_TEST_RECORDS` (local files, not in the repository): each
    /// fight played to its end shows what it shows once all of it is played, but for skill uses after its
    /// last hit.
    #[test]
    fn saved_fights_are_final_at_their_end() {
        let Some(dir) = std::env::var_os("MMK_TEST_RECORDS") else {
            return;
        };
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "mmkr"))
            .collect();
        files.sort();
        assert!(!files.is_empty());
        fn json(v: &impl Serialize) -> serde_json::Value {
            serde_json::to_value(v).unwrap()
        }
        for (i, path) in files.iter().enumerate() {
            let p = Play::open(0, path).unwrap();
            let all = p.times.last().map_or(0.0, |ts| ts - p.t0);
            let r = Replays::default();
            let id = i as u32;
            let at = |at: f64| {
                (
                    r.view(id, path, at, 1.0, 6).unwrap(),
                    r.detail(id, path, at, 1.0).unwrap(),
                )
            };
            let (mut a, c) = at(p.end);
            // All of it played.
            let mut q = Play::open(id, path).unwrap();
            q.advance(all + 1.0);
            let (mut b, d) = (
                view::meter_view(&q.fights, &q.fights.current, 1.0, 6),
                view::timeline_detail(&q.fights, &q.fights.current, 1.0),
            );
            for v in [&mut a.view, &mut b] {
                let last = v.duration;
                v.actors
                    .iter_mut()
                    .for_each(|a| a.casts.retain(|c| c.0 <= last));
            }
            // Targets that took as much are in no set order (each play keeps its own maps).
            let even = |v: &MeterView| {
                let mut v = json(v);
                v["actors"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .for_each(|a| {
                        a["targets"]
                            .as_array_mut()
                            .unwrap()
                            .sort_by_key(|t| t.to_string())
                    });
                v
            };
            assert_eq!(even(&a.view), even(&b), "{}", path.display());
            assert_eq!(json(&c), json(&d), "{}", path.display());
            assert_eq!(a.end, p.end);
            eprintln!(
                "{}: end {:.1} of {all:.1}",
                path.file_name().unwrap().to_string_lossy(),
                p.end
            );
        }
    }
}
