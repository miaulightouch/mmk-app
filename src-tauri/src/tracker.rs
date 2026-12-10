//! What capturing tracks: the fights made of the core's facts ([mmk_meter::Fights]), with extensions in
//! between.
//!
//! [`Tracker::connect`] and [`Tracker::apply`] are the one way the core's output becomes fights and saved
//! records: live capture (engine.rs), a history made again from captures (rebuild.rs) and the history tests all
//! go through them, so a history made again is what live would have saved.

use crate::history::{History, Pending};
use crate::mmk_core::Core;
use mmk_ext::host::Published;
use mmk_meter::Fights;
use mmk_proto::v1::{self, event::Kind, request};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// What handling a message changed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Change {
    /// Numbers of the fight going on.
    pub updated: bool,
    /// A fight closed.
    pub closed: bool,
    /// Where we are or who is who (worth saving for the next run).
    pub world: bool,
    /// Our characters' missions (worth saving and showing).
    pub progress: bool,
    /// Lines said in the guild channel, new to the log.
    pub chat: bool,
    /// Our character as the character page shows it.
    pub character: bool,
    /// What the minimap shows.
    pub map: bool,
}

impl Change {
    fn add(&mut self, e: &v1::Event, c: mmk_meter::Change) {
        self.updated |= c.updated;
        self.closed |= c.closed;
        self.world |= matches!(
            e.kind,
            Some(
                Kind::Zone(_)
                    | Kind::Actor(_)
                    | Kind::IdChanged(_)
                    | Kind::SelfNamed(_)
                    | Kind::CoreReset(_)
            )
        );
    }
}

/// What the core sent besides facts.
#[derive(Debug, Default)]
pub struct News {
    /// How it goes, the latest.
    pub status: Option<v1::Status>,
    /// Captured packets, to record (`SetOptions.tap`).
    pub raw: Vec<v1::RawPacket>,
    /// Capturing ended with this error.
    pub ended: Option<String>,
}

/// What [`Tracker::apply`] changed, and what it leaves to save once the tracker is unlocked ([`Applied::save`]).
#[derive(Default)]
pub struct Applied {
    pub change: Change,
    /// Packet time of the last facts.
    pub last_t: Option<f64>,
    /// Our characters' missions, when they changed.
    pub progress: Option<crate::progress::Progress>,
    /// Whether `progress` may be written (the file it was read from could be opened).
    pub progress_writable: bool,
    /// Guild channel lines new to the log (to keep and show).
    pub chat: Vec<crate::chat::Fresh>,
    /// Our character, when what is shown of it changed.
    pub character: Option<crate::character::Character>,
    /// The minimap's view, when it changed.
    pub map: Option<crate::map::MapView>,
    /// What extensions' backends published, for the UI.
    pub published: Vec<Published>,
    pending: Option<Pending>,
    named: Vec<(u32, String, Option<u32>)>,
}

impl Applied {
    /// The saved fights changed (one closed, or ours was named).
    pub fn history_changed(&self) -> bool {
        self.change.closed || !self.named.is_empty()
    }

    /// Write what the facts closed or named to `history` (its own thread does the writing).
    pub fn save(&mut self, history: &History) {
        if let Some(p) = self.pending.take() {
            history.record(p);
        }
        let named = std::mem::take(&mut self.named);
        if !named.is_empty() {
            history.name_self(named);
        }
    }
}

pub struct Tracker {
    /// Extensions (ext.rs): those that rewrite facts get them before the app counts them; the others after. Both
    /// get the game messages they asked for.
    pub ext: mmk_ext::host::Host,
    pub fights: Fights,
    /// Our characters' daily and weekly missions.
    pub progress: crate::progress::Book,
    /// The guild channel's lines heard.
    pub chat: crate::chat::ChatBook,
    /// Our character now.
    pub character: crate::character::Book,
    /// Where we and our party are.
    pub map: crate::map::Book,
    /// Whose game it is, as the core last told (character key, realm), until taken (`take_identity`). Not given to
    /// extensions, nor kept in fights.
    identity: Option<(u64, u32)>,
}

