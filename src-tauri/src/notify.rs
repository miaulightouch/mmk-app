//! Notifications: what is worth telling of our characters' progress, and when.
//!
//! From what is kept of the characters (progress.rs) and the game's names, `plan` works out every notice to come: a
//! processing job done, daily or weekly missions left unfinished before they start over, followed barter products
//! that can be bought again, a quest or part-time job about to run out. The plan is made again from what is known
//! now on every look (`start`, every `TICK`), so it is rebuilt after a restart from what was kept, and a notice
//! whose cause went away (the job taken, the missions done) is never sent. One due is sent once (`Store::due`, by
//! its key), kept in the list every device shows, and handed to each `Sink`.
//!
//! A notice is kept as what it is about (`Subject`), not in words: it is put in words when it goes out, in the
//! language of the device it goes to (`Device`: its own choice and its browser's language, as it last said), one
//! language a notice.

use crate::BarterTrack;
use crate::config::Language;
use crate::game::GameNames;
use crate::progress::{ArbeitStatus, CharacterProgress, Progress, QuestStatus};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const DAY: f64 = 86_400.0;
const WEEK: f64 = 7.0 * DAY;
/// How long after its time a notice whose moment has passed may still go (MMK was not running, say): one about
/// something done (a processing job, a shop's stock back) this long; one about something to do in time, only until
/// that time.
const LATE: f64 = 6.0 * 3600.0;
/// How long after its moment one about something to do in time may still go (told at the moment itself, with no lead).
const GRACE: f64 = 60.0;
/// How often what is due is looked for.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(10);
/// Notices kept for the list.
const LOG_MAX: usize = 200;
/// Devices remembered (the least recently seen go first).
const DEVICES_MAX: usize = 50;
/// How many coming notices are listed.
const UPCOMING_MAX: usize = 20;

/// The kinds of notice; each can be turned off (`NotifyConfig`), on the host and on a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    /// One processing (altering) work is done.
    Altering,
    /// A processing facility's whole queue is done (its last work).
    AlteringAll,
    /// Daily missions left unfinished before they start over.
    Daily,
    /// Weekly missions, likewise.
    Weekly,
    /// Followed barter products sold out this cycle can be bought again.
    Barter,
    /// A quest or part-time job runs out soon.
    Quest,
}

/// Where a notice goes. Every notice sent is kept in the bell's list, wherever it goes; these say where it pops up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Channel {
    /// In the app's own window.
    App,
    /// In pages opened from other devices (remote view), while they are open; each device may still turn them off.
    Remote,
    /// The desktop's own notifications (Windows).
    Native,
    /// Web Push to a phone, also with its page closed (src/push.rs).
    Push,
    /// A floating window over the game (src/overlay.rs).
    Overlay,
}

impl Channel {
    /// Those that can be chosen in this version.
    pub const PROVIDED: [Channel; 5] = [
        Channel::App,
        Channel::Remote,
        Channel::Native,
        Channel::Push,
        Channel::Overlay,
    ];
}

/// When one kind of notice is sent: where (none: not at all), and how long before its moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyRule {
    pub channels: Vec<Channel>,
    /// Minutes before the moment (0: at it). Not used for barter: the stock is back at the shop's reset.
    pub lead_mins: u32,
}

impl NotifyRule {
    fn new(lead_mins: u32) -> Self {
        Self {
            lead_mins,
            ..Self::default()
        }
    }
}

impl Default for NotifyRule {
    fn default() -> Self {
        Self {
            channels: vec![Channel::App, Channel::Remote],
            lead_mins: 0,
        }
    }
}

/// Hours in which notices are kept in the list without popping up (local time, minutes from midnight; `from` after
/// `to` spans midnight).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct QuietHours {
    pub on: bool,
    pub from: u32,
    pub to: u32,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            on: false,
            from: 23 * 60,
            to: 8 * 60,
        }
    }
}

impl QuietHours {
    /// Whether `minute` (local, from midnight) is in them.
    pub fn contains(&self, minute: u32) -> bool {
        if !self.on || self.from == self.to {
            return false;
        }
        if self.from < self.to {
            (self.from..self.to).contains(&minute)
        } else {
            minute >= self.from || minute < self.to
        }
    }
}

/// The host's notification settings: which notices are made, and when (kept in `Config`; a viewer with the admin key
/// may change them too). What a device does with them is its own (`DevicePrefs`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyConfig {
    pub enabled: bool,
    pub altering: NotifyRule,
    pub altering_all: NotifyRule,
    pub daily: NotifyRule,
    pub weekly: NotifyRule,
    pub barter: NotifyRule,
    pub quest: NotifyRule,
    pub quiet: QuietHours,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            altering: NotifyRule::new(0),
            altering_all: NotifyRule::new(0),
            daily: NotifyRule::new(60),
            weekly: NotifyRule::new(360),
            barter: NotifyRule::new(0),
            quest: NotifyRule::new(30),
            quiet: QuietHours::default(),
        }
    }
}

impl NotifyConfig {
    /// Lead times within a week; channels each once, those provided only.
    pub fn clamped(mut self) -> Self {
        for r in [
            &mut self.altering,
            &mut self.altering_all,
            &mut self.daily,
            &mut self.weekly,
            &mut self.barter,
            &mut self.quest,
        ] {
            r.lead_mins = r.lead_mins.min(7 * 24 * 60);
            r.channels.retain(|c| Channel::PROVIDED.contains(c));
            r.channels.sort();
            r.channels.dedup();
        }
        self.quiet.from %= 24 * 60;
        self.quiet.to %= 24 * 60;
        self
    }

    pub fn rule(&self, k: NoticeKind) -> &NotifyRule {
        match k {
            NoticeKind::Altering => &self.altering,
            NoticeKind::AlteringAll => &self.altering_all,
            NoticeKind::Daily => &self.daily,
            NoticeKind::Weekly => &self.weekly,
            NoticeKind::Barter => &self.barter,
            NoticeKind::Quest => &self.quest,
        }
    }

    /// The rule of `k` when notices are on and it goes somewhere; its lead in seconds.
    fn lead(&self, k: NoticeKind) -> Option<f64> {
        let r = self.rule(k);
        (self.enabled && !r.channels.is_empty()).then_some(r.lead_mins as f64 * 60.0)
    }
}

/// What a notice is about, with what its words need (game names stay as the game's client gives them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Subject {
    Altering {
        item: String,
        facility: String,
        end: f64,
    },
    /// A facility's queue is done: its last work item, of count in all.
    AlteringAll {
        item: String,
        facility: String,
        count: u32,
        end: f64,
    },
    Daily {
        left: u32,
        reset: f64,
    },
    Weekly {
        left: u32,
        reset: f64,
    },
    Barter {
        items: Vec<String>,
    },
    Quest {
        title: String,
        deadline: f64,
        job: bool,
    },
    /// What notices look like, asked for from the settings (`Notifier::try_out`); shown as a processing one.
    Test,
}

impl Subject {
    pub fn kind(&self) -> NoticeKind {
        match self {
            Self::Altering { .. } | Self::Test => NoticeKind::Altering,
            Self::AlteringAll { .. } => NoticeKind::AlteringAll,
            Self::Daily { .. } => NoticeKind::Daily,
            Self::Weekly { .. } => NoticeKind::Weekly,
            Self::Barter { .. } => NoticeKind::Barter,
            Self::Quest { .. } => NoticeKind::Quest,
        }
    }
}

