//! What capturing tracks: the fights made of the core's facts ([mmk_meter::Fights]), with extensions in
//! between.
//!
//! [`Tracker::connect`] and [`apply`] are the one way the core's output becomes fights and saved
//! records: live capture (engine.rs), a history made again from captures (rebuild.rs) and the history tests all
//! go through them, so a history made again is what live would have saved.

use crate::history::{History, Pending};
use crate::mmk_core::Core;
use mmk_ext::host::{Host, Published};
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
    /// Times the core started over after a fault of its own (`CoreReset`).
    pub core_resets: u64,
}

/// What [`apply`] changed, and what it leaves to save once the tracker is unlocked ([`Applied::save`]).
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
            identity: None,
        }
    }

    /// Whose game it is, if the core told it since last asked: (character key, realm).
    pub fn take_identity(&mut self) -> Option<(u64, u32)> {
        self.identity.take()
    }

    /// Whose game it is, taken out of `evs`: the app's alone (the profile follows it, and our missions are kept by
    /// it), not given to extensions nor counted in fights. True when our missions changed.
    fn identity(&mut self, evs: &mut Vec<v1::Event>) -> bool {
        let mut told = false;
        evs.retain(|e| match &e.kind {
            Some(Kind::SelfIdentity(s)) => {
                self.identity = Some((s.character_id, s.realm));
                told |= self.progress.event(e);
                false
            }
            _ => true,
        });
        told
    }

    /// Have `dec` send its facts to the returned receiver, extensions' preprocessors rewriting the game messages
    /// they asked for on its call back (while it holds its own lock: it takes the extensions' lock only, never the
    /// tracker's), and the messages middleware asked for coming with their facts. `tap`: the captured packets too.
    pub fn connect(
        ext: &Extensions,
        dec: &Core,
        tap: bool,
    ) -> Result<Receiver<v1::Events>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        dec.set_sink(Some(tx));
        let options = Self::options(ext, tap);
        let rewrite = options.rewrite.clone();
        if !rewrite.is_empty() {
            let ext = ext.clone();
            dec.set_rewriter(Some(Box::new(move |m: v1::GameMessage| {
                let flow = m.flow.unwrap_or_default();
                let out = ext
                    .lock()
                    .rewrite_message(m.t, flow.clone(), m.kind, m.body.as_deref());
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
    pub fn options(ext: &Extensions, tap: bool) -> v1::SetOptions {
        let e = ext.lock();
        v1::SetOptions {
            tap,
            rewrite: e.rewritten_kinds(),
            raw: e.raw_kinds(),
        }
    }

    /// Undo [`Tracker::connect`].
    pub fn disconnect(dec: &Core) {
        dec.set_sink(None);
        dec.set_rewriter(None);
    }

    /// What [`apply`] gathers once every batch is counted: the fight going on closed once idle `now` (if given),
    /// and what changed made ready to show and save.
    fn applied(&mut self, a: &mut Applied, now: Option<f64>, map: bool) {
        if let Some(now) = now {
            a.change.closed |= self.fights.close_idle(now);
        }
        a.map = map.then(|| self.map.view());
        a.character = a.change.character.then(|| self.character.now.clone());
        a.progress = a.change.progress.then(|| self.progress.progress.clone());
        a.progress_writable = self.progress.writable();
        a.chat = self.chat.take_new();
        a.named = self.fights.take_named();
        let outs = self.fights.take_records();
        a.pending = (!outs.is_empty()).then(|| History::pending(outs, &self.fights));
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

    /// [`apply`] with no extensions (tests).
    #[cfg(test)]
    pub fn apply(
        &mut self,
        batches: impl IntoIterator<Item = v1::Events>,
        news: &mut News,
    ) -> Applied {
        let t = Mutex::new(std::mem::replace(self, Tracker::new(0.0)));
        let a = apply(&t, &Mutex::new(Host::none()), batches, news);
        *self = t.into_inner();
        a
    }

    /// Facts made by hand (tests), counted as the core's (no extensions).
    #[cfg(test)]
    pub fn facts(&mut self, mut evs: Vec<v1::Event>) -> Change {
        let told = self.identity(&mut evs);
        let (mut c, _) = self.count(evs);
        c.progress |= told;
        c
    }

    /// Count `evs`: what changed, and the facts counted (for the listen hooks, in order).
    fn count(&mut self, evs: Vec<v1::Event>) -> (Change, Vec<v1::Event>) {
        let mut c = Change::default();
        for e in &evs {
            let x = self.fights.event(e);
            c.add(e, x);
            c.progress |= self.progress.event(e);
            c.chat |= self.chat.event(e);
            c.character |= self.character.event(e);
            c.map |= self.map.event(e);
        }
        (c, evs)
    }
}

/// The extensions (ext.rs), behind their own lock: those that rewrite facts get them before the app counts them; the
/// others after. Both get the game messages they asked for. Extension code runs only while this lock is held and
/// the tracker's is not ([`apply`], [`Tracker::connect`], ext.rs's commands), so what waits for the tracker
/// never waits for an extension. Where both are taken, the tracker's is let go first.
pub type Extensions = Arc<Mutex<Host>>;

/// No extensions (yet).
pub fn no_extensions() -> Extensions {
    Arc::new(Mutex::new(Host::none()))
}

/// What [`apply`] asks of the extensions ([`Host`]; the tests' own to see what it asked, and in which order).
pub trait Hooks {
    /// Middleware: one game message (`raw`) and the facts read from it.
    fn process(
        &mut self,
        raw: Option<(f64, v1::Flow, u32, Option<&[u8]>)>,
        evs: &mut Vec<v1::Event>,
    );
    /// A fact counted, for the listen hooks.
    fn event(&mut self, e: &v1::Event);
    /// The listen hooks fed; what was published since the last time.
    fn flush(&mut self) -> Vec<Published>;
}

impl Hooks for Host {
    fn process(
        &mut self,
        raw: Option<(f64, v1::Flow, u32, Option<&[u8]>)>,
        evs: &mut Vec<v1::Event>,
    ) {
        Host::process(self, raw, evs)
    }
    fn event(&mut self, e: &v1::Event) {
        Host::event(self, e)
    }
    fn flush(&mut self) -> Vec<Published> {
        Host::flush(self)
    }
}

/// What the core sent, in order: its facts counted, the records of the fights they open, grow or close made ready
/// to save, and its other news set aside.
pub fn apply(
    tracker: &Mutex<Tracker>,
    ext: &Mutex<impl Hooks>,
    batches: impl IntoIterator<Item = v1::Events>,
    news: &mut News,
) -> Applied {
    apply_at(tracker, ext, batches, news, None)
}

/// [`apply`], and with `now` (live only: the clock of the packets' times) the fight going on closes once it was
/// idle that long, as it would when the next hit came.
///
/// Per batch, the tracker and the extensions are locked in turn, never one inside the other: whose game it is is
/// taken out (tracker), middleware rewrites the rest (extensions), it is counted (tracker), and the listen hooks get
/// what was counted (extensions). So an extension that takes long holds up capturing only, never what waits for
/// the tracker (the app's commands, the UI).
pub fn apply_at(
    tracker: &Mutex<Tracker>,
    ext: &Mutex<impl Hooks>,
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
                news.core_resets += 1;
                true
            }
            _ => true,
        });
        if b.events.is_empty() && b.message.is_none() {
            continue;
        }
        a.last_t = Some(b.t);
        let mut evs = b.events;
        let told = tracker.lock().identity(&mut evs);
        let raw = b.message.as_ref().map(|m| {
            (
                m.t,
                m.flow.clone().unwrap_or_default(),
                m.kind,
                m.body.as_deref(),
            )
        });
        ext.lock().process(raw, &mut evs);
        let (c, counted) = tracker.lock().count(evs);
        {
            let mut ext = ext.lock();
            for e in &counted {
                ext.event(e);
            }
        }
        a.change.updated |= c.updated;
        a.change.closed |= c.closed;
        a.change.world |= c.world;
        progress |= c.progress | told;
        character |= c.character;
        map |= c.map;
    }
    a.change.progress = progress;
    a.change.character = character;
    tracker.lock().applied(&mut a, now, map);
    a.published = ext.lock().flush();
    a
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

    /// While the extensions are busy (an extension's backend running), counting waits for them, but not while
    /// holding the tracker: what waits for the tracker (the app's commands, the main thread) goes on.
    #[test]
    fn the_tracker_is_free_while_counting_waits_for_the_extensions() {
        let tracker = Mutex::new(Tracker::new(20.0));
        let ext = Mutex::new(Host::none());
        let batch = v1::Events {
            t: 1.0,
            events: vec![zone(0.0, 8), hit(1, 1.0)],
            message: None,
        };
        std::thread::scope(|s| {
            let busy = ext.lock();
            let counting = s.spawn(|| apply(&tracker, &ext, [batch], &mut News::default()));
            // Time for counting to reach the extensions (it takes the tracker first, for whose game it is).
            std::thread::sleep(std::time::Duration::from_millis(300));
            let free = tracker
                .try_lock_for(std::time::Duration::from_secs(2))
                .is_some();
            drop(busy);
            assert!(
                free,
                "the tracker was held while waiting for the extensions"
            );
            assert!(counting.join().unwrap().change.updated);
        });
        assert_eq!(tracker.lock().fights.current.total(), 10);
    }

    /// What [`apply`] asked of the extensions, in order.
    #[derive(Default)]
    struct Seen(Vec<String>);

    fn name(e: &v1::Event) -> String {
        match &e.kind {
            Some(Kind::Zone(z)) => format!("zone {}", z.zone),
            Some(Kind::Hit(h)) => format!("hit {}", h.seq),
            Some(Kind::SelfIdentity(_)) => "self".into(),
            other => format!("{other:?}"),
        }
    }

    impl Hooks for Seen {
        fn process(
            &mut self,
            raw: Option<(f64, v1::Flow, u32, Option<&[u8]>)>,
            evs: &mut Vec<v1::Event>,
        ) {
            let names: Vec<String> = evs.iter().map(name).collect();
            self.0.push(format!(
                "process {:?} {}",
                raw.map(|r| r.2),
                names.join(",")
            ));
            // As middleware may: one fact taken out, one put in.
            evs.retain(|e| !matches!(&e.kind, Some(Kind::Hit(h)) if h.seq == 2));
            evs.push(hit(9, 1.5));
        }
        fn event(&mut self, e: &v1::Event) {
            self.0.push(format!("event {}", name(e)));
        }
        fn flush(&mut self) -> Vec<Published> {
            self.0.push("flush".into());
            vec![]
        }
    }

    /// Per batch the middleware gets the facts (whose game it is taken out first) and the message, what it passes on
    /// is what is counted, and the listen hooks get what was counted; they are fed once, at the end.
    #[test]
    fn extensions_get_each_batch_in_order_and_what_was_counted() {
        let tracker = Mutex::new(Tracker::new(20.0));
        let ext = Mutex::new(Seen::default());
        let me = v1::Event {
            kind: Some(Kind::SelfIdentity(v1::SelfIdentity {
                t: 0.0,
                character_id: 10,
                realm: 1,
            })),
        };
        let batches = [
            v1::Events {
                t: 1.0,
                events: vec![me, zone(0.0, 8), hit(1, 1.0), hit(2, 1.0)],
                message: Some(v1::GameMessage {
                    kind: 77,
                    ..Default::default()
                }),
            },
            v1::Events {
                t: 2.0,
                events: vec![hit(3, 2.0)],
                message: None,
            },
        ];
        apply(&tracker, &ext, batches, &mut News::default());
        assert_eq!(
            ext.into_inner().0,
            [
                "process Some(77) zone 8,hit 1,hit 2",
                "event zone 8",
                "event hit 1",
                "event hit 9",
                "process None hit 3",
                "event hit 3",
                "event hit 9",
                "flush",
            ]
        );
        // What the middleware passed on was counted: hits 1, 9, 3 and 9 again (10 each), not 2.
        let t = tracker.into_inner();
        assert_eq!(t.fights.current.total(), 40);
        assert_eq!(t.identity, Some((10, 1)));
    }

    /// What changed comes back: our missions (also when whose game it is was told), the minimap's view.
    #[test]
    fn what_changed_comes_back_from_apply() {
        let mut t = Tracker::new(20.0);
        let me = v1::Event {
            kind: Some(Kind::SelfIdentity(v1::SelfIdentity {
                t: 0.0,
                character_id: 10,
                realm: 1,
            })),
        };
        let missions = v1::Event {
            kind: Some(Kind::Missions(v1::Missions {
                t: 5.0,
                snapshot: true,
                daily: vec![v1::Mission {
                    key: 7,
                    count: 1,
                    rewarded: false,
                }],
                ..Default::default()
            })),
        };
        let batch = |events| v1::Events {
            t: 1.0,
            events,
            message: None,
        };
        // Missions told before whose game it is: kept once it is told, in a batch of its own.
        let a = t.apply([batch(vec![missions])], &mut News::default());
        assert!(a.progress.is_none());
        let a = t.apply([batch(vec![me])], &mut News::default());
        assert!(a.change.progress && a.progress.is_some());
        let here = v1::Event {
            kind: Some(Kind::Positions(v1::Positions {
                positions: vec![v1::EntityPosition {
                    is_self: true,
                    x: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            })),
        };
        let a = t.apply([batch(vec![here])], &mut News::default());
        assert!(a.map.is_some());
        let a = t.apply([batch(vec![hit(1, 1.0)])], &mut News::default());
        assert!(a.map.is_none() && a.progress.is_none());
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
        assert_eq!(news.core_resets, 1, "counted for the status bar");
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
        assert_eq!(news.core_resets, 2);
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