impl Tracker {
    pub fn new(idle: f64) -> Self {
        Self {
            fights: Fights::new(idle),
            progress: Default::default(),
            chat: Default::default(),
            character: Default::default(),
            map: Default::default(),
            ext: mmk_ext::host::Host::none(),
            identity: None,
        }
    }

    /// Whose game it is, if the core told it since last asked: (character key, realm).
    pub fn take_identity(&mut self) -> Option<(u64, u32)> {
        self.identity.take()
    }

    /// What the core read from one game message (or of a connection already open): extensions' middleware gets
    /// it first (with the message itself, if one asked for its kind), then it is counted.
    pub fn events(&mut self, b: v1::Events) -> Change {
        let mut evs = b.events;
        // Whose game it is is the app's alone: the profile follows it, and our missions are kept by it; not given to
        // extensions nor counted in fights.
        let mut told = false;
        evs.retain(|e| match &e.kind {
            Some(Kind::SelfIdentity(s)) => {
                self.identity = Some((s.character_id, s.realm));
                told |= self.progress.event(e);
                false
            }
            _ => true,
        });
        let raw = b.message.as_ref().map(|m| {
            (
                m.t,
                m.flow.clone().unwrap_or_default(),
                m.kind,
                m.body.as_deref(),
            )
        });
        self.ext.process(raw, &mut evs);
        let mut c = self.count(&mut evs);
        c.progress |= told;
        c
    }