/// A notice to come: sent once `at` comes, while it is before `until`.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// What tells it apart: one notice a key.
    pub key: String,
    pub at: f64,
    pub until: f64,
    pub character: String,
    pub subject: Subject,
}

/// A notice sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: u64,
    /// When it was due (Unix seconds).
    pub at: f64,
    pub character: String,
    pub subject: Subject,
    /// Due in quiet hours: in the list, with no pop-up.
    pub quiet: bool,
    /// Where it pops up (the rule's of its kind when it was sent).
    #[serde(default)]
    pub channels: Vec<Channel>,
}

/// The reset after `now` that `told` (one of the character's, past or coming) leads to; 0 when not known.
fn next_reset(told: f64, period: f64, now: f64) -> f64 {
    if told <= 0.0 {
        return 0.0;
    }
    if told > now {
        told
    } else {
        told + ((now - told + 1.0) / period).ceil() * period
    }
}

/// A text of the game as shown: its markers filled in (an NPC's name, a word the client names) or left as `…`, its
/// tags taken out (as src/lib/quests.ts `questText`, without its rune tiers).
pub fn game_text(s: &str, names: &GameNames) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut marker: Option<String> = None;
    for ch in s.chars() {
        if let Some(m) = marker.as_mut() {
            if ch == '%' || ch == '$' {
                let m = marker.take().unwrap();
                out.push_str(&fill_marker(&m, names));
            } else {
                m.push(ch);
            }
            continue;
        }
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            '%' | '$' => marker = Some(String::new()),
            _ => out.push(ch),
        }
    }
    out.replace("\\n", " ").trim().to_string()
}

fn fill_marker(m: &str, names: &GameNames) -> String {
    if !m.contains(',') {
        let w = m.trim();
        return if w.is_empty() { "…".into() } else { w.into() };
    }
    let parts: Vec<&str> = m.split(',').map(str::trim).collect();
    let kind = parts[0].to_lowercase();
    let args = &parts[1..];
    if kind == "npc" {
        let Some(n) = args.first() else {
            return "…".into();
        };
        let found = names.npcs.get(*n).cloned().or_else(|| {
            let mut v: Vec<&String> = names
                .npcs
                .keys()
                .filter(|k| k.starts_with(&format!("{n}_")))
                .collect();
            v.sort();
            v.first().and_then(|k| names.npcs.get(*k).cloned())
        });
        return found.unwrap_or_else(|| "…".into());
    }
    let key = if kind == "fakeitem" {
        format!("{kind},{}", args.last().copied().unwrap_or_default())
    } else {
        format!("{kind},{}", args.join(","))
    };
    names
        .quest_words
        .get(&key)
        .map(|w| game_text(w, names))
        .unwrap_or_else(|| "…".into())
}

/// Every notice to come of `p`, as the settings `rules` say and as things stand at `now`. Followed barter products
/// are `barter.tracked`.
pub fn plan(
    p: &Progress,
    names: &GameNames,
    barter: Option<&BarterTrack>,
    rules: &NotifyConfig,
    now: f64,
) -> Vec<Planned> {
    let mut out = vec![];
    let (one, all) = (
        rules.lead(NoticeKind::Altering),
        rules.lead(NoticeKind::AlteringAll),
    );
    if one.is_some() || all.is_some() {
        altering(p, names, one, all, &mut out);
    }
    for (kind, period) in [(NoticeKind::Daily, DAY), (NoticeKind::Weekly, WEEK)] {
        if let Some(lead) = rules.lead(kind) {
            missions(p, names, kind, period, lead, now, &mut out);
        }
    }
    if rules.lead(NoticeKind::Barter).is_some()
        && let Some(b) = barter
    {
        restock(p, names, &b.tracked, now, &mut out);
    }
    if let Some(lead) = rules.lead(NoticeKind::Quest) {
        quests(p, names, lead, &mut out);
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at).then_with(|| a.key.cmp(&b.key)));
    out
}

/// The processing notices: one for each work (`one`, its lead), and one for each facility's queue when its last work is
/// done (`all`). The last work's own notice is left out when the queue's falls at the same moment (the same lead, both
/// on), so a lone last item is told once, as the queue being done.
fn altering(
    p: &Progress,
    names: &GameNames,
    one: Option<f64>,
    all: Option<f64>,
    out: &mut Vec<Planned>,
) {
    for c in &p.characters {
        let Some(a) = c.records.as_ref().and_then(|r| r.altering.as_ref()) else {
            continue;
        };
        for q in &a.queues {
            let facility = names
                .altering_facilities
                .get(&q.facility)
                .cloned()
                .unwrap_or_default();
            let works: Vec<_> = q.works.iter().filter(|w| w.end > 0.0).collect();
            let Some(last) = works.iter().max_by(|a, b| a.end.total_cmp(&b.end)) else {
                continue;
            };
            let item_of = |id: u32| {
                names
                    .altering_items
                    .get(&id)
                    .map(|i| i.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("#{id}"))
            };
            if let Some(lead) = all {
                out.push(Planned {
                    key: format!(
                        "alteringAll:{}:{:?}:{}",
                        c.name, q.facility, last.end as i64
                    ),
                    at: last.end - lead,
                    until: last.end + LATE,
                    character: c.name.clone(),
                    subject: Subject::AlteringAll {
                        item: item_of(last.item),
                        facility: facility.clone(),
                        count: works.len() as u32,
                        end: last.end,
                    },
                });
            }
            let Some(lead) = one else { continue };
            for w in &works {
                if all == Some(lead) && w.end == last.end {
                    continue;
                }
                out.push(Planned {
                    key: format!(
                        "altering:{}:{:?}:{}:{}",
                        c.name, q.facility, w.item, w.end as i64
                    ),
                    at: w.end - lead,
                    until: w.end + LATE,
                    character: c.name.clone(),
                    subject: Subject::Altering {
                        item: item_of(w.item),
                        facility: facility.clone(),
                        end: w.end,
                    },
                });
            }
        }
    }
}
/// The account's memberships as last told by any of its characters (they are the account's); None if none told them.
fn memberships(p: &Progress) -> Option<&[crate::progress::MembershipState]> {
    p.characters
        .iter()
        .filter_map(|c| c.records.as_ref())
        .max_by(|a, b| a.updated.total_cmp(&b.updated))
        .map(|r| r.memberships.as_slice())
}