    /// Have `dec` send its facts to the returned receiver, extensions' preprocessors rewriting the game messages
    /// they asked for on its call back (while it holds its own lock: nothing calls the core while holding the
    /// tracker's), and the messages middleware asked for coming with their facts. `tap`: the captured packets too.
    pub fn connect(
        this: &Arc<Mutex<Tracker>>,
        dec: &Core,
        tap: bool,
    ) -> Result<Receiver<v1::Events>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        dec.set_sink(Some(tx));
        let options = Self::options(this, tap);
        let rewrite = options.rewrite.clone();
        if !rewrite.is_empty() {
            let tracker = this.clone();
            dec.set_rewriter(Some(Box::new(move |m: v1::GameMessage| {
                let flow = m.flow.unwrap_or_default();
                let out = tracker.lock().ext.rewrite_message(
                    m.t,
                    flow.clone(),
                    m.kind,
                    m.body.as_deref(),
                );
                Some(
                    out.into_iter()
                        .map(|(kind, body)| v1::GameMessage {
                            flow: Some(flow.clone()),
                            kind,
                            body: Some(body),
                            t: m.t,
                        })
                        .collect(),
                )
            })));
        } else {
            dec.set_rewriter(None);
        }
        dec.ask(request::Kind::SetOptions(options))?;
        Ok(rx)
    }

    /// What the core is asked to hand over: the raw packets too when `tap` (a recording), and the messages the
    /// extensions rewrite or read raw.
    pub fn options(this: &Arc<Mutex<Tracker>>, tap: bool) -> v1::SetOptions {
        let t = this.lock();
        v1::SetOptions {
            tap,
            rewrite: t.ext.rewritten_kinds(),
            raw: t.ext.raw_kinds(),
        }
    }

    /// Undo [`Tracker::connect`].
    pub fn disconnect(dec: &Core) {
        dec.set_sink(None);
        dec.set_rewriter(None);
    }

    /// What the core sent, in order: its facts counted, the records of the fights they open, grow or close
    /// made ready to save, and its other news set aside.
    pub fn apply(
        &mut self,
        batches: impl IntoIterator<Item = v1::Events>,
        news: &mut News,
    ) -> Applied {
        self.apply_at(batches, news, None)
    }

    /// [`Tracker::apply`], and with `now` (live only: the clock of the packets' times) the fight going on closes
    /// once it was idle that long, as it would when the next hit came.
    pub fn apply_at(
        &mut self,
        batches: impl IntoIterator<Item = v1::Events>,
        news: &mut News,
        now: Option<f64>,
    ) -> Applied {
        let mut a = Applied::default();
        let mut progress = false;
        let mut character = false;
        let mut map = false;
        for mut b in batches {
            b.events.retain_mut(|e| match &mut e.kind {
                Some(Kind::Status(s)) => {
                    news.status = Some(std::mem::take(s));
                    false
                }
                Some(Kind::RawPacket(p)) => {
                    news.raw.push(std::mem::take(p));
                    false
                }
                Some(Kind::CaptureEnded(c)) => {
                    news.ended = Some(std::mem::take(&mut c.error));
                    false
                }
                Some(Kind::CoreReset(r)) => {
                    // Kept for the meter and the minimap: each forgets who is who.
                    crate::log::warn(format_args!("core: started over: {}", r.error));
                    true
                }
                _ => true,
            });
            if b.events.is_empty() && b.message.is_none() {
                continue;
            }
            a.last_t = Some(b.t);
            let c = self.events(b);
            a.change.updated |= c.updated;
            a.change.closed |= c.closed;
            a.change.world |= c.world;
            progress |= c.progress;
            character |= c.character;
            map |= c.map;
        }
        if let Some(now) = now {
            a.change.closed |= self.fights.close_idle(now);
        }
        a.change.progress = progress;
        a.change.character = character;
        a.map = map.then(|| self.map.view());
        a.character = character.then(|| self.character.now.clone());
        a.progress = progress.then(|| self.progress.progress.clone());
        a.progress_writable = self.progress.writable();
        a.chat = self.chat.take_new();
        a.named = self.fights.take_named();
        let outs = self.fights.take_records();
        a.pending = (!outs.is_empty()).then(|| History::pending(outs, &self.fights));
        a.published = self.ext.flush();
        a
    }

    /// As the app starts anew (rebuild.rs): the fight going on closes, and who is who is not known until told
    /// again. What it closed is to be saved.
    pub fn restart(&mut self) -> Applied {
        self.fights.restart();
        let outs = self.fights.take_records();
        Applied {
            pending: (!outs.is_empty()).then(|| History::pending(outs, &self.fights)),
            ..Default::default()
        }
    }

    /// The end of capturing for good (rebuild.rs): the fight going on closes, to be saved.
    pub fn finish(&mut self) -> Applied {
        self.fights.split();
        let outs = self.fights.take_records();
        Applied {
            pending: (!outs.is_empty()).then(|| History::pending(outs, &self.fights)),
            ..Default::default()
        }
    }

    /// The game's tables came: which zones are open-world fields (not counted unless `record_fields`), which are the
    /// fields' boss maps (always counted; split as fields are, see `Fights::keeps_going`), and which
    /// monsters are bosses (a fight starts anew at one, see `Fights::bosses`). Live
    /// (game.rs) and rebuild.rs both go through here, so a history made again from captures leaves out the
    /// fights live leaves out.
    pub fn use_game(&mut self, g: &v1::GameData) {
        self.fights.fields = g.field_zones.iter().copied().collect();
        self.fights.field_boss_zones = g.field_boss_zones.iter().copied().collect();
        self.fights.bosses = g.boss_monsters.iter().copied().collect();
        self.fights.field_bosses = g.field_boss_monsters.iter().copied().collect();
    }

    /// Facts made by hand (tests), counted as the core's.
    #[cfg(test)]
    pub fn facts(&mut self, evs: Vec<v1::Event>) -> Change {
        self.events(v1::Events {
            t: 0.0,
            events: evs,
            message: None,
        })
    }

    fn count(&mut self, evs: &mut Vec<v1::Event>) -> Change {
        let mut c = Change::default();
        for e in evs.drain(..) {
            let x = self.fights.event(&e);
            c.add(&e, x);
            c.progress |= self.progress.event(&e);
            c.chat |= self.chat.event(&e);
            c.character |= self.character.event(&e);
            c.map |= self.map.event(&e);
            self.ext.event(&e);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_missions_are_kept_by_the_key_the_core_tells_though_it_is_not_counted() {
        let mut tr = Tracker::new(10.0);
        let ev = |k| v1::Event { kind: Some(k) };
        let c = tr.facts(vec![
            ev(Kind::SelfIdentity(v1::SelfIdentity {
                t: 0.0,
                character_id: 10,
                realm: 1,
            })),
            ev(Kind::Missions(v1::Missions {
                t: 5.0,
                snapshot: true,
                daily: vec![v1::Mission {
                    key: 7,
                    count: 1,
                    rewarded: false,
                }],
                ..Default::default()
            })),
        ]);
        assert!(c.progress);
        assert_eq!(tr.take_identity(), Some((10, 1)));
        let p = &tr.progress.progress.characters;
        assert_eq!((p.len(), p[0].id.as_str()), (1, "10"));
    }

    fn zone(t: f64, zone: u32) -> v1::Event {
        v1::Event {
            kind: Some(Kind::Zone(v1::Zone { t, zone })),
        }
    }

    fn hit(seq: u64, t: f64) -> v1::Event {
        v1::Event {
            kind: Some(Kind::Hit(v1::Hit {
                seq,
                t,
                src: 1,
                dst: 9,
                source: Some(v1::HitSource {
                    of: Some(v1::hit_source::Of::Skill(5)),
                }),
                amount: 10,
                ..Default::default()
            })),
        }
    }

    #[test]
    fn the_games_field_zones_are_left_out_unless_recorded() {
        let game = v1::GameData {
            field_zones: vec![7],
            ..Default::default()
        };
        let mut t = Tracker::new(20.0);
        t.use_game(&game);
        t.facts(vec![zone(0.0, 7), hit(1, 1.0)]);
        assert!(t.fights.current.is_empty());
        t.facts(vec![zone(2.0, 8), hit(2, 3.0)]);
        assert_eq!(t.fights.current.total(), 10);

        let mut t = Tracker::new(20.0);
        t.use_game(&game);
        t.fights.record_fields = true;
        t.facts(vec![zone(0.0, 7), hit(1, 1.0)]);
        assert_eq!(t.fights.current.total(), 10);
    }

    #[test]
    fn a_core_reset_reaches_the_meter() {
        let mut t = Tracker::new(20.0);
        let mut news = News::default();
        let reset = v1::Event {
            kind: Some(Kind::CoreReset(v1::CoreReset {
                t: 3.0,
                error: "x".into(),
            })),
        };
        let a = t.apply(
            [v1::Events {
                t: 3.0,
                events: vec![zone(0.0, 8), hit(1, 1.0), hit(2, 2.0), reset],
                message: None,
            }],
            &mut news,
        );
        assert!(a.change.closed && a.change.world);
        assert_eq!(t.fights.zone, None);
        // Alone in its batch: who is who changed all the same (worth saving).
        let reset = v1::Event {
            kind: Some(Kind::CoreReset(v1::CoreReset::default())),
        };
        let a = t.apply(
            [v1::Events {
                t: 4.0,
                events: vec![reset],
                message: None,
            }],
            &mut news,
        );
        assert!(a.change.world);
    }

    #[test]
    fn the_games_field_boss_maps_are_counted_and_split_as_fields_are() {
        let game = v1::GameData {
            field_zones: vec![7],
            field_boss_zones: vec![9],
            ..Default::default()
        };
        let mut t = Tracker::new(20.0);
        t.use_game(&game);
        assert!(!t.fights.record_fields);
        let by = |seq, t, src| {
            let mut e = hit(seq, t);
            if let Some(Kind::Hit(h)) = &mut e.kind {
                h.src = src;
            }
            e
        };
        let me = v1::Event {
            kind: Some(Kind::Actor(v1::Actor {
                id: 1,
                kind: v1::ActorKind::Self_ as i32,
                ..Default::default()
            })),
        };
        // Counted with the setting off; another player's hit 14 s after our last does not keep the fight going, so
        // ours 29 s after it starts a new one.
        t.facts(vec![zone(0.0, 9), me, by(1, 1.0, 1), by(2, 2.0, 1)]);
        assert_eq!(t.fights.current.total(), 20);
        t.facts(vec![by(3, 16.0, 2), by(4, 31.0, 1), by(5, 32.0, 1)]);
        assert_eq!(t.fights.current.start, Some(31.0));
    }
}