fn missions(
    p: &Progress,
    names: &GameNames,
    kind: NoticeKind,
    period: f64,
    lead: f64,
    now: f64,
    out: &mut Vec<Planned>,
) {
    let held = memberships(p);
    for c in &p.characters {
        let (told, list) = if kind == NoticeKind::Daily {
            (c.daily_reset, &c.daily)
        } else {
            (c.weekly_reset, &c.weekly)
        };
        let reset = next_reset(told, period, now);
        // Only a character told of in this period: what is known of the others is of an earlier one.
        if reset <= 0.0 || c.updated < reset - period {
            continue;
        }
        let at = reset - lead;
        let left = list
            .iter()
            .filter(|m| {
                let n = names.missions.get(&m.key);
                // Open then (the game shows only those), and open to the account.
                let open = n.is_none_or(|n| {
                    (n.start <= 0.0 || n.start <= at) && (n.end <= 0.0 || at < n.end)
                });
                let locked = n.is_some_and(|n| {
                    n.membership != 0
                        && held.is_some_and(|h| {
                            !h.iter().any(|x| x.key == n.membership && x.expire > at)
                        })
                });
                let goal = n.map_or(1, |n| n.goal.max(1));
                open && !locked && m.count < goal
            })
            .count() as u32;
        if left == 0 {
            continue;
        }
        let name = if kind == NoticeKind::Daily {
            "daily"
        } else {
            "weekly"
        };
        let subject = if kind == NoticeKind::Daily {
            Subject::Daily { left, reset }
        } else {
            Subject::Weekly { left, reset }
        };
        out.push(Planned {
            key: format!("{name}:{}:{}", c.name, reset as i64),
            at,
            until: reset + GRACE,
            character: c.name.clone(),
            subject,
        });
    }
}

/// The followed products sold out in the cycle now running: on sale again at the shop's reset. A product limited per
/// character is told for that character; one limited per account is told once for the account using MMK (every
/// character kept here is of it), for no character in particular: `character` is empty.
fn restock(p: &Progress, names: &GameNames, tracked: &[u32], now: f64, out: &mut Vec<Planned>) {
    use crate::game::BarterScope;
    let tracked: HashSet<u32> = tracked.iter().copied().collect();
    fn bought(c: &CharacterProgress) -> Option<&Vec<crate::progress::BarterPurchaseState>> {
        c.records.as_ref().and_then(|r| r.barter.as_ref())
    }
    // Per account: the latest purchase among the characters (each is told them all, but only at its login).
    let mut latest: HashMap<u32, (f64, u32)> = HashMap::new();
    for b in p.characters.iter().filter_map(bought).flatten() {
        let e = latest.entry(b.product).or_insert((b.last_buy, b.count));
        if b.last_buy > e.0 || (b.last_buy == e.0 && b.count > e.1) {
            *e = (b.last_buy, b.count);
        }
    }
    for c in &p.characters {
        let Some(own) = bought(c) else { continue };
        let own: HashMap<u32, (f64, u32)> = own
            .iter()
            .map(|b| (b.product, (b.last_buy, b.count)))
            .collect();
        let by_reset = sold_out(names, &tracked, c, now, |pr| {
            (pr.scope != BarterScope::Account).then(|| own.get(&pr.key).copied())
        });
        push_restock(by_reset, &c.name, out);
    }
    // The resets are the game's, the same for every character: those of the one told of last.
    if let Some(c) = p
        .characters
        .iter()
        .filter(|c| bought(c).is_some())
        .max_by(|a, b| a.updated.total_cmp(&b.updated))
    {
        let by_reset = sold_out(names, &tracked, c, now, |pr| {
            (pr.scope == BarterScope::Account).then(|| latest.get(&pr.key).copied())
        });
        push_restock(by_reset, "", out);
    }
}

/// The followed products `used` answers for (None: not this pass's; Some(None): never bought) sold out in the cycle
/// now running, by the reset (as `c` knows it) that brings them back.
fn sold_out(
    names: &GameNames,
    tracked: &HashSet<u32>,
    c: &CharacterProgress,
    now: f64,
    used: impl Fn(&crate::game::BarterProduct) -> Option<Option<(f64, u32)>>,
) -> HashMap<i64, Vec<String>> {
    use crate::game::BarterCycle;
    let mut by_reset: HashMap<i64, Vec<String>> = HashMap::new();
    for shop in &names.barter_shops {
        let (told, period) = match shop.cycle {
            BarterCycle::Daily => (c.daily_reset, DAY),
            BarterCycle::Weekly => (c.weekly_reset, WEEK),
            BarterCycle::Unknown => continue,
        };
        let reset = next_reset(told, period, now);
        if reset <= 0.0 {
            continue;
        }
        for pr in shop
            .products
            .iter()
            .filter(|x| tracked.contains(&x.key) && x.limit > 0)
        {
            // On sale when the stock comes back.
            if (pr.start > 0.0 && pr.start > reset) || (pr.end > 0.0 && pr.end <= reset) {
                continue;
            }
            let Some(last) = used(pr) else { continue };
            let n = last
                .filter(|(at, _)| *at >= reset - period)
                .map_or(0, |(_, n)| n);
            if n >= pr.limit {
                let item = if pr.item.is_empty() {
                    format!("#{}", pr.key)
                } else {
                    pr.item.clone()
                };
                by_reset
                    .entry(reset as i64)
                    .or_default()
                    .push(if pr.amount > 1 {
                        format!("{item} ×{}", pr.amount)
                    } else {
                        item
                    });
            }
        }
    }
    by_reset
}

/// One notice per reset; `who` is the character, or empty for the account (no character is named so: its key is its own).
fn push_restock(by_reset: HashMap<i64, Vec<String>>, who: &str, out: &mut Vec<Planned>) {
    for (reset, mut items) in by_reset {
        items.dedup();
        let at = reset as f64;
        out.push(Planned {
            key: format!("barter:{who}:{reset}"),
            at,
            until: at + LATE,
            character: who.to_string(),
            subject: Subject::Barter { items },
        });
    }
}

fn quests(p: &Progress, names: &GameNames, lead: f64, out: &mut Vec<Planned>) {
    for c in &p.characters {
        let Some(r) = c.records.as_ref() else {
            continue;
        };
        for q in r
            .quests
            .iter()
            .flatten()
            .filter(|q| q.status == QuestStatus::Accepted && !q.rewarded && q.deadline > 0.0)
        {
            let title = game_text(
                if q.title.is_empty() {
                    &q.name
                } else {
                    &q.title
                },
                names,
            );
            push_quest(
                out,
                c,
                format!("quest:{}:{}:{}", c.name, q.instance, q.deadline as i64),
                title,
                q.deadline,
                lead,
                false,
            );
        }
        for j in r
            .arbeit
            .iter()
            .flat_map(|b| &b.jobs)
            .filter(|j| j.status == ArbeitStatus::Accepted && !j.rewarded && j.deadline > 0.0)
        {
            let title = names
                .arbeits
                .get(&j.quest)
                .map(|a| a.title.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or(&j.title);
            push_quest(
                out,
                c,
                format!("job:{}:{}:{}", c.name, j.quest, j.deadline as i64),
                game_text(title, names),
                j.deadline,
                lead,
                true,
            );
        }
    }
}

fn push_quest(
    out: &mut Vec<Planned>,
    c: &CharacterProgress,
    key: String,
    title: String,
    deadline: f64,
    lead: f64,
    job: bool,
) {
    out.push(Planned {
        key,
        at: deadline - lead,
        until: deadline + GRACE,
        character: c.name.clone(),
        subject: Subject::Quest {
            title,
            deadline,
            job,
        },
    });
}

/// What a device does with notices: its own, never the host's (`notify_device`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct DevicePrefs {
    /// Pop up a notice as it comes (it is in the list either way).
    pub toasts: bool,
    /// Kinds this device does not pop up.
    pub muted: Vec<NoticeKind>,
}

impl Default for DevicePrefs {
    fn default() -> Self {
        Self {
            toasts: true,
            muted: vec![],
        }
    }
}

/// A device that shows notices (the app's window, or a page opened from another device), as it last said.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    /// Its language setting.
    pub lang: Language,
    /// Its browser's language (a BCP 47 tag), for `auto`.
    pub browser: String,
    pub prefs: DevicePrefs,
    /// When it last said (Unix seconds).
    pub seen: f64,
}

impl Default for Device {
    fn default() -> Self {
        Self {
            lang: Language::Auto,
            browser: String::new(),
            prefs: DevicePrefs::default(),
            seen: 0.0,
        }
    }
}

/// The language of a BCP 47 tag; English for one we do not have. Any Chinese is 正體中文 (as src/lib/i18n.ts `pickLang`).
fn of_tag(tag: &str) -> Language {
    let t = tag.to_lowercase();
    if t.starts_with("zh") {
        Language::ZhTw
    } else if t.starts_with("ja") {
        Language::Ja
    } else {
        Language::En
    }
}

/// The language a notice goes to `device` in: its own setting, `auto` being its browser's; with no device known, the
/// host's (`host`, resolved for the game's service `region`).
pub fn language_of(device: Option<&Device>, host: Language, region: &str) -> Language {
    match device {
        Some(d) => match d.lang {
            Language::Auto if !d.browser.is_empty() => of_tag(&d.browser),
            Language::Auto => host.resolved(region),
            l => l.resolved(region),
        },
        None => host.resolved(region),
    }
}

/// A notice as a device shows it, in its language.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    /// 0 for one to come.
    pub id: u64,
    pub kind: NoticeKind,
    /// When it was (or is to be) sent (Unix seconds).
    pub at: f64,
    pub character: String,
    pub title: String,
    pub body: String,
    /// Sent in quiet hours: in the list, with no pop-up.
    pub quiet: bool,
    /// Where it pops up (none for one to come).
    pub channels: Vec<Channel>,
}

/// The notices sent, newest first, and those to come, soonest first.
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NotifyList {
    pub items: Vec<Notification>,
    pub upcoming: Vec<Notification>,
}

/// "1 小時 30 分" in `lang`.
fn duration(secs: f64, lang: Language) -> String {
    let m = (secs.max(0.0) / 60.0).round() as u64;
    let (d, h, m) = (m / 1440, m % 1440 / 60, m % 60);
    match lang {
        Language::Ja => match (d, h) {
            (0, 0) => format!("{m}分"),
            (0, _) if m > 0 => format!("{h}時間{m}分"),
            (0, _) => format!("{h}時間"),
            _ if h > 0 => format!("{d}日{h}時間"),
            _ => format!("{d}日"),
        },
        Language::En => match (d, h) {
            (0, 0) => format!("{m} min"),
            (0, _) if m > 0 => format!("{h} h {m} min"),
            (0, _) => format!("{h} h"),
            _ if h > 0 => format!("{d} d {h} h"),
            _ => format!("{d} d"),
        },
        _ => match (d, h) {
            (0, 0) => format!("{m} 分"),
            (0, _) if m > 0 => format!("{h} 小時 {m} 分"),
            (0, _) => format!("{h} 小時"),
            _ if h > 0 => format!("{d} 天 {h} 小時"),
            _ => format!("{d} 天"),
        },
    }
}

/// The items of a list, the first three named and the rest counted.
fn some_of(items: &[String], lang: Language) -> String {
    let sep = if lang == Language::En { ", " } else { "、" };
    let shown = items.iter().take(3).cloned().collect::<Vec<_>>().join(sep);
    let more = items.len().saturating_sub(3);
    match (more, lang) {
        (0, _) => shown,
        (n, Language::Ja) => format!("{shown}ほか{n}件"),
        (n, Language::En) => format!("{shown} and {n} more"),
        (n, _) => format!("{shown}等 {n} 項"),
    }
}

/// Title and body of `s`, sent for `character` at `at`, in `lang` (`Auto` and `Region` must be resolved first).
pub fn words(s: &Subject, character: &str, at: f64, lang: Language) -> (String, String) {
    use Language::{En, Ja};
    let who = character;
    match s {
        Subject::Altering {
            item,
            facility,
            end,
        } => {
            let soon = *end - at >= 60.0;
            let place = if facility.is_empty() {
                who.to_string()
            } else {
                format!("{who}・{facility}")
            };
            let left = duration(*end - at, lang);
            match (lang, soon) {
                (Ja, false) => (format!("加工完了：{item}"), place),
                (Ja, true) => (
                    format!("まもなく加工完了：{item}"),
                    format!("{place}・{left}後"),
                ),
                (En, false) => (
                    format!("Processing done: {item}"),
                    place.replace('・', " · "),
                ),
                (En, true) => (
                    format!("Processing almost done: {item}"),
                    format!("{} · in {left}", place.replace('・', " · ")),
                ),
                (_, false) => (format!("加工完成：{item}"), place),
                (_, true) => (
                    format!("加工即將完成：{item}"),
                    format!("{place}・{left}後"),
                ),
            }
        }
        Subject::AlteringAll {
            item,
            facility,
            count,
            end,
        } => {
            let soon = *end - at >= 60.0;
            let left = duration(*end - at, lang);
            // The facility's name leads (the queue); without it, the last item stands for it.
            let what = if facility.is_empty() { item } else { facility };
            let detail = match lang {
                Ja => format!("{who}・全{count}件、最後は{item}"),
                En => format!("{who} · {count} in all, the last {item}"),
                _ => format!("{who}・共 {count} 件，最後是{item}"),
            };
            match (lang, soon) {
                (Ja, false) => (format!("加工すべて完了：{what}"), detail),
                (Ja, true) => (
                    format!("まもなく加工すべて完了：{what}"),
                    format!("{detail}・{left}後"),
                ),
                (En, false) => (format!("All processing done: {what}"), detail),
                (En, true) => (
                    format!("All processing almost done: {what}"),
                    format!("{detail} · in {left}"),
                ),
                (_, false) => (format!("加工全部完成：{what}"), detail),
                (_, true) => (
                    format!("加工即將全部完成：{what}"),
                    format!("{detail}・{left}後"),
                ),
            }
        }
        Subject::Daily { left, reset } | Subject::Weekly { left, reset } => {
            let daily = matches!(s, Subject::Daily { .. });
            let when = duration(*reset - at, lang);
            match lang {
                Ja => (
                    if daily {
                        "デイリーミッション未完了"
                    } else {
                        "ウィークリーミッション未完了"
                    }
                    .into(),
                    format!("{who}：残り{left}件、{when}後にリセット"),
                ),
                En => (
                    if daily {
                        "Daily missions unfinished"
                    } else {
                        "Weekly missions unfinished"
                    }
                    .into(),
                    format!("{who}: {left} left, resets in {when}"),
                ),
                _ => (
                    if daily {
                        "每日任務還沒完成"
                    } else {
                        "每週任務還沒完成"
                    }
                    .into(),
                    format!("{who}：還有 {left} 項，{when}後重置"),
                ),
            }
        }
        Subject::Barter { items } => {
            let list = some_of(items, lang);
            // Limited per account: for whichever character is played.
            let who = match (who.is_empty(), lang) {
                (false, _) => who,
                (true, Ja) => "アカウント共有",
                (true, En) => "Account-wide",
                (true, _) => "帳號共用",
            };
            match lang {
                Ja => (
                    "物々交換：再び購入できます".into(),
                    format!("{who}：{list}"),
                ),
                En => ("Barter: back in stock".into(), format!("{who}: {list}")),
                _ => ("以物易物：可以再買了".into(), format!("{who}：{list}")),
            }
        }
        Subject::Quest {
            title,
            deadline,
            job,
        } => {
            let when = duration(*deadline - at, lang);
            match (lang, job) {
                (Ja, false) => (
                    format!("クエスト期限間近：{title}"),
                    format!("{who}：{when}後に期限"),
                ),
                (Ja, true) => (
                    format!("アルバイト期限間近：{title}"),
                    format!("{who}：{when}後に期限"),
                ),
                (En, false) => (
                    format!("Quest ending soon: {title}"),
                    format!("{who}: ends in {when}"),
                ),
                (En, true) => (
                    format!("Part-time job ending soon: {title}"),
                    format!("{who}: ends in {when}"),
                ),
                (_, false) => (
                    format!("任務快結束：{title}"),
                    format!("{who}：{when}後到期"),
                ),
                (_, true) => (
                    format!("打工快結束：{title}"),
                    format!("{who}：{when}後到期"),
                ),
            }
        }
        Subject::Test => match lang {
            Ja => ("MMK の通知".into(), "通知はこのように表示されます。".into()),
            En => (
                "MMK notification".into(),
                "Notifications look like this.".into(),
            ),
            _ => ("MMK 通知".into(), "通知會像這樣顯示。".into()),
        },
    }
}

impl Notice {
    pub fn shown(&self, lang: Language) -> Notification {
        let (title, body) = words(&self.subject, &self.character, self.at, lang);
        Notification {
            id: self.id,
            kind: self.subject.kind(),
            at: self.at,
            character: self.character.clone(),
            title,
            body,
            quiet: self.quiet,
            channels: self.channels.clone(),
        }
    }
}

impl Planned {
    pub fn shown(&self, lang: Language) -> Notification {
        let (title, body) = words(&self.subject, &self.character, self.at, lang);
        Notification {
            id: 0,
            kind: self.subject.kind(),
            at: self.at,
            character: self.character.clone(),
            title,
            body,
            quiet: false,
            channels: vec![],
        }
    }
}

/// What is kept between runs (`notify.json`, beside the characters' progress).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Store {
    /// When notices were first made here (Unix seconds): none due before it is sent, so the first run does not send
    /// what was due long ago.
    pub since: f64,
    pub next_id: u64,
    /// Sent, oldest first, at most `LOG_MAX`.
    pub log: Vec<Notice>,
    /// Keys of the notices sent, and until when they would have been sent (then forgotten).
    pub sent: HashMap<String, f64>,
    /// Devices by the id each keeps for itself.
    pub devices: HashMap<String, Device>,
}

impl Store {
    /// The notices of `plan` due at `now` and not sent yet, now marked sent and kept, going where `rules` say;
    /// `quiet`: in quiet hours.
    pub fn due(
        &mut self,
        plan: &[Planned],
        rules: &NotifyConfig,
        now: f64,
        quiet: bool,
    ) -> Vec<Notice> {
        if self.since <= 0.0 {
            self.since = now;
        }
        self.sent.retain(|_, until| *until > now);
        let mut out = vec![];
        for p in plan {
            if p.at > now || now >= p.until || p.at < self.since || self.sent.contains_key(&p.key) {
                continue;
            }
            self.sent.insert(p.key.clone(), p.until);
            self.next_id += 1;
            out.push(Notice {
                id: self.next_id,
                at: p.at,
                character: p.character.clone(),
                subject: p.subject.clone(),
                quiet,
                channels: rules.rule(p.subject.kind()).channels.clone(),
            });
        }
        self.log.extend(out.iter().cloned());
        let over = self.log.len().saturating_sub(LOG_MAX);
        self.log.drain(..over);
        out
    }

    /// `id` said what it is (a device keeps its own id); false if `id` is not one a device may keep.
    pub fn device(&mut self, id: &str, mut d: Device, now: f64) -> bool {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return false;
        }
        d.seen = now;
        d.browser.truncate(35);
        self.devices.insert(id.to_string(), d);
        while self.devices.len() > DEVICES_MAX {
            let Some(old) = self
                .devices
                .iter()
                .min_by(|a, b| a.1.seen.total_cmp(&b.1.seen))
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.devices.remove(&old);
        }
        true
    }

    /// The list for a device in `lang`: what was sent, newest first, and what `plan` has to come after `now`.
    pub fn list(&self, plan: &[Planned], now: f64, lang: Language) -> NotifyList {
        let items = self.log.iter().rev().map(|n| n.shown(lang)).collect();
        let upcoming = plan
            .iter()
            .filter(|p| p.at > now && !self.sent.contains_key(&p.key))
            .take(UPCOMING_MAX)
            .map(|p| p.shown(lang))
            .collect();
        NotifyList { items, upcoming }
    }
}

pub fn load(path: &Path) -> Store {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, s: &Store) {
    let Ok(b) = serde_json::to_vec(s) else { return };
    if let Err(e) = crate::fs::write_atomic(path, &b) {
        crate::log::warn(format_args!("notify: {e}"));
    }
}

/// Where notices go as they are sent. The app's window and pages opened from other devices (`InApp`, over the UI's
/// events) are one; others (the desktop's own notifications, Web Push, an overlay) plug in here.
pub trait Sink: Send + Sync {
    /// `n` was just sent. `devices` are those known, each with its language and preferences (`language_of` gives the
    /// one to use); a sink that alerts leaves a `quiet` notice alone.
    fn deliver(&self, n: &Notice, devices: &HashMap<String, Device>);
}

/// The notifications' state in the running app.
pub struct Notifier {
    pub store: Mutex<Store>,
    path: PathBuf,
    sinks: Vec<Box<dyn Sink>>,
}

impl Notifier {
    pub fn new(path: PathBuf, sinks: Vec<Box<dyn Sink>>) -> Self {
        Self {
            store: Mutex::new(load(&path)),
            path,
            sinks,
        }
    }

    /// Look at `plan` at `now`: send what is due to every sink.
    pub fn tick(&self, plan: &[Planned], rules: &NotifyConfig, now: f64, quiet: bool) -> usize {
        let (fresh, devices) = {
            let mut s = self.store.lock();
            let had = s.since;
            let fresh = s.due(plan, rules, now, quiet);
            if !fresh.is_empty() || had != s.since {
                save(&self.path, &s);
            }
            (fresh, s.devices.clone())
        };
        for n in &fresh {
            self.deliver(n, &devices);
        }
        fresh.len()
    }

    fn deliver(&self, n: &Notice, devices: &HashMap<String, Device>) {
        for sink in &self.sinks {
            sink.deliver(n, devices);
        }
    }

    /// Show what a notice looks like where `channels` say, now: not kept, and not in the list.
    pub fn try_out(&self, channels: Vec<Channel>, now: f64) {
        let devices = self.store.lock().devices.clone();
        self.deliver(
            &Notice {
                id: 0,
                at: now,
                character: String::new(),
                subject: Subject::Test,
                quiet: false,
                channels,
            },
            &devices,
        );
    }

    /// A device said what it is; false if its id is not one a device may keep.
    pub fn device(&self, id: &str, d: Device, now: f64) -> bool {
        let mut s = self.store.lock();
        if s.devices.get(id).is_some_and(|o| {
            Device {
                seen: d.seen,
                ..o.clone()
            } == d
                && o.seen + 3600.0 > now
        }) {
            return true;
        }
        let ok = s.device(id, d, now);
        if ok {
            save(&self.path, &s);
        }
        ok
    }
}

pub fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{
        AlteringItem, BarterCycle, BarterProduct, BarterScope, BarterShop, MissionInfo,
    };
    use crate::progress::{
        AlteringFacility, AlteringQueueState, AlteringState, AlteringWorkState, ArbeitBoardState,
        ArbeitJobState, BarterPurchaseState, MissionState, QuestState, Records,
    };

    const NOW: f64 = 1_800_000_000.0;

    fn names() -> GameNames {
        let mut n = GameNames::default();
        n.altering_items.insert(
            5,
            AlteringItem {
                name: "鐵錠".into(),
                icon: String::new(),
            },
        );
        n.altering_facilities
            .insert(AlteringFacility::Metal, "金屬加工".into());
        n.missions.insert(
            1,
            MissionInfo {
                goal: 3,
                ..Default::default()
            },
        );
        n.missions.insert(
            2,
            MissionInfo {
                goal: 1,
                ..Default::default()
            },
        );
        n.missions.insert(
            3,
            MissionInfo {
                goal: 1,
                membership: 9,
                ..Default::default()
            },
        );
        n.npcs.insert("Duncan_Male".into(), "鄧肯".into());
        n.barter_shops = vec![BarterShop {
            key: 1,
            cycle: BarterCycle::Daily,
            products: vec![
                BarterProduct {
                    key: 10,
                    item: "藥水".into(),
                    amount: 1,
                    limit: 2,
                    scope: BarterScope::Character,
                    ..Default::default()
                },
                BarterProduct {
                    key: 11,
                    item: "礦石".into(),
                    amount: 5,
                    limit: 1,
                    scope: BarterScope::Account,
                    ..Default::default()
                },
                BarterProduct {
                    key: 12,
                    item: "不跟".into(),
                    amount: 1,
                    limit: 1,
                    scope: BarterScope::Character,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }];
        n
    }

    fn character(name: &str) -> CharacterProgress {
        CharacterProgress {
            name: name.into(),
            updated: NOW - 100.0,
            daily_reset: NOW + 3600.0,
            weekly_reset: NOW + 3.0 * DAY,
            ..Default::default()
        }
    }

    fn with_records(mut c: CharacterProgress, r: Records) -> CharacterProgress {
        c.records = Some(r);
        c
    }

    fn keys(p: &[Planned]) -> Vec<&str> {
        p.iter().map(|x| x.key.as_str()).collect()
    }

    #[test]
    fn a_processing_job_is_told_when_it_is_done() {
        let altering = AlteringState {
            queues: vec![AlteringQueueState {
                facility: AlteringFacility::Metal,
                works: vec![AlteringWorkState {
                    item: 5,
                    start: NOW - 60.0,
                    end: NOW + 600.0,
                }],
            }],
        };
        let p = Progress {
            characters: vec![with_records(
                character("甲"),
                Records {
                    altering: Some(altering),
                    ..Default::default()
                },
            )],
        };
        let off = NotifyRule {
            channels: vec![],
            lead_mins: 0,
        };
        let rules = NotifyConfig {
            altering_all: off.clone(),
            daily: off.clone(),
            weekly: off,
            ..Default::default()
        };
        let plan = plan(&p, &names(), None, &rules, NOW);
        assert_eq!(keys(&plan), ["altering:甲:Metal:5:1800000600"]);
        assert_eq!(plan[0].at, NOW + 600.0);
        assert_eq!(
            words(&plan[0].subject, "甲", plan[0].at, Language::ZhTw),
            ("加工完成：鐵錠".into(), "甲・金屬加工".into())
        );
        // Told ten minutes ahead.
        let early = NotifyConfig {
            altering: NotifyRule::new(10),
            ..rules.clone()
        };
        let plan = super::plan(&p, &names(), None, &early, NOW);
        assert_eq!(plan[0].at, NOW);
        assert_eq!(
            words(&plan[0].subject, "甲", plan[0].at, Language::En).0,
            "Processing almost done: 鐵錠"
        );
        // Off: none.
        let off = NotifyConfig {
            enabled: false,
            ..rules
        };
        assert!(super::plan(&p, &names(), None, &off, NOW).is_empty());
    }

    fn metal(ends: &[f64]) -> Progress {
        Progress {
            characters: vec![with_records(
                character("甲"),
                Records {
                    altering: Some(AlteringState {
                        queues: vec![AlteringQueueState {
                            facility: AlteringFacility::Metal,
                            works: ends
                                .iter()
                                .map(|e| AlteringWorkState {
                                    item: 5,
                                    start: NOW - 60.0,
                                    end: *e,
                                })
                                .collect(),
                        }],
                    }),
                    ..Default::default()
                },
            )],
        }
    }

    fn only_altering(one: Option<u32>, all: Option<u32>) -> NotifyConfig {
        let off = NotifyRule {
            channels: vec![],
            lead_mins: 0,
        };
        let on = |m: Option<u32>| m.map_or(off.clone(), NotifyRule::new);
        NotifyConfig {
            altering: on(one),
            altering_all: on(all),
            daily: off.clone(),
            weekly: off.clone(),
            barter: off.clone(),
            quest: off,
            ..Default::default()
        }
    }

    #[test]
    fn a_queue_done_is_told_apart_from_a_work_done() {
        let p = metal(&[NOW + 600.0, NOW + 1200.0, NOW + 1800.0]);
        // Both on: the first two works one each, the last one told as the queue being done (not twice).
        let both = plan(&p, &names(), None, &only_altering(Some(0), Some(0)), NOW);
        assert_eq!(
            keys(&both),
            [
                "altering:甲:Metal:5:1800000600",
                "altering:甲:Metal:5:1800001200",
                "alteringAll:甲:Metal:1800001800",
            ]
        );
        assert_eq!(
            words(&both[2].subject, "甲", both[2].at, Language::ZhTw),
            (
                "加工全部完成：金屬加工".into(),
                "甲・共 3 件，最後是鐵錠".into()
            )
        );
        assert_eq!(both[2].subject.kind(), NoticeKind::AlteringAll);
        // Only works: every one, the last too. Only the queue: one.
        let one = plan(&p, &names(), None, &only_altering(Some(0), None), NOW);
        assert_eq!(one.len(), 3);
        let all = plan(&p, &names(), None, &only_altering(None, Some(0)), NOW);
        assert_eq!(keys(&all), ["alteringAll:甲:Metal:1800001800"]);
        // Other leads: the last work's notice is its own moment, so both are told.
        let apart = plan(&p, &names(), None, &only_altering(Some(5), Some(0)), NOW);
        assert_eq!(apart.len(), 4);
        // A lone work with both on: once.
        let lone = plan(
            &metal(&[NOW + 60.0]),
            &names(),
            None,
            &only_altering(Some(0), Some(0)),
            NOW,
        );
        assert_eq!(keys(&lone), ["alteringAll:甲:Metal:1800000060"]);
        // Ahead of time, in each language.
        let soon = plan(&p, &names(), None, &only_altering(None, Some(10)), NOW);
        assert_eq!(
            words(&soon[0].subject, "甲", soon[0].at, Language::En).0,
            "All processing almost done: 金屬加工"
        );
        assert_eq!(
            words(&soon[0].subject, "甲", soon[0].at, Language::Ja).0,
            "まもなく加工すべて完了：金屬加工"
        );
    }
    #[test]
    fn missions_left_unfinished_are_told_before_the_reset() {
        let mut c = character("甲");
        c.daily = vec![
            MissionState {
                key: 1,
                count: 1,
                rewarded: false,
            },
            MissionState {
                key: 2,
                count: 1,
                rewarded: true,
            },
            MissionState {
                key: 3,
                count: 0,
                rewarded: false,
            },
        ];
        // The membership for mission 3 is not held: it does not count.
        c.records = Some(Records {
            updated: NOW - 100.0,
            memberships: vec![],
            ..Default::default()
        });
        let mut old = character("乙");
        old.daily = c.daily.clone();
        // Told of before the period now running: what it has done today is not known.
        old.updated = NOW - 2.0 * DAY;
        let p = Progress {
            characters: vec![c, old],
        };
        let plan = plan(&p, &names(), None, &NotifyConfig::default(), NOW);
        let daily: Vec<&Planned> = plan
            .iter()
            .filter(|x| x.subject.kind() == NoticeKind::Daily)
            .collect();
        assert_eq!(daily.len(), 1);
        assert_eq!(
            daily[0].subject,
            Subject::Daily {
                left: 1,
                reset: NOW + 3600.0
            }
        );
        assert_eq!(daily[0].at, NOW, "an hour before");
        assert_eq!(daily[0].until, NOW + 3600.0 + GRACE);
        let (title, body) = words(&daily[0].subject, "甲", daily[0].at, Language::Ja);
        assert_eq!(
            (title.as_str(), body.as_str()),
            ("デイリーミッション未完了", "甲：残り1件、1時間後にリセット")
        );
        // A reset told in the past leads to the next one.
        assert_eq!(next_reset(NOW - 10.0, DAY, NOW), NOW - 10.0 + DAY);
        assert_eq!(next_reset(0.0, DAY, NOW), 0.0);
    }

    #[test]
    fn followed_products_sold_out_are_told_when_they_come_back() {
        let buys = |v: &[(u32, f64, u32)]| {
            Some(
                v.iter()
                    .map(|&(product, last_buy, count)| BarterPurchaseState {
                        product,
                        last_buy,
                        count,
                    })
                    .collect(),
            )
        };
        let a = with_records(
            character("甲"),
            Records {
                barter: buys(&[(10, NOW - 50.0, 2), (12, NOW - 50.0, 1)]),
                ..Default::default()
            },
        );
        // The account's limit was reached by another character.
        let b = with_records(
            character("乙"),
            Records {
                barter: buys(&[(11, NOW - 40.0, 1), (10, NOW - 2.0 * DAY, 2)]),
                ..Default::default()
            },
        );
        let p = Progress {
            characters: vec![a, b],
        };
        let track = BarterTrack {
            tracked: vec![10, 11],
            ..Default::default()
        };
        let plan = plan(&p, &names(), Some(&track), &NotifyConfig::default(), NOW);
        let mut barter: Vec<&Planned> = plan
            .iter()
            .filter(|x| x.subject.kind() == NoticeKind::Barter)
            .collect();
        barter.sort_by_key(|x| x.character.is_empty());
        assert_eq!(
            barter.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(),
            ["barter:甲:1800003600", "barter::1800003600"],
            "{barter:?}"
        );
        assert_eq!(barter[0].character, "甲");
        assert_eq!(barter[0].at, NOW + 3600.0);
        assert_eq!(
            barter[0].subject,
            Subject::Barter {
                items: vec!["藥水".into()]
            }
        );
        assert_eq!(
            words(&barter[0].subject, "甲", barter[0].at, Language::En).1,
            "甲: 藥水"
        );
        // Limited per account: told once, for the account rather than a character.
        assert_eq!(barter[1].character, "");
        assert_eq!(barter[1].at, NOW + 3600.0);
        assert_eq!(
            barter[1].subject,
            Subject::Barter {
                items: vec!["礦石 ×5".into()]
            }
        );
        assert_eq!(
            words(&barter[1].subject, "", barter[1].at, Language::ZhTw).1,
            "帳號共用：礦石 ×5"
        );
        assert_eq!(
            words(&barter[1].subject, "", barter[1].at, Language::Ja).1,
            "アカウント共有：礦石 ×5"
        );
        assert_eq!(
            words(&barter[1].subject, "", barter[1].at, Language::En).1,
            "Account-wide: 礦石 ×5"
        );
        // Whichever character is played, or listed first, it is the same notice: not told again.
        for (first, later) in [(100.0, 10.0), (10.0, 100.0)] {
            let mut p = p.clone();
            p.characters.reverse();
            p.characters[0].updated = NOW - first;
            p.characters[1].updated = NOW - later;
            let again: Vec<Planned> =
                super::plan(&p, &names(), Some(&track), &NotifyConfig::default(), NOW)
                    .into_iter()
                    .filter(|x| x.character.is_empty())
                    .collect();
            assert_eq!(keys(&again), ["barter::1800003600"]);
            assert_eq!(again[0].subject, barter[1].subject);
        }
        assert!(
            super::plan(&p, &names(), None, &NotifyConfig::default(), NOW)
                .iter()
                .all(|x| x.subject.kind() != NoticeKind::Barter),
            "nothing followed"
        );
    }

    #[test]
    fn quests_and_jobs_running_out_are_told_ahead() {
        let q = QuestState {
            instance: 4,
            title: "找%npc,Duncan%<color=red>談話</color>".into(),
            status: QuestStatus::Accepted,
            deadline: NOW + 3600.0,
            ..Default::default()
        };
        let done = QuestState {
            instance: 5,
            status: QuestStatus::Done,
            deadline: NOW + 3600.0,
            ..Default::default()
        };
        let job = ArbeitJobState {
            quest: 8,
            title: "送信".into(),
            status: ArbeitStatus::Accepted,
            deadline: NOW + 7200.0,
            ..Default::default()
        };
        let r = Records {
            quests: Some(vec![q, done]),
            arbeit: Some(ArbeitBoardState {
                jobs: vec![job],
                renewed: 0.0,
            }),
            ..Default::default()
        };
        let p = Progress {
            characters: vec![with_records(character("甲"), r)],
        };
        let plan: Vec<Planned> = plan(&p, &names(), None, &NotifyConfig::default(), NOW)
            .into_iter()
            .filter(|x| x.subject.kind() == NoticeKind::Quest)
            .collect();
        assert_eq!(
            keys(&plan),
            ["quest:甲:4:1800003600", "job:甲:8:1800007200"]
        );
        assert_eq!(plan[0].at, NOW + 1800.0);
        assert_eq!(
            words(&plan[0].subject, "甲", plan[0].at, Language::ZhTw),
            ("任務快結束：找鄧肯談話".into(), "甲：30 分後到期".into())
        );
        assert_eq!(
            words(&plan[1].subject, "甲", plan[1].at, Language::En).0,
            "Part-time job ending soon: 送信"
        );
    }

    fn planned(key: &str, at: f64, until: f64) -> Planned {
        Planned {
            key: key.into(),
            at,
            until,
            character: "甲".into(),
            subject: Subject::Daily {
                left: 1,
                reset: until,
            },
        }
    }

    #[test]
    fn each_is_sent_once_when_due_and_not_from_before_the_first_run() {
        let mut s = Store::default();
        let plan = vec![
            planned("old", NOW - 10.0, NOW + 100.0),
            planned("a", NOW + 5.0, NOW + 100.0),
            planned("b", NOW + 50.0, NOW + 60.0),
        ];
        assert!(
            s.due(&plan, &NotifyConfig::default(), NOW, false)
                .is_empty(),
            "before the first run: not sent"
        );
        let sent = s.due(&plan, &NotifyConfig::default(), NOW + 6.0, false);
        assert_eq!(sent.iter().map(|n| n.id).collect::<Vec<_>>(), [1]);
        assert!(
            s.due(&plan, &NotifyConfig::default(), NOW + 7.0, false)
                .is_empty(),
            "once"
        );
        // Its moment passed while not running: past `until`, never.
        assert!(
            s.due(&plan, &NotifyConfig::default(), NOW + 61.0, true)
                .is_empty()
        );
        assert_eq!(s.log.len(), 1);
        // Forgotten once past `until`.
        s.due(&plan, &NotifyConfig::default(), NOW + 200.0, false);
        assert!(s.sent.is_empty());
        // Kept between runs.
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("notify.json");
        save(&path, &s);
        assert_eq!(load(&path), s);
    }

    /// A sink that keeps what it was given.
    struct Kept(std::sync::Arc<Mutex<Vec<Notice>>>);

    impl Sink for Kept {
        fn deliver(&self, n: &Notice, _devices: &HashMap<String, Device>) {
            self.0.lock().push(n.clone());
        }
    }

    #[test]
    fn each_kind_goes_where_its_rule_says() {
        use Channel::{App, Native, Push, Remote};
        // By default: the app's window and remote-view pages.
        assert_eq!(NotifyConfig::default().altering.channels, [App, Remote]);
        // Each once, those provided only, in order.
        let mut c = NotifyConfig::default();
        c.daily.channels = vec![Native, Push, App, Native];
        assert_eq!(c.clamped().daily.channels, [App, Native, Push]);
        // None: not made at all, nor listed as to come.
        let altering = AlteringState {
            queues: vec![AlteringQueueState {
                facility: AlteringFacility::Metal,
                works: vec![AlteringWorkState {
                    item: 5,
                    start: NOW - 60.0,
                    end: NOW + 600.0,
                }],
            }],
        };
        let p = Progress {
            characters: vec![with_records(
                character("甲"),
                Records {
                    altering: Some(altering),
                    ..Default::default()
                },
            )],
        };
        let mut rules = NotifyConfig::default();
        rules.altering_all.channels = vec![];
        rules.altering.channels = vec![];
        assert!(
            plan(&p, &names(), None, &rules, NOW)
                .iter()
                .all(|x| x.subject.kind() != NoticeKind::Altering)
        );
        // Sent with the channels of its kind, for the sinks to pick theirs.
        rules.altering.channels = vec![App, Native];
        let tmp = tempfile::tempdir().unwrap();
        let kept = std::sync::Arc::new(Mutex::new(vec![]));
        let n = Notifier::new(
            tmp.path().join("notify.json"),
            vec![Box::new(Kept(kept.clone()))],
        );
        let plan = plan(&p, &names(), None, &rules, NOW);
        n.tick(&plan, &rules, NOW - 1.0, false);
        assert_eq!(n.tick(&plan, &rules, NOW + 600.0, false), 1);
        assert_eq!(kept.lock()[0].channels, [App, Native]);
        // A try goes where asked, and is not kept.
        n.try_out(vec![Native], NOW);
        let tried = kept.lock()[1].clone();
        assert_eq!((tried.id, tried.channels), (0, vec![Native]));
        assert_eq!(n.store.lock().log.len(), 1);
        assert_eq!(
            words(&Subject::Test, "", NOW, Language::En).0,
            "MMK notification"
        );
    }

    #[test]
    fn quiet_hours_span_midnight() {
        let q = QuietHours {
            on: true,
            from: 23 * 60,
            to: 8 * 60,
        };
        assert!(q.contains(23 * 60) && q.contains(0) && q.contains(7 * 60 + 59));
        assert!(!q.contains(8 * 60) && !q.contains(12 * 60));
        let day = QuietHours {
            on: true,
            from: 9 * 60,
            to: 17 * 60,
        };
        assert!(day.contains(12 * 60) && !day.contains(18 * 60));
        assert!(!QuietHours { on: false, ..q }.contains(0));
    }

    #[test]
    fn each_device_gets_its_own_language() {
        let d = |lang, browser: &str| Device {
            lang,
            browser: browser.into(),
            ..Default::default()
        };
        assert_eq!(
            language_of(Some(&d(Language::Auto, "ja-JP")), Language::En, "tw"),
            Language::Ja
        );
        assert_eq!(
            language_of(Some(&d(Language::Auto, "zh-CN")), Language::En, "tw"),
            Language::ZhTw
        );
        assert_eq!(
            language_of(Some(&d(Language::Auto, "fr")), Language::Ja, "tw"),
            Language::En
        );
        assert_eq!(
            language_of(Some(&d(Language::Region, "en")), Language::En, "jp"),
            Language::Ja
        );
        assert_eq!(
            language_of(Some(&d(Language::En, "ja")), Language::Ja, "jp"),
            Language::En
        );
        assert_eq!(language_of(None, Language::Ja, "tw"), Language::Ja);
        // A device's id: kept only when it is a plain one.
        let mut s = Store::default();
        assert!(s.device("abc-1", d(Language::Ja, ""), NOW));
        assert!(
            !s.device("../x", d(Language::Ja, ""), NOW) && !s.device("", d(Language::Ja, ""), NOW)
        );
        for i in 0..DEVICES_MAX + 3 {
            s.device(&format!("d{i}"), d(Language::En, ""), NOW + i as f64);
        }
        assert_eq!(s.devices.len(), DEVICES_MAX);
        assert!(
            !s.devices.contains_key("abc-1"),
            "the least recently seen go"
        );
    }

    #[test]
    fn durations_read_in_each_language() {
        assert_eq!(duration(5400.0, Language::ZhTw), "1 小時 30 分");
        assert_eq!(duration(5400.0, Language::Ja), "1時間30分");
        assert_eq!(duration(90_000.0, Language::En), "1 d 1 h");
        assert_eq!(duration(600.0, Language::En), "10 min");
        let items: Vec<String> = (1..=5).map(|i| format!("i{i}")).collect();
        assert_eq!(some_of(&items, Language::ZhTw), "i1、i2、i3等 2 項");
    }
}
